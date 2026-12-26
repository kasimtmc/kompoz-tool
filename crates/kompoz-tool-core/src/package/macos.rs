//! `kompoz package macos`: the app as a macOS application bundle, signed ad hoc, as a zip and a disk image.
//!
//! ```text
//! <Name>.app/Contents/
//!   Info.plist                its id, names, version, program, icon; NSHighResolutionCapable; macOS 11 at least
//!                             (NSSavePanel's allowedContentTypes, the oldest API the platform needs); with the
//!                             camera library (stage 20: the app's build has it, linked.rs) NSCameraUsageDescription
//!   MacOS/<program>           and the files it reads beside itself ([package.metadata.kompoz] include)
//!   Resources/<program>.icns  the app's icons (PNG members: icp4…ic10, the Retina ones too)
//!   Resources/licenses/       KompozR's LICENSE and NOTICE, the crates' (THIRD-PARTY.txt, crates/), the app's own
//!   _CodeSignature/           `codesign --sign -`: an ad hoc signature, no identity (none is used: Q7). Apple
//!                             silicon runs only signed code; Gatekeeper still asks on a first open (right-click → Open)
//! <package>-<version>-macos-<arch>.zip   ditto's (`ditto -c -k --keepParent`: the signature and attributes kept)
//! <package>-<version>-macos-<arch>.dmg   hdiutil's (UDZO), the bundle with a link to /Applications
//! ```
//!
//! The bundle is made on any host (its tests run everywhere); signing, the zip and the disk image need macOS's
//! codesign, ditto and hdiutil, so the whole task runs on macOS (CI's macos runner).

use super::app::{App, Icon};
use super::desktop::xml_escaped;
use super::{Options, copy, copy_tree, licenses, run_checked};
use std::path::{Path, PathBuf};
use std::process::Command;

/// The PNG sizes an icns file holds, each by its member types (the plain one; the Retina one of half the size).
const ICNS_TYPES: [(u32, &[&[u8; 4]]); 7] = [
    (16, &[b"icp4"]),
    (32, &[b"icp5", b"ic11"]),
    (64, &[b"icp6", b"ic12"]),
    (128, &[b"ic07"]),
    (256, &[b"ic08", b"ic13"]),
    (512, &[b"ic09", b"ic14"]),
    (1024, &[b"ic10"]),
];

/// An icns file of PNG icons (Apple's icon family: `icns`, its length, then each member's type, length, data).
pub(crate) fn icns(icons: &[Icon]) -> Result<Vec<u8>, String> {
    let mut members = Vec::new();
    for icon in icons {
        let Some((_, types)) = ICNS_TYPES.iter().find(|(size, _)| *size == icon.size) else { continue };
        let png = std::fs::read(&icon.path).map_err(|e| format!("{}: {e}", icon.path.display()))?;
        for kind in *types {
            members.extend_from_slice(*kind);
            members.extend_from_slice(&(png.len() as u32 + 8).to_be_bytes());
            members.extend_from_slice(&png);
        }
    }
    if members.is_empty() {
        return Err(format!(
            "no icon of a size an icns holds (16, 32, 64, 128, 256, 512 or 1024 pixels) among {:?}",
            icons.iter().map(|i| i.size).collect::<Vec<_>>()
        ));
    }
    let mut out = b"icns".to_vec();
    out.extend_from_slice(&(members.len() as u32 + 8).to_be_bytes());
    out.extend_from_slice(&members);
    Ok(out)
}

/// The category the App Store's and Finder's lists put it in, from its freedesktop ones.
fn app_category(categories: &[String]) -> &'static str {
    for c in categories {
        let category = match c.as_str() {
            "Development" | "IDE" | "GUIDesigner" => "public.app-category.developer-tools",
            "Game" => "public.app-category.games",
            "Graphics" => "public.app-category.graphics-design",
            "Education" => "public.app-category.education",
            "Office" => "public.app-category.productivity",
            "AudioVideo" | "Audio" | "Video" => "public.app-category.entertainment",
            "Network" => "public.app-category.social-networking",
            "Science" => "public.app-category.education",
            "Finance" => "public.app-category.finance",
            _ => continue,
        };
        return category;
    }
    "public.app-category.utilities"
}

/// The bundle's Info.plist; `camera`: the app has the camera library (its usage description, without which macOS
/// ends an app that asks for the camera: kompoz-camera then doesn't ask).
pub(crate) fn info_plist(app: &App, camera: bool) -> String {
    let entries: [(&str, String); 14] = [
        ("CFBundleDevelopmentRegion", "en".into()),
        ("CFBundleDisplayName", app.name.clone()),
        ("CFBundleExecutable", app.bin.clone()),
        ("CFBundleIconFile", format!("{}.icns", app.bin)),
        ("CFBundleIdentifier", app.id.clone()),
        ("CFBundleInfoDictionaryVersion", "6.0".into()),
        ("CFBundleName", app.name.chars().take(15).collect()),
        ("CFBundlePackageType", "APPL".into()),
        ("CFBundleShortVersionString", app.version.clone()),
        ("CFBundleVersion", app.version.clone()),
        ("LSApplicationCategoryType", app_category(&app.categories).into()),
        ("LSMinimumSystemVersion", "11.0".into()),
        ("NSHumanReadableCopyright", format!("{} {}", app.name, app.license)),
        ("NSPrincipalClass", "NSApplication".into()),
    ];
    let mut text = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
         \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n",
    );
    for (key, value) in entries {
        text.push_str(&format!("\t<key>{key}</key>\n\t<string>{}</string>\n", xml_escaped(&value)));
    }
    // (Retina: drawn at the screen's scale; the GPU switching left to the system)
    text.push_str("\t<key>NSHighResolutionCapable</key>\n\t<true/>\n");
    text.push_str("\t<key>NSSupportsAutomaticGraphicsSwitching</key>\n\t<true/>\n");
    if camera {
        let why = format!("{} uses the camera.", app.name);
        text.push_str(&format!("\t<key>NSCameraUsageDescription</key>\n\t<string>{}</string>\n", xml_escaped(&why)));
    }
    text.push_str("</dict>\n</plist>\n");
    text
}

/// The bundle laid out in `dir` from the built `program`; its path.
pub(crate) fn bundle(root: &Path, app: &App, program: &Path, target: &str, dir: &Path) -> Result<PathBuf, String> {
    let bundle = dir.join(format!("{}.app", app.name));
    if bundle.exists() {
        std::fs::remove_dir_all(&bundle).map_err(|e| format!("{}: {e}", bundle.display()))?;
    }
    let contents = bundle.join("Contents");
    copy(program, &contents.join("MacOS").join(&app.bin))?;
    for include in &app.includes {
        let source = app.dir.join(include);
        let name = source.file_name().ok_or_else(|| format!("include {include}: no file name"))?;
        copy_tree(&source, &contents.join("MacOS").join(name))?;
    }
    let manifest = Some(app.manifest.as_path());
    let camera = crate::linked::linked(root, manifest, &app.package, target)?.has_library("camera");
    std::fs::write(contents.join("Info.plist"), info_plist(app, camera)).map_err(|e| format!("Info.plist: {e}"))?;
    std::fs::write(contents.join("PkgInfo"), "APPL????").map_err(|e| format!("PkgInfo: {e}"))?;
    let resources = contents.join("Resources");
    std::fs::create_dir_all(&resources).map_err(|e| format!("{}: {e}", resources.display()))?;
    std::fs::write(resources.join(format!("{}.icns", app.bin)), icns(&app.icons)?)
        .map_err(|e| format!("the icns: {e}"))?;
    licenses(root, app, target, &resources.join("licenses"))?;
    Ok(bundle)
}

/// The host's target triple (`rustc -vV`'s).
pub(crate) fn host_target() -> Result<String, String> {
    let output = Command::new("rustc").arg("-vV").output().map_err(|e| format!("rustc: {e}"))?;
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .find_map(|l| l.strip_prefix("host: ").map(String::from))
        .ok_or_else(|| "rustc -vV: no host".into())
}

pub(crate) fn run(root: &Path, app: &App, o: &Options, out: &Path) -> Result<Vec<PathBuf>, String> {
    let target = match &o.target {
        Some(t) => t.clone(),
        None if cfg!(target_os = "macos") => host_target()?,
        None => "aarch64-apple-darwin".into(),
    };
    if !target.ends_with("-apple-darwin") {
        return Err(format!("{target}: not a macOS target"));
    }
    let arch = target.split('-').next().unwrap_or_default();
    let program = super::build_program(app, o, Some(&target))?;
    let staging = out.join(format!("{}-macos", app.package));
    let _ = std::fs::remove_dir_all(&staging);
    let bundle = bundle(root, app, &program, &target, &staging)?;
    if !cfg!(target_os = "macos") {
        println!("package: {} laid out; signing, the zip and the disk image need macOS", bundle.display());
        return Ok(vec![bundle]);
    }
    // (ad hoc: `-`, no identity; the program and the bundle, its resources sealed)
    run_checked(Command::new("codesign").args(["--force", "--deep", "--sign", "-", "--timestamp=none"]).arg(&bundle))?;
    run_checked(Command::new("codesign").args(["--verify", "--deep", "--strict", "--verbose=2"]).arg(&bundle))?;
    let stem = format!("{}-{}-macos-{arch}", app.package, app.version);
    let zip = out.join(format!("{stem}.zip"));
    let _ = std::fs::remove_file(&zip);
    run_checked(Command::new("ditto").args(["-c", "-k", "--sequesterRsrc", "--keepParent"]).arg(&bundle).arg(&zip))?;
    if o.check {
        check(&bundle, app, &staging.join("check"))?;
    }
    let mut made = vec![bundle.clone(), zip];
    if !o.no_dmg {
        // (the disk image's window: the app and a link to /Applications to drag it onto)
        let image_dir = staging.join("dmg");
        let _ = std::fs::remove_dir_all(&image_dir);
        std::fs::create_dir_all(&image_dir).map_err(|e| format!("{}: {e}", image_dir.display()))?;
        run_checked(Command::new("ditto").arg(&bundle).arg(image_dir.join(bundle.file_name().unwrap_or_default())))?;
        super::symlink("/Applications", &image_dir.join("Applications"))?;
        let dmg = out.join(format!("{stem}.dmg"));
        let _ = std::fs::remove_file(&dmg);
        run_checked(
            Command::new("hdiutil")
                .args(["create", "-volname", &app.name, "-fs", "HFS+", "-format", "UDZO", "-ov", "-srcfolder"])
                .arg(&image_dir)
                .arg(&dmg),
        )?;
        made.push(dmg);
    }
    Ok(made)
}

/// `--check`: the signature verified and the bundled program run headless by a script, its shot taken.
pub(crate) fn check(bundle: &Path, app: &App, dir: &Path) -> Result<(), String> {
    if !cfg!(target_os = "macos") {
        println!("package: macOS's bundle runs only on macOS: not run here");
        return Ok(());
    }
    run_checked(Command::new("codesign").args(["--verify", "--deep", "--strict"]).arg(bundle))?;
    super::run_headless(&bundle.join("Contents/MacOS").join(&app.bin), &[], dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::package::desktop::tests::sample_app;

    #[test]
    fn the_icns_holds_the_pngs_by_their_sizes() {
        let dir = std::env::temp_dir().join(format!("kompoz-icns-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut icons = Vec::new();
        for size in [16u32, 48, 256] {
            let picture = kompoz_api_index::png::Picture {
                width: size as usize,
                height: size as usize,
                rgba: vec![9; (size * size * 4) as usize],
            };
            let path = dir.join(format!("{size}.png"));
            std::fs::write(&path, kompoz_api_index::png::encode(&picture)).unwrap();
            icons.push(Icon { size, path });
        }
        let bytes = icns(&icons).unwrap();
        assert_eq!(&bytes[..4], b"icns");
        assert_eq!(u32::from_be_bytes(bytes[4..8].try_into().unwrap()) as usize, bytes.len());
        let mut kinds = Vec::new();
        let mut at = 8;
        while at < bytes.len() {
            kinds.push(String::from_utf8_lossy(&bytes[at..at + 4]).into_owned());
            let len = u32::from_be_bytes(bytes[at + 4..at + 8].try_into().unwrap()) as usize;
            assert_eq!(&bytes[at + 8..at + 16], b"\x89PNG\r\n\x1a\n");
            at += len;
        }
        assert_eq!(kinds, ["icp4", "ic08", "ic13"]);
        assert!(icns(&icons[1..2]).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_info_plist_names_the_bundle() {
        let text = info_plist(&sample_app(), false);
        assert!(!text.contains("NSCameraUsageDescription"));
        assert!(
            info_plist(&sample_app(), true)
                .contains("<key>NSCameraUsageDescription</key>\n\t<string>KompozR Showcase uses the camera.</string>")
        );
        let root = kompoz_api_index::xml::parse(&text).expect("well-formed");
        let dict = root.element("dict").unwrap();
        let children: Vec<_> = dict.elements().collect();
        let value = |key: &str| {
            let at = children.iter().position(|e| e.name == "key" && e.text() == key)?;
            Some(children[at + 1].text())
        };
        assert_eq!(value("CFBundleIdentifier").as_deref(), Some("dev.kompozr.showcase"));
        assert_eq!(value("CFBundleExecutable").as_deref(), Some("showcase"));
        assert_eq!(value("CFBundleIconFile").as_deref(), Some("showcase.icns"));
        assert_eq!(value("LSApplicationCategoryType").as_deref(), Some("public.app-category.developer-tools"));
        assert_eq!(value("CFBundleName").map(|n| n.chars().count()), Some(15));
    }
}
