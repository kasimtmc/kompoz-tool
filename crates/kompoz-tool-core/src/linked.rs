//! (stage 20) The KompozR libraries in an app's build for a target, and their platform parts: what its packages
//! ship. An app ships only what it added — the libraries its Cargo.toml enables (the umbrella's features, or a
//! library's crate depended on directly) — never the others' Android modules, permissions, JavaScript or system
//! packages.
//!
//! The crates are the app's resolved dependency graph for the target: `cargo tree -p <app> --target <target> -e
//! normal` (cargo's own resolution for that one package: its features as its manifest enables them, not unified
//! with the rest of a workspace's, which `cargo metadata`'s resolve is), normal edges only (a build-dependency runs
//! on the build's machine and ships nothing; a dev-dependency isn't built into the app), as the program's licenses
//! are listed (windows_dist.rs). Where each is (a path's folder, a git checkout's, the registry's) and its
//! `[package.metadata.kompoz]` come from `cargo metadata`; which library a crate is part of from the umbrella's
//! table (`libraries.txt` beside the app's `kompoz`'s manifest), else from the crate's own
//! `[package.metadata.kompoz]` `part` (KompozR's versioning: each package says which library it is part of).
//!
//! A crate's platform parts:
//! - Android: its Gradle module, `android/` beside its manifest (kompoz-platform's is `:kompoz`, the others' their
//!   crate's name, `:kompoz-camera`), with its manifest's permissions and components — merged into the app's only
//!   when the module is included. The app's Gradle settings find the same list themselves (`./gradlew` alone), by
//!   the same rule ([`ANDROID_PREFIX`]), and write it to `build/kompozr-modules.txt`, which `kompoz package
//!   android --check` compares with this one's.
//! - The web: its JavaScript module, `[package.metadata.kompoz.web]` (`module`, `files`).
//! - The desktops: what the libraries ask of the system (package/system.rs, package/linux.rs: GStreamer for media,
//!   WPE WebKit for the WebView, libmpv, polkit, a Flatpak's D-Bus names and devices).

use crate::json::{self, Json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

/// The target an Android app's graph is read for (its ABIs' graphs are the same: KompozR's crates choose by OS).
pub(crate) const ANDROID_TARGET: &str = "aarch64-linux-android";
/// The web's.
pub(crate) const WEB_TARGET: &str = "wasm32-unknown-unknown";
/// Which crates' Android modules an app includes (the Gradle settings' rule, said in their comment): a crate of the
/// app's graph whose name starts with `kompoz` and whose folder has `android/build.gradle.kts`.
pub(crate) const ANDROID_PREFIX: &str = "kompoz";
/// The list the app's Gradle settings write (`<project>/build/kompozr-modules.txt`: a crate's name per line).
pub(crate) const GRADLE_LIST: &str = "build/kompozr-modules.txt";

/// A crate of the app's build.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LinkedCrate {
    /// Its package's name (`kompoz-media`).
    pub name: String,
    /// Its version (`0.3.0`).
    pub version: String,
    /// Its folder (its manifest's).
    pub dir: PathBuf,
    /// The KompozR library it is part of (the umbrella's table; `core` for the core's crates), if it is one's.
    pub library: Option<String>,
    /// Its JavaScript on the web (`[package.metadata.kompoz.web]`'s `module`, `files`), in its folder.
    pub web_module: Option<PathBuf>,
    pub web_files: Vec<PathBuf>,
}

/// A KompozR crate's Android module.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct AndroidModule {
    /// Its crate's name.
    pub krate: String,
    /// Its Gradle project's path (`:kompoz`, `:kompoz-camera`).
    pub project: String,
    /// Its crate's version.
    pub version: String,
    /// Its folder (`<crate>/android`).
    pub dir: PathBuf,
}

/// The crates of an app's build for a target, in the order `cargo tree` meets them (the app first; a crate before
/// those it links), each once.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Linked {
    pub crates: Vec<LinkedCrate>,
}

impl Linked {
    /// The KompozR libraries among them (`core`, `media`, `camera`, …).
    pub fn libraries(&self) -> BTreeSet<&str> {
        self.crates.iter().filter_map(|c| c.library.as_deref()).collect()
    }

    pub fn has_library(&self, library: &str) -> bool {
        self.crates.iter().any(|c| c.library.as_deref() == Some(library))
    }

    /// Their Android modules ([`ANDROID_PREFIX`]), by project path.
    pub fn android_modules(&self) -> Vec<AndroidModule> {
        let mut modules: Vec<AndroidModule> = self
            .crates
            .iter()
            .filter(|c| c.name.starts_with(ANDROID_PREFIX) && c.dir.join("android/build.gradle.kts").is_file())
            .map(|c| AndroidModule {
                krate: c.name.clone(),
                project: project_of(&c.name),
                version: c.version.clone(),
                dir: c.dir.join("android"),
            })
            .collect();
        modules.sort_by(|a, b| a.project.cmp(&b.project));
        modules
    }
}

/// A KompozR crate's Gradle project path: kompoz-platform's module is `:kompoz` (the one the libraries' modules
/// compile against), every other its crate's name.
pub(crate) fn project_of(krate: &str) -> String {
    if krate == "kompoz-platform" { ":kompoz".to_string() } else { format!(":{krate}") }
}

/// The app's crates for `target`: `cargo tree` and `cargo metadata` run for the package (`manifest`: its own; else
/// `package` of the workspace at `root`), the libraries from the table of the `kompoz` in its graph. (Not
/// `--offline` here: cargo's own offline setting holds, as for every command's cargo.)
pub(crate) fn linked(root: &Path, manifest: Option<&Path>, package: &str, target: &str) -> Result<Linked, String> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let run = |command: &mut Command, what: &str| -> Result<String, String> {
        let output = command.output().map_err(|e| format!("cargo {what}: {e}"))?;
        if !output.status.success() {
            return Err(format!("cargo {what}: {}", String::from_utf8_lossy(&output.stderr).trim()));
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    };
    let tree = run(
        crate::windows_dist::cargo_for(&cargo, root, manifest, "tree")
            .args(["-p", package, "--target", target, "-e", "normal", "--prefix", "none", "--format", "{p}"]),
        "tree",
    )?;
    let metadata = run(
        crate::windows_dist::cargo_for(&cargo, root, manifest, "metadata").args([
            "--format-version",
            "1",
            "--filter-platform",
            target,
        ]),
        "metadata",
    )?;
    let metadata = json::parse(&metadata)?;
    let table = umbrella_table(&metadata)?;
    Ok(linked_of(&metadata, &tree, &table))
}

/// The libraries' table of the umbrella crate (`kompoz`) `cargo metadata` has, the newest where several are — or, an
/// app depending on KompozR's crates directly, the umbrella's beside its core's crate where cargo has it
/// (`compat::tested_dir`); an empty one where none is (a third-party library is then named by its crate).
pub(crate) fn umbrella_table(metadata: &Json) -> Result<crate::libraries::Table, String> {
    match crate::compat::tested_dir(metadata) {
        Some(dir) if dir.join(crate::libraries::FILE).is_file() => crate::libraries::Table::of_umbrella(&dir),
        _ => Ok(crate::libraries::Table::default()),
    }
}

/// [`linked`] of `cargo tree --prefix none --format {p}`'s lines (`name vX.Y.Z (source)`, ` (*)` after one met
/// again) and `cargo metadata`'s packages.
pub(crate) fn linked_of(metadata: &Json, tree: &str, table: &crate::libraries::Table) -> Linked {
    let packages: BTreeMap<(&str, &str), &Json> = metadata
        .get("packages")
        .as_array()
        .iter()
        .filter_map(|p| Some(((p.get("name").as_str()?, p.get("version").as_str()?), p)))
        .collect();
    let mut seen = BTreeSet::new();
    let mut crates = Vec::new();
    for line in tree.lines() {
        let mut words = line.split_whitespace();
        let (Some(name), Some(version)) = (words.next(), words.next()) else { continue };
        let version = version.trim_start_matches('v');
        if !seen.insert((name, version)) {
            continue;
        }
        let Some(p) = packages.get(&(name, version)) else { continue };
        let Some(dir) = p.get("manifest_path").as_str().map(Path::new).and_then(Path::parent) else { continue };
        let web = p.get("metadata").get("kompoz").get("web");
        crates.push(LinkedCrate {
            name: name.to_string(),
            version: version.to_string(),
            dir: dir.to_path_buf(),
            library: table
                .library_of(&name.replace('-', "_"))
                .map(|l| l.name.clone())
                // (a library the table hasn't: a third-party one, named by its crate; `part` says only what it is)
                .or_else(|| {
                    matches!(p.get("metadata").get("kompoz").get("part").as_str(), Some("library" | "tool"))
                        .then(|| name.to_string())
                }),
            web_module: web.get("module").as_str().map(|m| dir.join(m)),
            web_files: web.get("files").strings().iter().map(|f| dir.join(f)).collect(),
        });
    }
    Linked { crates }
}

/// Every KompozR crate with an Android module among the packages cargo resolved for the app's workspace (`cargo
/// metadata`'s: every library the umbrella can enable is there, enabled or not), by project path: what an app could
/// include, those it doesn't link among them.
pub(crate) fn available_android_modules(root: &Path, manifest: Option<&Path>) -> Result<Vec<AndroidModule>, String> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = crate::windows_dist::cargo_for(&cargo, root, manifest, "metadata")
        .args(["--format-version", "1"])
        .output()
        .map_err(|e| format!("cargo metadata: {e}"))?;
    if !output.status.success() {
        return Err(format!("cargo metadata: {}", String::from_utf8_lossy(&output.stderr).trim()));
    }
    let metadata = json::parse(&String::from_utf8_lossy(&output.stdout))?;
    let mut modules: Vec<AndroidModule> = metadata
        .get("packages")
        .as_array()
        .iter()
        .filter_map(|p| {
            let name = p.get("name").as_str()?;
            let dir = Path::new(p.get("manifest_path").as_str()?).parent()?;
            (name.starts_with(ANDROID_PREFIX) && dir.join("android/build.gradle.kts").is_file()).then(|| {
                AndroidModule {
                    krate: name.to_string(),
                    project: project_of(name),
                    version: p.get("version").as_str().unwrap_or_default().to_string(),
                    dir: dir.join("android"),
                }
            })
        })
        .collect();
    modules.sort_by(|a, b| a.project.cmp(&b.project));
    modules.dedup_by(|a, b| a.project == b.project);
    Ok(modules)
}

/// The permissions an Android module's manifest asks for (`<uses-permission android:name="…">`).
pub(crate) fn manifest_permissions(manifest: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for element in manifest.split('<').filter(|e| e.starts_with("uses-permission")) {
        if let Some(rest) = element.split("android:name=\"").nth(1)
            && let Some((name, _)) = rest.split_once('"')
        {
            found.insert(name.to_string());
        }
    }
    found
}

/// The permissions of the modules' own manifests (`src/main/AndroidManifest.xml`).
pub(crate) fn module_permissions(modules: &[AndroidModule]) -> Result<BTreeSet<String>, String> {
    let mut found = BTreeSet::new();
    for m in modules {
        let manifest = m.dir.join("src/main/AndroidManifest.xml");
        if manifest.is_file() {
            found.extend(manifest_permissions(
                &std::fs::read_to_string(&manifest).map_err(|e| format!("{}: {e}", manifest.display()))?,
            ));
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(root: &Path) -> crate::libraries::Table {
        crate::libraries::Table::parse(&std::fs::read_to_string(root.join(crate::libraries::TABLE)).unwrap()).unwrap()
    }

    /// A graph of KompozR's own crates (their real folders, in the tests' checkout), as `cargo tree` and `cargo
    /// metadata` say it.
    fn fixture(root: &Path, app: &str, crates: &[&str]) -> Linked {
        let package = |name: &str, dir: PathBuf, web: &str| {
            format!(
                r#"{{"name":"{name}","version":"0.3.0","id":"{name}","manifest_path":"{}","metadata":{web}}}"#,
                // (JSON's string: a Windows path's backslashes escaped)
                dir.join("Cargo.toml").display().to_string().replace('\\', "\\\\")
            )
        };
        let mut packages = vec![package(app, root.join("examples").join(app), "null")];
        let mut tree = format!("{app} v0.3.0 (/w/{app})\n");
        for c in crates {
            let rel = crate::framework::relative(&crate::framework::crate_dir(root, c).unwrap(), root);
            let rel = rel.to_string_lossy().replace('\\', "/");
            let manifest = std::fs::read_to_string(root.join(&rel).join("Cargo.toml")).unwrap();
            let web = if manifest.contains("[package.metadata.kompoz.web]") {
                r#"{"kompoz":{"web":{"module":"src/web/x.js"}}}"#
            } else {
                "null"
            };
            packages.push(package(c, root.join(&rel), web));
            tree.push_str(&format!("{c} v0.3.0 (/w/{rel})\n{c} v0.3.0 (/w/{rel}) (*)\n"));
        }
        // (a registry crate: no KompozR library's)
        packages.push(r#"{"name":"libc","version":"0.2.1","id":"libc","manifest_path":"/r/libc/Cargo.toml"}"#.into());
        tree.push_str("libc v0.2.1\n");
        let metadata = json::parse(&format!(r#"{{"packages":[{}]}}"#, packages.join(","))).unwrap();
        linked_of(&metadata, &tree, &table(root))
    }

    /// Every crate's folder of the checkout.
    fn crate_dirs(root: &Path) -> Vec<PathBuf> {
        crate::framework::CRATE_GROUPS
            .iter()
            .flat_map(|g| std::fs::read_dir(root.join(g)).unwrap().flatten().map(|e| e.path()))
            .filter(|p| p.is_dir())
            .collect()
    }

    /// A third-party library (`part = "library"`), which no table has: named by its crate.
    #[test]
    fn a_third_party_library_is_named_by_its_crate() {
        let metadata = json::parse(
            r#"{"packages":[{"name":"app","version":"0.1.0","manifest_path":"/a/Cargo.toml"},
            {"name":"kompoz-maps","version":"1.0.0","manifest_path":"/m/Cargo.toml",
             "metadata":{"kompoz":{"part":"library","core":"0.3"}}}]}"#,
        )
        .unwrap();
        let linked = linked_of(&metadata, "app v0.1.0\nkompoz-maps v1.0.0\n", &crate::libraries::Table::default());
        assert_eq!(linked.libraries(), BTreeSet::from(["kompoz-maps"]));
        assert!(umbrella_table(&metadata).unwrap().libraries.is_empty());
    }

    const CORE: &[&str] = &["kompoz-runtime", "kompoz-ui", "kompoz-foundation", "kompoz-platform", "kompoz-web"];

    #[test]
    fn a_core_app_gets_the_cores_module_alone() {
        let Some(root) = crate::framework::checkout_for_tests() else { return };
        let linked = fixture(&root, "counter", CORE);
        assert_eq!(linked.crates.len(), CORE.len() + 2, "each crate once");
        assert_eq!(linked.libraries(), BTreeSet::from(["core"]));
        let modules: Vec<String> = linked.android_modules().into_iter().map(|m| m.project).collect();
        assert_eq!(modules, [":kompoz"]);
        assert!(module_permissions(&linked.android_modules()).unwrap().is_empty());
        assert!(linked.crates.iter().all(|c| c.web_module.is_none()));
    }

    #[test]
    fn an_app_with_the_camera_gets_its_module_and_permission() {
        let crates: Vec<&str> = CORE.iter().copied().chain(["kompoz-camera"]).collect();
        let Some(root) = crate::framework::checkout_for_tests() else { return };
        let linked = fixture(&root, "snap", &crates);
        assert_eq!(linked.libraries(), BTreeSet::from(["camera", "core"]));
        let modules = linked.android_modules();
        assert_eq!(modules.iter().map(|m| m.project.as_str()).collect::<Vec<_>>(), [":kompoz", ":kompoz-camera"]);
        assert_eq!(module_permissions(&modules).unwrap(), BTreeSet::from(["android.permission.CAMERA".to_string()]));
    }

    #[test]
    fn the_manifests_permissions_are_read() {
        let text = "<manifest>\n  <uses-permission android:name=\"android.permission.CAMERA\" />\n  \
                    <uses-permission-sdk-23 android:name=\"a.B\"/>\n  <uses-feature android:name=\"c.D\"/>\n</manifest>";
        assert_eq!(manifest_permissions(text), BTreeSet::from(["a.B".to_string(), "android.permission.CAMERA".into()]));
    }

    /// The real examples' graphs (`cargo tree`, `cargo metadata`: offline where cargo is): the counter (the core's
    /// crates alone) and the showcase (`full`).
    #[test]
    fn the_examples_get_what_they_added() {
        let Some(root) = crate::framework::checkout_for_tests() else { return };
        let counter = linked(&root, None, "counter", ANDROID_TARGET).unwrap();
        assert_eq!(counter.libraries(), BTreeSet::from(["core"]));
        assert_eq!(counter.android_modules().iter().map(|m| m.project.as_str()).collect::<Vec<_>>(), [":kompoz"]);
        let web = linked(&root, None, "counter", WEB_TARGET).unwrap();
        assert!(web.crates.iter().all(|c| c.web_module.is_none()), "{:?}", web.crates);
        // (every library with an Android module: the crates' android/ folders)
        let showcase = linked(&root, None, "showcase", ANDROID_TARGET).unwrap();
        let all: BTreeSet<String> = crate_dirs(&root)
            .into_iter()
            .filter(|d| d.join("android/build.gradle.kts").is_file())
            .map(|d| project_of(&d.file_name().unwrap().to_string_lossy()))
            .collect();
        let modules: BTreeSet<String> = showcase.android_modules().into_iter().map(|m| m.project).collect();
        assert_eq!(modules, all);
        let table = table(&root);
        let every: BTreeSet<&str> = table.libraries.iter().map(|l| l.name.as_str()).filter(|l| *l != "test").collect();
        assert!(every.is_subset(&showcase.libraries()), "{:?}", every.difference(&showcase.libraries()));
        let web = linked(&root, None, "showcase", WEB_TARGET).unwrap();
        let modules: BTreeSet<&str> =
            web.crates.iter().filter(|c| c.web_module.is_some()).map(|c| c.name.as_str()).collect();
        let declared: BTreeSet<String> = crate_dirs(&root)
            .into_iter()
            .filter(|d| {
                std::fs::read_to_string(d.join("Cargo.toml")).is_ok_and(|m| m.contains("[package.metadata.kompoz.web]"))
            })
            .map(|d| d.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(modules, declared.iter().map(String::as_str).collect());
    }
}
