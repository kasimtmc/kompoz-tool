//! The store's prebuilt packages (repository.rs) as a Linux app runs with them: what of them an app's KompozR
//! crates need (their manifests' `[package.metadata.kompoz.prebuilt]`: [`needed`]), the environment that has the app load them (`kompoz dev` runs the app
//! with it), and the launcher that sets it in a package (`kompoz package linux`'s .tar.gz, AppImage and Flatpak
//! ship the packages beside the program, package/linux.rs).
//!
//! KompozR loads the libraries at run time by their names (`libgstreamer-1.0.so.0`, `libWPEWebKit-2.0.so.1`,
//! `libmpv.so.2`): `LD_LIBRARY_PATH` has each package's `lib/`. GStreamer finds its plugins by
//! `GST_PLUGIN_SYSTEM_PATH_1_0` (each package's `lib/gstreamer-1.0`, not the system's: theirs are another build),
//! its plugin scanner by `GST_PLUGIN_SCANNER_1_0` (`gstreamer-core/libexec/gstreamer-1.0/gst-plugin-scanner`), and
//! keeps their registry in a file of the app's own (`GST_REGISTRY_1_0`), not the system GStreamer's. WPE WebKit finds
//! its helper processes beside its library (the package's build does), and a package's libraries find those of the
//! packages they depend on by their RUNPATH (`$ORIGIN/../../<dependency>/lib`): the packages sit side by side,
//! as in the store.
//!
//! libmpv has builds without some codecs, their decoders and encoders (patent licensing): an app chooses one with its manifest's
//! `mpv = { codecs_left_out = ["hevc", "vvc"] }` (the manifest standard's `mpv.codecs_left_out`), and its
//! KompozR crates' `libmpv` is then that build's package ([`libmpv_package`], [`needed_by_app`]): installed by `kompoz
//! add`, run with by `kompoz dev`, shipped by `kompoz package linux` (its AppImage, Flatpak and .tar.gz; the .deb,
//! .rpm and AUR package depend on the system's libmpv, whose codecs are the distribution's). Only the sets the
//! repository builds are taken ([`LIBMPV_WITHOUT`]: packages/libmpv-linux.sh `--codecs-left-out`, each a package
//! of packages/packages.json), on Linux only (Windows' libmpv is mpv's own build, with every codec).

use crate::linked::Linked;
use crate::repository::{self, INSTALLED_FILE};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// The folder beside the program in a package that has the packages (`lib/<package>/packages/<name>/`).
pub const FOLDER: &str = "packages";

/// libmpv's package, as kompoz-mpv's manifest names it (`prebuilt.linux`, its system library's `shipped`).
pub const LIBMPV_PACKAGE: &str = "libmpv";

/// The libmpv builds without codecs (their decoders and encoders) the repository offers, by the codecs they leave out (in order): each
/// `packages/libmpv-linux.sh --codecs-left-out <codecs>`'s package, `libmpv-no-<codec>-<codec>…`, on Linux's
/// targets of packages/packages.json (a test holds them to it).
pub const LIBMPV_WITHOUT: &[&[&str]] = &[&["hevc", "vvc"]];

/// The libmpv package of an app's `mpv.codecs_left_out`: `libmpv` where it names none, else the build offered
/// without exactly those codecs (`libmpv-no-hevc-vvc`, the names in order, as the recipe names it); a
/// codec no build leaves out, or a set none leaves out exactly, refused with what is offered.
pub fn libmpv_package(left_out: &[String]) -> Result<String, String> {
    let mut codecs: Vec<&str> = left_out.iter().map(String::as_str).collect();
    codecs.sort_unstable();
    codecs.dedup();
    if codecs.is_empty() {
        return Ok(LIBMPV_PACKAGE.to_string());
    }
    let offered = || LIBMPV_WITHOUT.iter().map(|set| format!("[{}]", set.join(", "))).collect::<Vec<_>>().join(", ");
    if let Some(unknown) = codecs.iter().find(|c| !LIBMPV_WITHOUT.iter().any(|set| set.contains(c))) {
        return Err(format!(
            "[package.metadata.kompoz] mpv.codecs_left_out: {unknown:?} isn't a codec a libmpv package is built \
             without (the packages leave out: {})",
            offered()
        ));
    }
    if !LIBMPV_WITHOUT.contains(&codecs.as_slice()) {
        return Err(format!(
            "[package.metadata.kompoz] mpv.codecs_left_out = [{}]: no libmpv package is built without exactly \
             those codecs (the packages leave out: {})",
            codecs.join(", "),
            offered()
        ));
    }
    Ok(format!("{LIBMPV_PACKAGE}-no-{}", codecs.join("-")))
}

/// The codecs a libmpv package's build leaves out, by its name (`libmpv-no-hevc-vvc`: hevc, vvc; `libmpv`: none).
pub fn libmpv_left_out(package: &str) -> Vec<String> {
    match package.strip_prefix(LIBMPV_PACKAGE).and_then(|rest| rest.strip_prefix("-no-")) {
        Some(codecs) => codecs.split('-').map(String::from).collect(),
        None => Vec::new(),
    }
}

/// The prebuilt packages an app needs on `target` ([`needed`]), libmpv the build its manifest chooses
/// (`mpv_left_out`: its `mpv.codecs_left_out`; refused where the set isn't offered). On a target with no such build
/// (Windows': mpv's own, with every codec) libmpv is left out: none there is what the app asks for, and its
/// packaging refuses to ship one (package/windows.rs).
pub fn needed_by_app(linked: &Linked, target: &str, mpv_left_out: &[String]) -> Result<Vec<String>, String> {
    chosen(needed(linked, target), target, mpv_left_out)
}

/// `names` (a target's prebuilt packages) with libmpv the build of `mpv_left_out` ([`needed_by_app`]).
fn chosen(mut names: Vec<String>, target: &str, mpv_left_out: &[String]) -> Result<Vec<String>, String> {
    if mpv_left_out.is_empty() {
        return Ok(names);
    }
    let package = libmpv_package(mpv_left_out)?;
    if repository::target_os(target) == "linux" {
        names.iter_mut().filter(|n| *n == LIBMPV_PACKAGE).for_each(|n| *n = package.clone());
    } else {
        names.retain(|n| n != LIBMPV_PACKAGE);
    }
    Ok(names)
}

/// The error of a target with no libmpv without the codecs.
pub(crate) fn no_build_for(target: &str, left_out: &[String]) -> String {
    format!(
        "[package.metadata.kompoz] mpv.codecs_left_out = [{}]: no libmpv for {target} is built without them (the \
         libmpv packages without codecs are Linux's; Windows' is mpv's own build, with every codec)",
        left_out.join(", ")
    )
}

/// The prebuilt packages the crates an app links on `target` need there: their manifests' own
/// (`[package.metadata.kompoz.prebuilt]`, by the target's OS), in the crates' order.
pub fn needed(linked: &Linked, target: &str) -> Vec<String> {
    linked.prebuilt(repository::target_os(target))
}

/// The prebuilt packages `names` on a Linux `target`, in the store: those installed (name, folder), with those they
/// depend on, and the names of those that aren't.
pub fn linux_packages(names: &[String], target: &str) -> (Vec<(String, PathBuf)>, Vec<String>) {
    packages_in(&repository::store(), names, target)
}

pub(crate) fn packages_in(store: &Path, names: &[String], target: &str) -> (Vec<(String, PathBuf)>, Vec<String>) {
    let mut names: BTreeSet<String> = names.iter().cloned().collect();
    if repository::target_os(target) != "linux" {
        names.clear();
    }
    // (with the packages they depend on, as their installed records say)
    let (mut found, mut missing) = (Vec::new(), Vec::new());
    let mut todo: Vec<String> = names.into_iter().rev().collect();
    let mut seen = BTreeSet::new();
    while let Some(name) = todo.pop() {
        if !seen.insert(name.clone()) {
            continue;
        }
        let dir = store.join(target).join(&name);
        match std::fs::read_to_string(dir.join(INSTALLED_FILE)) {
            Ok(text) => {
                if let Ok(record) = kompoz_api_index::json::parse(&text) {
                    for d in record.get("depends").as_array() {
                        if let Some(d) = d.as_str() {
                            todo.push(d.to_string());
                        }
                    }
                }
                found.push((name, dir));
            }
            Err(_) => missing.push(name),
        }
    }
    found.sort();
    missing.sort();
    (found, missing)
}

/// The environment that has a program load `packages` (name, folder); `registry`: GStreamer's registry file for
/// it; `inherited`: the `LD_LIBRARY_PATH` it had (kept after the packages').
pub fn linux_env(packages: &[(String, PathBuf)], registry: &Path, inherited: Option<&str>) -> Vec<(String, String)> {
    let join = |dirs: Vec<PathBuf>| dirs.iter().map(|d| d.to_string_lossy().into_owned()).collect::<Vec<_>>().join(":");
    let libs: Vec<PathBuf> = packages.iter().map(|(_, d)| d.join("lib")).filter(|d| d.is_dir()).collect();
    let mut env = Vec::new();
    if !libs.is_empty() {
        let mut path = join(libs);
        if let Some(old) = inherited.filter(|o| !o.is_empty()) {
            path = format!("{path}:{old}");
        }
        env.push(("LD_LIBRARY_PATH".to_string(), path));
    }
    let plugins: Vec<PathBuf> =
        packages.iter().map(|(_, d)| d.join("lib/gstreamer-1.0")).filter(|d| d.is_dir()).collect();
    if !plugins.is_empty() {
        env.push(("GST_PLUGIN_SYSTEM_PATH_1_0".to_string(), join(plugins)));
        if let Some((_, core)) = packages.iter().find(|(n, _)| n == "gstreamer-core") {
            let scanner = core.join("libexec/gstreamer-1.0/gst-plugin-scanner");
            env.push(("GST_PLUGIN_SCANNER_1_0".to_string(), scanner.to_string_lossy().into_owned()));
        }
        env.push(("GST_REGISTRY_1_0".to_string(), registry.to_string_lossy().into_owned()));
    }
    env
}

/// A launcher (POSIX shell) that runs `program` with the environment of the packages `names` in `packages` (both
/// shell words relative to `$here`, the launcher's own folder, links followed), GStreamer's registry in the user's
/// cache (`~/.cache/<id>/`): the .tar.gz's `bin/<program>`, the AppImage's AppRun. `layout`: which of the
/// packages have plugins, a scanner, libraries ([`Layout`]).
pub fn linux_launcher(name: &str, id: &str, packages: &str, program: &str, layout: &[Layout]) -> String {
    let dir = |n: &str, sub: &str| format!("$p/{n}/{sub}");
    let libs: Vec<String> = layout.iter().filter(|l| l.lib).map(|l| dir(&l.name, "lib")).collect();
    let plugins: Vec<String> = layout.iter().filter(|l| l.plugins).map(|l| dir(&l.name, "lib/gstreamer-1.0")).collect();
    let mut text = format!(
        "#!/bin/sh\n# {name}: its program run with the prebuilt packages beside it (KompozR's libraries load them by\n\
         # name; GStreamer's plugins, scanner and registry its own).\n\
         here=\"$(dirname \"$(readlink -f \"$0\")\")\"\np=\"$here/{packages}\"\n"
    );
    if !libs.is_empty() {
        text += &format!("export LD_LIBRARY_PATH=\"{}${{LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}}\"\n", libs.join(":"));
    }
    if !plugins.is_empty() {
        text += &format!("export GST_PLUGIN_SYSTEM_PATH_1_0=\"{}\"\n", plugins.join(":"));
        if layout.iter().any(|l| l.scanner) {
            text += "export GST_PLUGIN_SCANNER_1_0=\"$p/gstreamer-core/libexec/gstreamer-1.0/gst-plugin-scanner\"\n";
        }
        text += &format!(
            "export GST_REGISTRY_1_0=\"${{XDG_CACHE_HOME:-$HOME/.cache}}/{id}/gstreamer-1.0-registry-$(uname -m).bin\"\n"
        );
    }
    text += &format!("exec \"$here/{program}\" \"$@\"\n");
    text
}

/// What a package has that the launcher points at.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub name: String,
    pub lib: bool,
    pub plugins: bool,
    pub scanner: bool,
}

impl Layout {
    pub fn of(name: &str, dir: &Path) -> Layout {
        Layout {
            name: name.to_string(),
            lib: dir.join("lib").is_dir(),
            plugins: dir.join("lib/gstreamer-1.0").is_dir(),
            scanner: dir.join("libexec/gstreamer-1.0/gst-plugin-scanner").is_file(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_store(root: &Path, target: &str, names: &[&str]) {
        for name in names {
            let dir = root.join(target).join(name);
            std::fs::create_dir_all(dir.join("lib")).unwrap();
            std::fs::write(dir.join(INSTALLED_FILE), "{}").unwrap();
            if name.starts_with("gstreamer-") {
                std::fs::create_dir_all(dir.join("lib/gstreamer-1.0")).unwrap();
            }
            if *name == "gstreamer-core" {
                std::fs::create_dir_all(dir.join("libexec/gstreamer-1.0")).unwrap();
                std::fs::write(dir.join("libexec/gstreamer-1.0/gst-plugin-scanner"), "").unwrap();
            }
        }
    }

    #[test]
    fn the_packages_of_the_apps_libraries_are_found_and_the_missing_said() {
        let root = std::env::temp_dir().join(format!("kompoz-prebuilt-find-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let target = "x86_64-unknown-linux-gnu";
        fake_store(&root, target, &["gstreamer-core", "gstreamer-base", "wpewebkit", "libmpv"]);
        let owned = |n: &[&str]| -> Vec<String> { n.iter().map(|s| s.to_string()).collect() };
        let media_and_webview = owned(&["gstreamer-core", "gstreamer-base", "gstreamer-good", "wpewebkit"]);
        let (found, missing) = packages_in(&root, &media_and_webview, target);
        let names: Vec<&str> = found.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["gstreamer-base", "gstreamer-core", "wpewebkit"]);
        assert_eq!(missing, ["gstreamer-good"]);
        // (libmpv is installed, but the app hasn't asked for it; nothing for Windows' target here)
        assert!(packages_in(&root, &media_and_webview, "x86_64-pc-windows-gnu").0.is_empty());
        // The packages a package depends on (its installed record's), with it.
        fake_store(&root, target, &["gstreamer-libav"]);
        std::fs::write(root.join(target).join("wpewebkit").join(INSTALLED_FILE), "{\"depends\":[\"gstreamer-libav\"]}")
            .unwrap();
        let (found, missing) = packages_in(&root, &owned(&["wpewebkit"]), target);
        let names: Vec<&str> = found.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["gstreamer-libav", "wpewebkit"]);
        assert!(missing.is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_apps_codecs_left_out_choose_an_offered_libmpv_build() {
        let owned = |n: &[&str]| -> Vec<String> { n.iter().map(|s| s.to_string()).collect() };
        assert_eq!(libmpv_package(&[]).unwrap(), "libmpv");
        assert_eq!(libmpv_package(&owned(&["hevc", "vvc"])).unwrap(), "libmpv-no-hevc-vvc");
        // (in any order, each once)
        assert_eq!(libmpv_package(&owned(&["vvc", "hevc", "vvc"])).unwrap(), "libmpv-no-hevc-vvc");
        let unknown = libmpv_package(&owned(&["hevc", "hvec"])).unwrap_err();
        assert!(unknown.contains("\"hvec\" isn't a codec a libmpv package is built without"), "{unknown}");
        assert!(unknown.contains("[hevc, vvc]"), "{unknown}");
        let not_offered = libmpv_package(&owned(&["hevc"])).unwrap_err();
        assert!(not_offered.contains("no libmpv package is built without exactly those codecs"), "{not_offered}");
        assert_eq!(libmpv_left_out("libmpv-no-hevc-vvc"), ["hevc", "vvc"]);
        assert!(libmpv_left_out("libmpv").is_empty() && libmpv_left_out("wpewebkit").is_empty());
        for set in LIBMPV_WITHOUT {
            let package = libmpv_package(&owned(set)).unwrap();
            assert_eq!(libmpv_left_out(&package), owned(set));
        }
        // A target's packages: libmpv the build on Linux, left out on Windows (no such build there).
        let hevc_vvc = owned(&["hevc", "vvc"]);
        let linux = owned(&["gstreamer-core", "libmpv"]);
        assert_eq!(chosen(linux.clone(), "aarch64-unknown-linux-gnu", &[]).unwrap(), linux);
        assert_eq!(
            chosen(linux, "aarch64-unknown-linux-gnu", &hevc_vvc).unwrap(),
            ["gstreamer-core", "libmpv-no-hevc-vvc"]
        );
        assert_eq!(chosen(owned(&["lavapipe", "libmpv"]), "x86_64-pc-windows-msvc", &hevc_vvc).unwrap(), ["lavapipe"]);
        assert!(chosen(owned(&["libmpv"]), "aarch64-unknown-linux-gnu", &owned(&["hevc"])).is_err());
    }

    /// Each build [`LIBMPV_WITHOUT`] offers is a package of packages/packages.json, built by libmpv-linux.sh for
    /// Linux's targets, and the recipe's dry run names the same package and configures FFmpeg without the codecs'
    /// decoders and encoders (each codec's own and its hardware ones); a codec's name it doesn't take refused.
    #[cfg(unix)]
    #[test]
    fn the_offered_builds_are_the_recipes() {
        let packages = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages");
        let Ok(text) = std::fs::read_to_string(packages.join("packages.json")) else {
            eprintln!("skipped: no packages/ beside the crate (a published crate's tests)");
            return;
        };
        let meta = kompoz_api_index::json::parse(&text).unwrap();
        let recipe = packages.join("libmpv-linux.sh");
        let dry_run = |target: &str, args: &[&str]| {
            let output = std::process::Command::new("bash")
                .arg(&recipe)
                .arg(target)
                .args(args)
                .arg("--dry-run")
                .env("OUT", std::env::temp_dir())
                .output()
                .unwrap();
            (output.status.success(), String::from_utf8_lossy(&output.stdout).into_owned())
        };
        for set in LIBMPV_WITHOUT {
            let codecs: Vec<String> = set.iter().map(|s| s.to_string()).collect();
            let name = libmpv_package(&codecs).unwrap();
            let entry = meta
                .get("packages")
                .as_array()
                .iter()
                .find(|p| p.get("name").as_str() == Some(name.as_str()))
                .cloned()
                .unwrap_or_else(|| panic!("{name} isn't in packages/packages.json"));
            let targets = entry.get("targets").strings();
            assert!(!targets.is_empty() && targets.iter().all(|t| t.contains("-linux-")), "{targets:?}");
            assert_eq!(entry.get("libraries").strings(), ["mpv"]);
            for target in &targets {
                // (the codecs given in another order: the package's name is the same)
                let mut given: Vec<&str> = set.to_vec();
                given.reverse();
                let (ok, out) = dry_run(target, &["--codecs-left-out", &given.join(",")]);
                assert!(ok, "{out}");
                assert!(out.contains(&format!("package: {name} ({target})")), "{out}");
                let patterns: Vec<String> = set.iter().flat_map(|c| [c.to_string(), format!("{c}_*")]).collect();
                let line = out.lines().find(|l| l.starts_with("ffmpeg configure: ")).unwrap();
                let patterns = patterns.join(",");
                let disabled = format!(" --disable-decoder={patterns} --disable-encoder={patterns}");
                assert!(line.ends_with(&disabled), "{line}");
                assert!(
                    line.contains(" --enable-libdav1d --enable-vaapi ") && !line.contains("--enable-gpl"),
                    "{line}"
                );
            }
        }
        // libmpv itself: every codec.
        let (ok, out) = dry_run("x86_64-unknown-linux-gnu", &[]);
        assert!(ok && out.contains("package: libmpv (x86_64-unknown-linux-gnu)"), "{out}");
        assert!(!out.contains("--disable-decoder") && !out.contains("--disable-encoder"), "{out}");
        assert!(!dry_run("x86_64-unknown-linux-gnu", &["--codecs-left-out", "H.265"]).0);
    }

    #[test]
    fn the_environment_has_the_libraries_plugins_scanner_and_registry() {
        let root = std::env::temp_dir().join(format!("kompoz-prebuilt-env-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let target = "aarch64-unknown-linux-gnu";
        fake_store(&root, target, &["gstreamer-core", "gstreamer-base", "gstreamer-good", "wpewebkit"]);
        let wanted: Vec<String> =
            ["gstreamer-core", "gstreamer-base", "gstreamer-good", "wpewebkit"].iter().map(|s| s.to_string()).collect();
        let (found, _) = packages_in(&root, &wanted, target);
        let env = linux_env(&found, Path::new("/r/registry.bin"), Some("/old"));
        let get = |k: &str| env.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone()).unwrap();
        let s = root.join(target).to_string_lossy().into_owned();
        assert_eq!(
            get("LD_LIBRARY_PATH"),
            format!("{s}/gstreamer-base/lib:{s}/gstreamer-core/lib:{s}/gstreamer-good/lib:{s}/wpewebkit/lib:/old")
        );
        assert_eq!(
            get("GST_PLUGIN_SYSTEM_PATH_1_0"),
            format!(
                "{s}/gstreamer-base/lib/gstreamer-1.0:{s}/gstreamer-core/lib/gstreamer-1.0:{s}/gstreamer-good/lib/gstreamer-1.0"
            )
        );
        assert_eq!(
            get("GST_PLUGIN_SCANNER_1_0"),
            format!("{s}/gstreamer-core/libexec/gstreamer-1.0/gst-plugin-scanner")
        );
        assert_eq!(get("GST_REGISTRY_1_0"), "/r/registry.bin");
        // Without GStreamer's packages, none of its variables.
        let wpe: Vec<_> = found.into_iter().filter(|(n, _)| n == "wpewebkit").collect();
        let env = linux_env(&wpe, Path::new("/r"), None);
        assert_eq!(env.len(), 1);
        assert_eq!(env[0], ("LD_LIBRARY_PATH".to_string(), format!("{s}/wpewebkit/lib")));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The launcher run by the shell: the program it runs sees the packages' environment, its arguments, and its own
    /// folder found through a link to the launcher (the .tar.gz's bin/ copied into ~/.local).
    #[cfg(unix)]
    #[test]
    fn the_launcher_runs_the_program_with_the_packages_environment() {
        let root = std::env::temp_dir().join(format!("kompoz-prebuilt-launcher-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let lib = root.join("lib/app");
        let packages = lib.join(FOLDER);
        fake_store(&packages, "", &["gstreamer-core", "wpewebkit"]);
        let layout = vec![
            Layout::of("gstreamer-core", &packages.join("gstreamer-core")),
            Layout::of("wpewebkit", &packages.join("wpewebkit")),
        ];
        assert!(layout[0].plugins && layout[0].scanner && !layout[1].plugins);
        std::fs::write(
            lib.join("app.bin"),
            "#!/bin/sh\necho \"$LD_LIBRARY_PATH|$GST_PLUGIN_SYSTEM_PATH_1_0|$GST_PLUGIN_SCANNER_1_0|$GST_REGISTRY_1_0|$*\"\n",
        )
        .unwrap();
        let text = linux_launcher("App", "org.example.App", FOLDER, "app.bin", &layout);
        let launcher = lib.join("app");
        std::fs::write(&launcher, &text).unwrap();
        use std::os::unix::fs::PermissionsExt;
        for f in [&launcher, &lib.join("app.bin")] {
            std::fs::set_permissions(f, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        std::fs::create_dir_all(root.join("bin")).unwrap();
        std::os::unix::fs::symlink("../lib/app/app", root.join("bin/app")).unwrap();
        let output = std::process::Command::new(root.join("bin/app"))
            .args(["one", "two"])
            .env("LD_LIBRARY_PATH", "/old")
            .env("XDG_CACHE_HOME", "/cache")
            .output()
            .unwrap();
        let out = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let p = std::fs::canonicalize(&packages).unwrap().to_string_lossy().into_owned();
        let parts: Vec<&str> = out.split('|').collect();
        assert_eq!(parts[0], format!("{p}/gstreamer-core/lib:{p}/wpewebkit/lib:/old"));
        assert_eq!(parts[1], format!("{p}/gstreamer-core/lib/gstreamer-1.0"));
        assert_eq!(parts[2], format!("{p}/gstreamer-core/libexec/gstreamer-1.0/gst-plugin-scanner"));
        assert!(parts[3].starts_with("/cache/org.example.App/gstreamer-1.0-registry-"), "{out}");
        assert_eq!(parts[4], "one two");
        let _ = std::fs::remove_dir_all(&root);
    }
}
