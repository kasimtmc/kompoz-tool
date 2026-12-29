//! The app crate a command works on: a package of the workspace the command runs in (`-p <package>`), or any crate
//! by its manifest (`--manifest-path <Cargo.toml>`). Without either, the current folder's own Cargo.toml is the
//! app's (a workspace's manifest of no package asks for `-p`).
//!
//! What a task needs of it is `cargo metadata`'s: the package's name and folder, its workspace (where cargo runs and
//! what `dev` watches), its target directory (where `dev` keeps a session's files), its `[package.metadata.kompoz]`
//! id (an app's own Android project's application id).

use kompoz_api_index::json::{self, Json};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Debug, PartialEq)]
pub struct AppCrate {
    pub package: String,
    /// Its manifest where it was named by one (or found in the current folder): cargo is given it
    /// (`--manifest-path`); `None` for `-p` of the current folder's workspace.
    pub manifest: Option<PathBuf>,
    /// The crate's folder.
    pub dir: PathBuf,
    /// Its workspace's root: where cargo runs, whose packages `dev` watches.
    pub workspace: PathBuf,
    /// Cargo's target directory for it.
    pub target_dir: PathBuf,
    /// Its `[package.metadata.kompoz]` id.
    pub id: Option<String>,
    /// Its `[package.metadata.kompoz]` name (the one people see).
    pub name: Option<String>,
    /// Its version.
    pub version: String,
    /// (stage 20) The app's own part of its Android manifest that its table says (`android.queries.packages`:
    /// `<queries>`), KompozR's manifest standard's (`App::android_manifest`); none where it says nothing.
    pub android_manifest: Option<String>,
}

impl AppCrate {
    /// The app crate `package` (of the workspace `cwd` is in) or `manifest` (relative to `cwd`) names; `cwd`'s own
    /// Cargo.toml where neither does.
    pub fn find(package: Option<&str>, manifest: Option<&Path>, cwd: &Path) -> Result<AppCrate, String> {
        let (metadata, manifest) = metadata(package, manifest, cwd)?;
        of_metadata(&metadata, package, manifest)
    }

    /// [`AppCrate::find`], with its `[package.metadata.kompoz]` read by the manifest standard: a value it refuses
    /// is an error here (the commands that trust what it says: `kompoz release`'s signing key).
    pub fn find_with_table(
        package: Option<&str>,
        manifest: Option<&Path>,
        cwd: &Path,
    ) -> Result<(AppCrate, kompoz_api_index::manifest::App), String> {
        let (metadata, manifest) = metadata(package, manifest, cwd)?;
        let p = package_of(&metadata, package, &manifest)?;
        let table = kompoz_api_index::manifest::App::read(
            p.get("name").as_str().unwrap_or_default(),
            p.get("metadata").get("kompoz"),
        )?;
        Ok((of_metadata(&metadata, package, manifest)?, table))
    }

    /// `cargo <subcommand> -p <package>`, run in its workspace (`--manifest-path` its manifest where it has one).
    pub fn cargo(&self, subcommand: &str) -> Command {
        let mut command = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
        command.current_dir(&self.workspace).arg(subcommand).args(["-p", &self.package]);
        if let Some(manifest) = &self.manifest {
            command.arg("--manifest-path").arg(manifest);
        }
        command
    }

    /// Its own Android Gradle project, `android/` beside its manifest (what `kompoz new --android` writes).
    pub fn own_android_project(&self) -> Option<PathBuf> {
        let own = self.dir.join("android");
        own.join("settings.gradle.kts").is_file().then_some(own)
    }
}

/// `path` absolute, its links resolved; on Windows without the verbatim prefix `canonicalize` gives it (`\\?\D:\…`:
/// cargo given such a manifest can't make its relative dependencies' paths into URLs).
pub(crate) fn canonical(path: &Path) -> Result<PathBuf, String> {
    let real = std::fs::canonicalize(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(plain(real))
}

fn plain(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy();
    match text.strip_prefix(r"\\?\") {
        // (a drive's path; a UNC one, `\\?\UNC\…`, is kept as it is)
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => PathBuf::from(rest),
        _ => path,
    }
}

/// `cargo metadata` (`--no-deps`) of the workspace `package` is in, or of `manifest`'s (relative to `cwd`; else
/// `cwd`'s own Cargo.toml), and the manifest it was given (canonical).
fn metadata(package: Option<&str>, manifest: Option<&Path>, cwd: &Path) -> Result<(Json, Option<PathBuf>), String> {
    let manifest = match (package, manifest) {
        (_, Some(m)) => Some(cwd.join(m)),
        (Some(_), None) => None,
        // (the folder's own, a package's manifest: an app's; a workspace's of no package asks for `-p`)
        (None, None) if cwd.join("Cargo.toml").is_file() => Some(cwd.join("Cargo.toml")),
        (None, None) => {
            return Err(format!(
                "{}: no Cargo.toml here: which app (-p <package> or --manifest-path <Cargo.toml>)?",
                cwd.display()
            ));
        }
    };
    let manifest = match manifest {
        Some(m) => {
            let m = if m.is_dir() { m.join("Cargo.toml") } else { m };
            Some(canonical(&m)?)
        }
        None => None,
    };
    let mut command = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    command.current_dir(manifest.as_deref().and_then(Path::parent).unwrap_or(cwd));
    command.args(["metadata", "--format-version", "1", "--no-deps", "--offline"]);
    if let Some(m) = &manifest {
        command.arg("--manifest-path").arg(m);
    }
    let output = command.output().map_err(|e| format!("cargo metadata: {e}"))?;
    if !output.status.success() {
        return Err(format!("cargo metadata: {}", String::from_utf8_lossy(&output.stderr).trim()));
    }
    let metadata = json::parse(&String::from_utf8_lossy(&output.stdout))?;
    Ok((metadata, manifest))
}

/// The package of `cargo metadata`'s JSON: `package` by name, else the package of `manifest`.
fn package_of<'a>(metadata: &'a Json, package: Option<&str>, manifest: &Option<PathBuf>) -> Result<&'a Json, String> {
    let same = |p: &Json, m: &Path| {
        p.get("manifest_path")
            .as_str()
            .map(Path::new)
            .is_some_and(|pm| pm == m || canonical(pm).ok().as_deref() == Some(m))
    };
    let found = metadata.get("packages").as_array().iter().find(|p| match (package, manifest) {
        (Some(name), _) => p.get("name").as_str() == Some(name),
        (None, Some(m)) => same(p, m),
        (None, None) => false,
    });
    found.ok_or_else(|| match (package, manifest) {
        (Some(name), None) => format!("{name}: no such package in this workspace (--manifest-path for another)"),
        (Some(name), Some(m)) => format!("{name}: no such package in {}'s workspace", m.display()),
        (None, Some(m)) => format!("{}: no package there (a workspace's manifest: say which with -p)", m.display()),
        (None, None) => "which package?".to_string(),
    })
}

/// The app crate of `cargo metadata`'s JSON: `package` by name, else the package of `manifest`.
fn of_metadata(metadata: &Json, package: Option<&str>, manifest: Option<PathBuf>) -> Result<AppCrate, String> {
    let p = package_of(metadata, package, &manifest)?;
    let text = |j: &Json, key: &str| j.get(key).as_str().map(PathBuf::from).ok_or(format!("cargo metadata: no {key}"));
    let package_manifest = text(p, "manifest_path")?;
    // (the app's table by the manifest standard's keys; a value it refuses is the packaging's error to say, not here)
    let app = kompoz_api_index::manifest::App::read("", p.get("metadata").get("kompoz")).unwrap_or_default();
    Ok(AppCrate {
        package: p.get("name").as_str().unwrap_or_default().to_string(),
        manifest,
        dir: package_manifest.parent().map(Path::to_path_buf).unwrap_or_default(),
        workspace: text(metadata, "workspace_root")?,
        target_dir: text(metadata, "target_directory")?,
        android_manifest: app.android_manifest(),
        id: app.id,
        name: app.name,
        version: p.get("version").as_str().unwrap_or_default().to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const METADATA: &str = r#"{"packages":[
        {"name":"lib-part","manifest_path":"/a/app/crates/part/Cargo.toml","metadata":null},
        {"name":"my-app","manifest_path":"/a/app/Cargo.toml","metadata":{"kompoz":{"id":"com.example.my_app"}}}],
        "workspace_root":"/a/app","target_directory":"/a/app/target"}"#;

    #[test]
    fn a_windows_verbatim_path_is_made_plain() {
        assert_eq!(plain(PathBuf::from(r"\\?\D:\a\my-app\Cargo.toml")), PathBuf::from(r"D:\a\my-app\Cargo.toml"));
        assert_eq!(plain(PathBuf::from(r"\\?\UNC\server\share")), PathBuf::from(r"\\?\UNC\server\share"));
        assert_eq!(plain(PathBuf::from("/a/my-app")), PathBuf::from("/a/my-app"));
    }

    #[test]
    fn the_app_of_cargo_metadata() {
        let metadata = json::parse(METADATA).unwrap();
        let by_manifest = of_metadata(&metadata, None, Some(PathBuf::from("/a/app/Cargo.toml"))).unwrap();
        assert_eq!(by_manifest.package, "my-app");
        assert_eq!(by_manifest.dir, PathBuf::from("/a/app"));
        assert_eq!(by_manifest.workspace, PathBuf::from("/a/app"));
        assert_eq!(by_manifest.target_dir, PathBuf::from("/a/app/target"));
        assert_eq!(by_manifest.id.as_deref(), Some("com.example.my_app"));
        let by_name = of_metadata(&metadata, Some("lib-part"), None).unwrap();
        assert_eq!((by_name.dir, by_name.id), (PathBuf::from("/a/app/crates/part"), None));
        assert!(of_metadata(&metadata, Some("nope"), None).is_err());
        assert!(of_metadata(&metadata, None, Some(PathBuf::from("/a/other/Cargo.toml"))).is_err());
    }

    /// An app made by `kompoz new` (with its Android project, KompozR from the checkout beside): found by its
    /// manifest, by its folder, and from its folder with neither (as `kompoz …` runs there), with its own Android
    /// project; nothing is found in a folder without a crate.
    #[test]
    fn an_app_made_elsewhere_is_found() {
        let Some(checkout) = crate::framework::checkout_for_tests() else {
            eprintln!("no KompozR checkout (KOMPOZR_SOURCE): skipped");
            return;
        };
        let place = std::env::temp_dir().join(format!("kompoz-app-crate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&place);
        std::fs::create_dir_all(&place).unwrap();
        let mut o = crate::new::Options::new("my-app");
        o.path = Some(place.clone());
        o.android = true;
        o.framework = Some(crate::framework::Source::Path(checkout));
        crate::new::create(&o).unwrap();
        let dir = canonical(&place.join("my-app")).unwrap();
        let by_manifest = AppCrate::find(None, Some(Path::new("my-app/Cargo.toml")), &place).unwrap();
        assert_eq!(by_manifest.package, "my-app");
        assert_eq!(by_manifest.manifest, Some(dir.join("Cargo.toml")));
        assert_eq!(canonical(&by_manifest.workspace).unwrap(), dir);
        assert_eq!(by_manifest.id.as_deref(), Some("com.example.my_app"));
        assert_eq!(by_manifest.own_android_project(), Some(dir.join("android")));
        assert_eq!(AppCrate::find(None, Some(&dir.join("Cargo.toml")), &place).unwrap(), by_manifest);
        let here = AppCrate::find(None, None, &dir).unwrap();
        assert_eq!((here.package.as_str(), canonical(&here.dir).unwrap()), ("my-app", dir.clone()));
        let command = by_manifest.cargo("build");
        let args: Vec<_> = command.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(args[..3], ["build", "-p", "my-app"]);
        assert!(AppCrate::find(None, None, &place).is_err());
        std::fs::remove_dir_all(&place).unwrap();
    }
}
