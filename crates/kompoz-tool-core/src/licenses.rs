//! `kompoz licenses [-p <package> | --manifest-path <Cargo.toml>] [--target <triple> | --platform <platform>]
//! [--json] [--out <dir>]`: what an app ships of whose, and under which licenses — from the app's own resolved
//! dependency graph for the target (never KompozR's whole workspace, never a library the app didn't add):
//!
//! - KompozR's own license and notice (its LICENSE and NOTICE: beside the app's `kompoz`, else in the checkout it
//!   comes from, else the Apache License 2.0's text the tool carries);
//! - every crate built into the program (`cargo tree -e normal` for the target: a build-dependency runs on the build's
//!   machine and ships nothing), its license expression, its repository and its license files from where cargo put
//!   its source (the registry, a Git checkout, a path);
//! - the patent licenses among them (a crate's PATENTS file: kompoz-av1's, the Alliance for Open Media Patent
//!   License 1.0), told apart, since a patent grant is not a copyright license;
//! - the system libraries the app's packages ship or ask the system for: those the crates it links on the target
//!   load there with a license their manifests name (`[[package.metadata.kompoz.system]]`'s `license`, and `shipped`:
//!   the prebuilt package that has it) — libmpv (GPL-2.0-or-later, shipped in the AppImage, the Flatpak and Windows'
//!   folder), GStreamer and WPE WebKit (Linux's, LGPL-2.1-or-later), Mesa's lavapipe and Khronos' Vulkan loader
//!   (Windows' folder) —, and the prebuilt packages of the tool's repository installed for it (repository.rs).
//!
//! `--json` prints the report in the data form an app's "Licences" screen reads (also written as `licenses.json`
//! with `--out`); `--out <dir>` writes the folder a package ships: `THIRD-PARTY.txt`, `crates/<name>-<version>/`,
//! `PATENTS/`, `KompozR/`, `system/`.

use crate::project::AppCrate;
use kompoz_api_index::json::{self, Json};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

const USAGE: &str = "usage: kompoz licenses [-p <package> | --manifest-path <Cargo.toml>] [--target <triple> | \
                     --platform linux|windows|macos|android|web] [--json] [--out <dir>]";

/// The Apache License 2.0's text: KompozR's license, where no LICENSE file is beside its crates.
const APACHE_2_0: &str = include_str!("../windows-dist/Apache-2.0.txt");

/// A crate built into the app.
#[derive(Clone, Debug, PartialEq)]
pub struct CrateLicense {
    pub name: String,
    pub version: String,
    /// Its license expression (SPDX), as its manifest says.
    pub license: String,
    pub repository: String,
    /// Whether it is one of KompozR's own (its license KompozR's unless it says another).
    pub kompozr: bool,
    /// Its license files (LICENSE*, COPYING*, NOTICE*, …), where its source is.
    pub files: Vec<PathBuf>,
    /// Its patent license files (PATENTS*).
    pub patents: Vec<PathBuf>,
}

/// A library of the system's the app's packages ship, or ask the system for.
#[derive(Clone, Debug, PartialEq)]
pub struct SystemLibrary {
    pub name: String,
    pub license: String,
    /// The KompozR library that needs it.
    pub for_library: String,
    /// Shipped in the app's packages (else the system's: a package's dependency, the user's install).
    pub shipped: String,
    /// The prebuilt package that has it, where the app's packages ship one.
    pub package: Option<String>,
    /// Its license text, where the tool carries it (its prebuilt package's).
    pub text: Option<&'static str>,
}

/// What the app ships of whose.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub app: String,
    pub app_version: String,
    pub app_license: String,
    pub target: String,
    /// KompozR's LICENSE and NOTICE (name, text).
    pub framework: Vec<(String, String)>,
    pub crates: Vec<CrateLicense>,
    pub system: Vec<SystemLibrary>,
    /// The prebuilt packages installed for its target (repository.rs): name, version, license.
    pub prebuilt: Vec<(String, String, String)>,
}

/// The target a `--platform` means (the host's architecture where it has several).
pub fn target_of_platform(platform: &str) -> Result<String, String> {
    let arch = if cfg!(target_arch = "aarch64") { "aarch64" } else { "x86_64" };
    Ok(match platform {
        "linux" => format!("{arch}-unknown-linux-gnu"),
        "windows" => crate::windows_dist::default_target(),
        "macos" => format!("{arch}-apple-darwin"),
        "android" => crate::linked::ANDROID_TARGET.to_string(),
        "web" => crate::linked::WEB_TARGET.to_string(),
        other => return Err(format!("{other}: linux, windows, macos, android or web")),
    })
}

/// The host's target triple (rustc's).
pub fn host_target() -> String {
    Command::new("rustc")
        .arg("-vV")
        .output()
        .ok()
        .and_then(|o| {
            String::from_utf8_lossy(&o.stdout).lines().find_map(|l| l.strip_prefix("host: ").map(String::from))
        })
        .unwrap_or_else(|| target_of_platform(std::env::consts::OS).unwrap_or_default())
}

pub fn run(cwd: &Path, args: &[&str]) -> Result<(), String> {
    let (mut package, mut manifest, mut target, mut as_json, mut out) = (None, None, None, false, None);
    let mut it = args.iter();
    while let Some(&arg) = it.next() {
        let mut value = || it.next().copied().ok_or_else(|| format!("{arg}: a value is missing\n{USAGE}"));
        match arg {
            "-p" | "--package" => package = Some(value()?),
            "--manifest-path" => manifest = Some(PathBuf::from(value()?)),
            "--target" => target = Some(value()?.to_string()),
            "--platform" => target = Some(target_of_platform(value()?)?),
            "--json" => as_json = true,
            "--out" => out = Some(cwd.join(value()?)),
            "--help" | "-h" => {
                println!("{USAGE}");
                return Ok(());
            }
            other => return Err(format!("{other}?\n{USAGE}")),
        }
    }
    let app = AppCrate::find(package, manifest.as_deref(), cwd)?;
    let target = target.unwrap_or_else(host_target);
    let report = collect(&app, &target)?;
    if let Some(out) = &out {
        write_folder(&report, out)?;
        println!("licenses: {}", out.display());
    }
    if as_json {
        println!("{}", to_json(&report));
    } else if out.is_none() {
        print!("{}", to_text(&report));
    }
    Ok(())
}

/// The app's report for `target`.
pub fn collect(app: &AppCrate, target: &str) -> Result<Report, String> {
    let manifest = app.manifest.clone().unwrap_or_else(|| app.dir.join("Cargo.toml"));
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let tree = run_cargo(
        crate::windows_dist::cargo_for(&cargo, &app.workspace, Some(&manifest), "tree")
            .args(["-p", &app.package, "--target", target, "-e", "normal", "--prefix", "none", "--format"])
            .arg("{p}\t{l}\t{r}"),
        "tree",
    )?;
    let metadata_text = run_cargo(
        crate::windows_dist::cargo_for(&cargo, &app.workspace, Some(&manifest), "metadata").args([
            "--format-version",
            "1",
            "--filter-platform",
            target,
        ]),
        "metadata",
    )?;
    let metadata = json::parse(&metadata_text)?;
    let mut crates = crates_of(&tree, &metadata);
    // (the app itself first in the tree: its own line, not a dependency's)
    let own = crates.iter().position(|c| c.name == app.package);
    let (app_version, app_license) = match own {
        Some(i) => {
            let c = crates.remove(i);
            (c.version, c.license)
        }
        None => (String::new(), String::new()),
    };
    let linked = crate::linked::linked_of(&metadata_text, &tree, &crate::linked::umbrella_table(&metadata)?)?;
    let prebuilt =
        crate::repository::installed_for(target).into_iter().map(|p| (p.name, p.version, p.license)).collect();
    Ok(Report {
        app: app.package.clone(),
        app_version,
        app_license,
        target: target.to_string(),
        framework: framework_notices(&app.workspace, Some(&manifest))?,
        crates,
        system: system_libraries(
            &linked,
            target,
            &crate::linked::app_table(&metadata, &app.package, Some(&manifest))?.mpv_codecs_left_out,
        )?,
        prebuilt,
    })
}

fn run_cargo(command: &mut Command, what: &str) -> Result<String, String> {
    let output = command.output().map_err(|e| format!("cargo {what}: {e}"))?;
    if !output.status.success() {
        return Err(format!("cargo {what}: {}", String::from_utf8_lossy(&output.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// `cargo tree --prefix none --format "{p}\t{l}\t{r}"`'s crates, each once, with their sources' folders from `cargo
/// metadata`'s packages, sorted by name.
pub(crate) fn crates_of(tree: &str, metadata: &Json) -> Vec<CrateLicense> {
    let mut seen = BTreeSet::new();
    let mut crates = Vec::new();
    let packages = metadata.get("packages").as_array();
    for line in tree.lines() {
        let line = line.strip_suffix(" (*)").unwrap_or(line);
        let mut fields = line.split('\t');
        let (Some(package), license, repository) = (fields.next(), fields.next(), fields.next()) else { continue };
        let mut words = package.split_whitespace();
        let (Some(name), Some(version)) = (words.next(), words.next()) else { continue };
        let version = version.trim_start_matches('v').to_string();
        if !seen.insert((name.to_string(), version.clone())) {
            continue;
        }
        let dir = packages
            .iter()
            .find(|p| p.get("name").as_str() == Some(name) && p.get("version").as_str() == Some(version.as_str()))
            .and_then(|p| p.get("manifest_path").as_str().map(Path::new).and_then(Path::parent).map(Path::to_path_buf));
        let repository = repository.unwrap_or_default().trim().to_string();
        let (files, patents) = dir.as_deref().map(license_files).unwrap_or_default();
        crates.push(CrateLicense {
            kompozr: name.starts_with("kompoz")
                && (repository.eq_ignore_ascii_case(crate::framework::REPOSITORY)
                    || dir.as_deref().and_then(crate::framework::checkout_of).is_some()),
            name: name.to_string(),
            version,
            license: license.unwrap_or_default().trim().to_string(),
            repository,
            files,
            patents,
        });
    }
    // (the app first, as the tree has it; then by name)
    if let Some((first, rest)) = crates.split_first_mut() {
        let _ = first;
        rest.sort_by(|a, b| (&a.name, &a.version).cmp(&(&b.name, &b.version)));
    }
    crates
}

/// The license files at the top of a crate's folder and in its `licenses` folder: (licenses, patents).
pub(crate) fn license_files(dir: &Path) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let (mut licenses, mut patents) = (Vec::new(), Vec::new());
    for d in [dir.to_path_buf(), dir.join("licenses"), dir.join("LICENSES")] {
        let Ok(entries) = std::fs::read_dir(&d) else { continue };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if !entry.path().is_file() {
                continue;
            }
            if name.starts_with("patents") {
                patents.push(entry.path());
            } else if ["license", "licence", "copying", "notice", "copyright", "unlicense"]
                .iter()
                .any(|p| name.starts_with(p))
                || name.contains("license")
            {
                licenses.push(entry.path());
            }
        }
    }
    licenses.sort();
    patents.sort();
    (licenses, patents)
}

/// KompozR's LICENSE and NOTICE (name, text) for an app in the workspace `root` (`manifest` its own): beside its
/// `kompoz` (as a published crate carries them), else in the KompozR checkout `kompoz` comes from (a path or a Git
/// dependency), else the Apache License 2.0's text and a notice naming KompozR.
pub fn framework_notices(root: &Path, manifest: Option<&Path>) -> Result<Vec<(String, String)>, String> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let metadata = run_cargo(
        crate::windows_dist::cargo_for(&cargo, root, manifest, "metadata").args(["--format-version", "1"]),
        "metadata",
    )?;
    let metadata = json::parse(&metadata)?;
    let umbrella = metadata
        .get("packages")
        .as_array()
        .iter()
        .filter(|p| p.get("name").as_str().is_some_and(|n| n == "kompoz" || n == "kompoz-platform"))
        .find_map(|p| p.get("manifest_path").as_str().map(Path::new).and_then(Path::parent).map(Path::to_path_buf));
    let places: Vec<PathBuf> =
        umbrella.iter().flat_map(|dir| [Some(dir.clone()), crate::framework::checkout_of(dir)]).flatten().collect();
    let mut found = Vec::new();
    for name in ["LICENSE", "NOTICE"] {
        if let Some(text) = places.iter().find_map(|p| std::fs::read_to_string(p.join(name)).ok()) {
            found.push((name.to_string(), text));
        }
    }
    if !found.iter().any(|(n, _)| n == "LICENSE") {
        found.insert(0, ("LICENSE".into(), APACHE_2_0.into()));
    }
    if !found.iter().any(|(n, _)| n == "NOTICE") {
        found.push((
            "NOTICE".into(),
            format!("KompozR\n{}\n\nLicensed under the Apache License, Version 2.0.\n", crate::framework::REPOSITORY),
        ));
    }
    Ok(found)
}

/// The system libraries the crates `linked` load on `target` with a license their manifests name, each with where the
/// app's packages have it: in them where the crate's prebuilt package for the platform has it (`shipped`), else the
/// system's. libmpv's package is the build the app's manifest chooses (`mpv_codecs_left_out`, its
/// `mpv.codecs_left_out`: `libmpv-no-hevc-vvc`, prebuilt.rs), named as it is shipped, with the codecs it leaves
/// out.
pub fn system_libraries(
    linked: &crate::linked::Linked,
    target: &str,
    mpv_codecs_left_out: &[String],
) -> Result<Vec<SystemLibrary>, String> {
    let os = crate::repository::target_os(target);
    let prebuilt = crate::prebuilt::needed_by_app(linked, target, mpv_codecs_left_out)?;
    let chosen = crate::prebuilt::libmpv_package(mpv_codecs_left_out)?;
    Ok(linked
        .system_libraries(os)
        .into_iter()
        .filter_map(|(s, library)| {
            let license = s.license.clone()?;
            let package = s
                .shipped
                .clone()
                .map(|p| if p == crate::prebuilt::LIBMPV_PACKAGE { chosen.clone() } else { p })
                .filter(|p| prebuilt.contains(p));
            Some(SystemLibrary {
                name: s.name.clone(),
                license,
                for_library: library.to_string(),
                shipped: shipped_where(package.as_deref(), os),
                text: package.as_deref().and_then(license_text),
                package,
            })
        })
        .collect())
}

/// Where the app's packages on `os` have a system library its prebuilt `package` has (none: the system's).
fn shipped_where(package: Option<&str>, os: &str) -> String {
    let left_out = package.map(crate::prebuilt::libmpv_left_out).unwrap_or_default();
    if os == "linux"
        && let Some(package) = package
        && !left_out.is_empty()
    {
        return format!(
            "AppImage, Flatpak, the .tar.gz: {package}, built without {} (FFmpeg's decoders and encoders of them; the \
             .deb, .rpm and AUR package depend on the system's, whose codecs are the distribution's)",
            left_out.join(", ")
        );
    }
    match (package, os) {
        (Some("libmpv"), "linux") => "AppImage, Flatpak (the .deb, .rpm and AUR package depend on the system's)",
        (Some(_), "linux") => {
            "the .tar.gz, AppImage and Flatpak where its prebuilt package is installed for the target (else, and in \
             the .deb, .rpm and AUR package, the system's)"
        }
        (Some("lavapipe" | "vulkan-loader"), "windows") => {
            "the folder and .zip (unless --no-software-driver or --gpu-backend d3d11)"
        }
        (Some(_), "windows") => "the folder and .zip",
        _ => "the system's",
    }
    .to_string()
}

/// The license text of a prebuilt package the tool ships, where it carries one.
fn license_text(package: &str) -> Option<&'static str> {
    match package {
        "libmpv" => Some(include_str!("../windows-dist/libmpv.txt")),
        "lavapipe" => Some(include_str!("../windows-dist/mesa.txt")),
        "vulkan-loader" => Some(include_str!("../windows-dist/vulkan-loader.txt")),
        _ => None,
    }
}

/// The report as text.
pub fn to_text(r: &Report) -> String {
    let mut t = format!("{} {} ({}) for {}\n\n", r.app, r.app_version, r.app_license, r.target);
    t.push_str("KompozR: Apache-2.0 (its LICENSE and NOTICE)\n\nCrates built into the program:\n");
    for c in &r.crates {
        let whose = if c.kompozr { " [KompozR]" } else { "" };
        let files = if c.files.is_empty() && !c.kompozr { " (no license file in its source)" } else { "" };
        t.push_str(&format!("  {} {}: {}{whose}{files}\n", c.name, c.version, c.license));
    }
    let patents: Vec<&CrateLicense> = r.crates.iter().filter(|c| !c.patents.is_empty()).collect();
    if !patents.is_empty() {
        t.push_str("\nPatent licenses:\n");
        for c in patents {
            for p in &c.patents {
                t.push_str(&format!("  {} {}: {}\n", c.name, c.version, p.display()));
            }
        }
    }
    if !r.system.is_empty() {
        t.push_str("\nSystem libraries:\n");
        for s in &r.system {
            t.push_str(&format!("  {} ({}): for `{}`; {}\n", s.name, s.license, s.for_library, s.shipped));
        }
    }
    if !r.prebuilt.is_empty() {
        t.push_str("\nPrebuilt packages installed for this target:\n");
        for (name, version, license) in &r.prebuilt {
            t.push_str(&format!("  {name} {version}: {license}\n"));
        }
    }
    t
}

/// The report as JSON (an app's "Licences" screen's data).
pub fn to_json(r: &Report) -> String {
    let s = |v: &str| json::quote(v);
    let crates: Vec<String> = r
        .crates
        .iter()
        .map(|c| {
            format!(
                "{{\"name\":{},\"version\":{},\"license\":{},\"repository\":{},\"kompozr\":{},\"files\":[{}],\"patents\":[{}]}}",
                s(&c.name),
                s(&c.version),
                s(&c.license),
                s(&c.repository),
                c.kompozr,
                c.files.iter().map(|f| s(&f.to_string_lossy())).collect::<Vec<_>>().join(","),
                c.patents.iter().map(|f| s(&f.to_string_lossy())).collect::<Vec<_>>().join(",")
            )
        })
        .collect();
    let system: Vec<String> = r
        .system
        .iter()
        .map(|l| {
            format!(
                "{{\"name\":{},\"license\":{},\"for\":{},\"shipped\":{}}}",
                s(&l.name),
                s(&l.license),
                s(&l.for_library),
                s(&l.shipped)
            )
        })
        .collect();
    let prebuilt: Vec<String> = r
        .prebuilt
        .iter()
        .map(|(n, v, l)| format!("{{\"name\":{},\"version\":{},\"license\":{}}}", s(n), s(v), s(l)))
        .collect();
    format!(
        "{{\"format\":1,\"app\":{{\"name\":{},\"version\":{},\"license\":{}}},\"target\":{},\"kompozr\":{{\"license\":\"Apache-2.0\"}},\
         \"crates\":[{}],\"system\":[{}],\"prebuilt\":[{}]}}",
        s(&r.app),
        s(&r.app_version),
        s(&r.app_license),
        s(&r.target),
        crates.join(","),
        system.join(","),
        prebuilt.join(",")
    )
}

/// The folder a package ships: KompozR/, crates/<name>-<version>/, PATENTS/<name>-<version>/, system/,
/// THIRD-PARTY.txt and licenses.json.
pub fn write_folder(r: &Report, dir: &Path) -> Result<(), String> {
    let write = |path: &Path, bytes: &[u8]| -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
    };
    for (name, text) in &r.framework {
        write(&dir.join("KompozR").join(format!("{name}.txt")), text.as_bytes())?;
    }
    let windows = r.target.contains("-windows-");
    let mut list = String::from(
        "The crates built into the program, with their licenses (their license files: crates/<name>-<version>/; \
         patent licenses: PATENTS/).\n\n",
    );
    for c in &r.crates {
        let place = format!("{}-{}", c.name, c.version);
        for f in &c.files {
            let bytes = std::fs::read(f).map_err(|e| format!("{}: {e}", f.display()))?;
            write(&dir.join("crates").join(&place).join(f.file_name().unwrap_or_default()), &bytes)?;
        }
        for f in &c.patents {
            let bytes = std::fs::read(f).map_err(|e| format!("{}: {e}", f.display()))?;
            write(&dir.join("PATENTS").join(&place).join(f.file_name().unwrap_or_default()), &bytes)?;
        }
        let note = if c.files.is_empty() && !c.kompozr { " (no license file in its source)" } else { "" };
        let patent = if c.patents.is_empty() { "" } else { " (and a patent license: PATENTS/)" };
        list.push_str(&format!("{} {}: {}{note}{patent}\n  {}\n", c.name, c.version, c.license, c.repository));
    }
    for s in &r.system {
        list.push_str(&format!("\n{} ({}): for {}; {}\n", s.name, s.license, s.for_library, s.shipped));
        if let (Some(text), Some(package)) = (s.text, &s.package) {
            write(&dir.join("system").join(format!("{package}.txt")), text.as_bytes())?;
        }
    }
    let list = if windows { list.replace('\n', "\r\n") } else { list };
    write(&dir.join("THIRD-PARTY.txt"), list.as_bytes())?;
    write(&dir.join("licenses.json"), to_json(r).as_bytes())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("kompoz-licenses-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn crates_patents_and_files_are_found() {
        let dir = temp("crates");
        let av1 = dir.join("kompoz-av1");
        std::fs::create_dir_all(&av1).unwrap();
        std::fs::write(av1.join("LICENSE"), "BSD").unwrap();
        std::fs::write(av1.join("PATENTS"), "AOM").unwrap();
        std::fs::write(av1.join("README.md"), "").unwrap();
        let metadata = json::parse(&format!(
            r#"{{"packages":[{{"name":"kompoz-av1","version":"0.3.0","manifest_path":{}}}]}}"#,
            json::quote(&av1.join("Cargo.toml").to_string_lossy())
        ))
        .unwrap();
        let tree = "app v0.1.0 (/a)\t\t\nkompoz-av1 v0.3.0 (/k)\tBSD-2-Clause\thttps://github.com/kasimtmc/KompozR\n\
                    libc v0.2.1\tMIT OR Apache-2.0\thttps://github.com/rust-lang/libc\nkompoz-av1 v0.3.0 (/k) (*)\n";
        let crates = crates_of(tree, &metadata);
        assert_eq!(crates.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["app", "kompoz-av1", "libc"]);
        let av1_license = &crates[1];
        assert!(av1_license.kompozr);
        assert_eq!(av1_license.files, [av1.join("LICENSE")]);
        assert_eq!(av1_license.patents, [av1.join("PATENTS")]);
        assert!(!crates[2].kompozr && crates[2].files.is_empty());
        let report = Report {
            app: "app".into(),
            app_version: "0.1.0".into(),
            app_license: "MIT".into(),
            target: "x86_64-pc-windows-gnu".into(),
            framework: vec![("LICENSE".into(), "Apache".into())],
            crates: crates[1..].to_vec(),
            system: system_libraries(&kompozr_linked(&["kompoz-gpu", "kompoz-mpv"]), "x86_64-pc-windows-gnu", &[])
                .unwrap(),
            prebuilt: vec![("lavapipe".into(), "25.1.0".into(), "MIT".into())],
        };
        let out = dir.join("out");
        write_folder(&report, &out).unwrap();
        assert_eq!(std::fs::read_to_string(out.join("PATENTS/kompoz-av1-0.3.0/PATENTS")).unwrap(), "AOM");
        assert!(out.join("crates/kompoz-av1-0.3.0/LICENSE").is_file());
        let list = std::fs::read_to_string(out.join("THIRD-PARTY.txt")).unwrap();
        assert!(list.contains("\r\n") && list.contains("libc 0.2.1: MIT OR Apache-2.0 (no license file"));
        assert!(list.contains("GPL-2.0-or-later"));
        let data = json::parse(&std::fs::read_to_string(out.join("licenses.json")).unwrap()).unwrap();
        assert_eq!(data.get("crates").as_array().len(), 2);
        assert_eq!(data.get("system").as_array().len(), 3);
        assert_eq!(data.get("prebuilt").as_array()[0].get("name").as_str(), Some("lavapipe"));
        // (the license texts of the prebuilt packages shipped, by their names)
        for package in ["lavapipe", "vulkan-loader", "libmpv"] {
            assert!(out.join("system").join(format!("{package}.txt")).is_file(), "{package}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The crates `names` linked, with their system libraries and prebuilt packages as KompozR's manifests declare them.
    fn kompozr_linked(names: &[&str]) -> crate::linked::Linked {
        let packages = [
            (
                "kompoz-gpu",
                r#"{"part":"core","prebuilt":{"windows":["lavapipe","vulkan-loader"]},"system":[
                    {"name":"Vulkan loader","platforms":["linux","android"],"files":["libvulkan.so.1"]},
                    {"name":"Vulkan loader","platforms":["windows"],"files":["vulkan-1.dll"],"license":"Apache-2.0",
                     "shipped":"vulkan-loader"},
                    {"name":"Mesa's lavapipe","platforms":["windows"],"files":["vulkan_lvp.dll"],
                     "license":"MIT AND Apache-2.0 WITH LLVM-exception AND Zlib AND BSD-3-Clause","shipped":"lavapipe"}]}"#,
            ),
            (
                "kompoz-mpv",
                r#"{"part":"library","prebuilt":{"linux":["libmpv"],"windows":["libmpv"]},"system":[
                    {"name":"libmpv","platforms":["linux","windows","macos"],"files":["libmpv.so.2","libmpv-2.dll"],
                     "license":"GPL-2.0-or-later","shipped":"libmpv"}]}"#,
            ),
            (
                "kompoz-media",
                r#"{"part":"library","prebuilt":{"linux":["gstreamer-core","gstreamer-base","gstreamer-good"]},
                    "system":[{"name":"GStreamer","platforms":["linux"],"files":["libgstreamer-1.0.so.0"],
                               "license":"LGPL-2.1-or-later","shipped":"gstreamer-core"},
                              {"name":"CUDA","platforms":["linux"],"files":["libcuda.so.1"]}]}"#,
            ),
            (
                "kompoz-webview",
                r#"{"part":"library","prebuilt":{"linux":["wpewebkit"]},"system":[
                    {"name":"WPE WebKit","platforms":["linux"],"files":["libWPEWebKit-2.0.so.1"],
                     "license":"LGPL-2.1-or-later AND BSD-2-Clause","shipped":"wpewebkit"}]}"#,
            ),
        ];
        let mut metadata =
            String::from(r#"{"packages":[{"name":"app","version":"0.1.0","manifest_path":"/a/Cargo.toml"}"#);
        let mut tree = String::from("app v0.1.0 (/a)\n");
        for (name, kompoz) in packages.iter().filter(|(n, _)| names.contains(n)) {
            metadata.push_str(&format!(
                r#",{{"name":"{name}","version":"0.4.0","manifest_path":"/k/{name}/Cargo.toml","metadata":{{"kompoz":{kompoz}}}}}"#
            ));
            tree.push_str(&format!("{name} v0.4.0 (/k/{name})\n"));
        }
        metadata.push_str("]}");
        crate::linked::linked_of(&metadata, &tree, &crate::libraries::Table::default()).unwrap()
    }

    #[test]
    fn system_libraries_are_the_linked_crates_own_with_a_license() {
        let linux = "x86_64-unknown-linux-gnu";
        let all = ["kompoz-gpu", "kompoz-mpv", "kompoz-media", "kompoz-webview"];
        let system = |l: &[&str], t: &str| system_libraries(&kompozr_linked(l), t, &[]).unwrap();
        assert!(system(&["kompoz-gpu"], linux).is_empty());
        let names = |l: &[&str], t: &str| -> Vec<String> { system(l, t).into_iter().map(|s| s.name).collect() };
        // (CUDA has no license named: not listed)
        assert_eq!(names(&all, linux), ["libmpv", "GStreamer", "WPE WebKit"]);
        assert!(names(&all, "aarch64-linux-android").is_empty());
        assert!(names(&all, "wasm32-unknown-unknown").is_empty());
        assert_eq!(names(&["kompoz-gpu"], "x86_64-pc-windows-msvc"), ["Vulkan loader", "Mesa's lavapipe"]);
        let windows = system(&all, "x86_64-pc-windows-msvc");
        assert_eq!(windows[0].for_library, "kompoz-gpu");
        assert_eq!(windows[1].package.as_deref(), Some("lavapipe"));
        assert!(windows[1].text.is_some() && windows[1].shipped.contains("--no-software-driver"));
        // (libmpv on macOS: loaded, but no prebuilt package of it there: the system's)
        let macos = system(&all, "aarch64-apple-darwin");
        assert_eq!(
            (macos[0].name.as_str(), macos[0].shipped.as_str(), macos[0].package.as_deref()),
            ("libmpv", "the system's", None)
        );
        let gstreamer = &system(&["kompoz-media"], linux)[0];
        assert_eq!(gstreamer.package.as_deref(), Some("gstreamer-core"));
        assert!(gstreamer.text.is_none());
        // An app's libmpv without codecs: named as shipped, with what it leaves out; none of Windows' shipped.
        let hevc_vvc = vec!["hevc".to_string(), "vvc".into()];
        let mpv = &system_libraries(&kompozr_linked(&["kompoz-mpv"]), linux, &hevc_vvc).unwrap()[0];
        assert_eq!((mpv.name.as_str(), mpv.package.as_deref()), ("libmpv", Some("libmpv-no-hevc-vvc")));
        assert!(mpv.shipped.contains("libmpv-no-hevc-vvc, built without hevc, vvc (FFmpeg's decoders and encoders"));
        let windows = &system_libraries(&kompozr_linked(&["kompoz-mpv"]), "x86_64-pc-windows-msvc", &hevc_vvc).unwrap();
        assert_eq!((windows[0].package.as_deref(), windows[0].shipped.as_str()), (None, "the system's"));
        assert!(system_libraries(&kompozr_linked(&["kompoz-mpv"]), linux, &["hevc".to_string()]).is_err());
    }
}
