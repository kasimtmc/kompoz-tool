//! The app a package is made of: its crate (`cargo metadata`: name, version, description, license, repository, its
//! programs, its target directory) and what the desktops want to know of it, from its manifest's
//! `[package.metadata.kompoz]` table:
//!
//! ```toml
//! [package.metadata.kompoz]
//! name = "KompozR Showcase"          # the name people see (default: the package's, capitalized)
//! id = "dev.kompozr.showcase"        # reverse DNS: the .desktop file's, AppStream's, Flatpak's, the bundle's
//! summary = "Every KompozR component" # one line (default: the description's first sentence)
//! developer = "KompozR"              # (default: the id's domain)
//! icons = ["windows/icon-16.png", "windows/icon-256.png"]  # square PNGs, any sizes (default: icons/*.png)
//! categories = ["Development"]       # freedesktop's main categories (default: Utility)
//! include = ["data"]                 # files and folders read beside the program
//! authentication = "Show your notes" # what Linux's authentication prompt says (LocalAuthenticator: polkit's action,
//!                                    # installed with the app; none: no prompt there)
//! licenses = ["fonts/OFL.txt"]       # the app's own license files shipped with it (besides its crates')
//! mime_types = ["image/png", "x-scheme-handler/myapp"]  # what it opens: the desktop entry's MimeType ("Open with")
//! opens = "files"                    # how it is given them: "files" (%F, paths) or "uris" (%U, links too); default:
//!                                    # "uris" when a scheme is among the types, "files" otherwise, none without types
//! mpv = true                         # libmpv shipped with it (AppImage, Flatpak, Windows' zip: --mpv) and needed
//!                                    # by its packages (deb, rpm, AUR); default: whether its program loads libmpv
//!                                    # (kompoz-mpv's player)
//! # mpv = { codecs_left_out = ["hevc", "vvc"] }  # or: shipped, FFmpeg in it without those codecs (their
//!                                    # decoders and encoders, patent licensing): the prebuilt libmpv-no-hevc-vvc in the AppImage and the
//!                                    # Flatpak (Linux only; prebuilt.rs: the sets offered); the deb, rpm and AUR
//!                                    # package still depend on the system's libmpv
//! maintainer = "Name <mail@example.com>"  # the deb's and rpm's packager (default: the crate's first author with
//!                                    # an address, else the developer: Debian's tools want an address)
//!
//! [package.metadata.kompoz.linux]
//! # the AppImage's update information (the AppImage specification's: gh-releases-zsync, zsync, pling-v1-zsync):
//! # embedded in it, its .zsync written beside it, so AppImageUpdate updates it from the release (linux.rs);
//! # default: derived from updates.github (below), else none
//! appimage_update = "gh-releases-zsync|someone|my-app|latest|my-app-*-linux-x86_64.AppImage.zsync"
//! # (stage 21) the D-Bus names the session bus starts it for: a service file each in its packages (linux.rs)
//! dbus_services = ["org.freedesktop.FileManager1"]
//!
//! # (stage 21) a program of its own run as root through pkexec: installed in libexec/<id>/ with a polkit action
//! # (linux.rs; none in the Flatpak and the AppImage)
//! [[package.metadata.kompoz.linux.privileged_helpers]]
//! name = "chown-helper"                # its package's program of that name, else a file beside the manifest
//! message = "Authentication is required to change a file's owner"
//! allow = "auth_admin_keep"
//!
//! [package.metadata.kompoz.updates]
//! github = "someone/my-app"          # the releases the app updates itself from (the updater library); the
//!                                    # AppImage's update information derived from it: that repository's releases'
//!                                    # .zsync of the same arch (`latest-all` with prereleases = true)
//! public_key = "RWQ…"                # signify's public key: SHA256SUMS signed by its secret half (release.rs:
//!                                    # KOMPOZ_SIGNING_KEY), which the app's updater requires
//! ```
//!
//! The same table is what `kompoz new` writes, so a new app packages as KompozR's showcase does. The running app
//! takes the same id with `App::new(title).id(kompoz::app_id!())` (the showcase's and `kompoz new`'s apps do): its
//! windows are then known by it (Wayland's app_id, X11's WM_CLASS, Windows' AppUserModelID), which the desktop
//! entry's name and `StartupWMClass` are; in a Flatpak the sandbox's id is the app's whatever it says.

use kompoz_api_index::json::{self, Json};
use kompoz_api_index::manifest;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Which app: the current folder's, a package of the workspace here by name, or any crate by its manifest.
#[derive(Debug, Clone, PartialEq)]
pub enum Which {
    Here,
    Package(String),
    Manifest(PathBuf),
}

/// One of the app's icons: its size (square) and file.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Icon {
    pub size: u32,
    pub path: PathBuf,
}

#[derive(Debug, Clone)]
pub(crate) struct App {
    pub package: String,
    pub version: String,
    pub description: String,
    pub license: String,
    pub repository: String,
    pub homepage: String,
    pub manifest: PathBuf,
    /// The crate's folder.
    pub dir: PathBuf,
    /// Cargo's target directory for it (its workspace's).
    pub target_dir: PathBuf,
    /// Its workspace's root.
    pub workspace: PathBuf,
    /// The program shipped.
    pub bin: String,
    /// (stage 21) Every program of its package (a privileged helper may be one: linux.rs).
    pub bins: Vec<String>,
    pub name: String,
    pub id: String,
    pub summary: String,
    pub developer: String,
    pub icons: Vec<Icon>,
    pub categories: Vec<String>,
    pub includes: Vec<String>,
    pub licenses: Vec<String>,
    /// What the polkit prompt says (none: the app has none).
    pub authentication: Option<String>,
    /// The MIME types it opens (the desktop entry's MimeType).
    pub mime_types: Vec<String>,
    /// How its desktop entry gives it what it opens.
    pub opens: Opens,
    /// Whether it ships and needs libmpv (none: as its program says).
    pub mpv: Option<bool>,
    /// The codecs the libmpv it ships has no FFmpeg decoder or encoder of (`mpv.codecs_left_out`; none: every codec).
    pub mpv_codecs_left_out: Vec<String>,
    /// The packager of its deb and rpm (none: the developer).
    pub maintainer: Option<String>,
    /// (stage 20) Its own part of its Android manifest that its table says (`<queries>`; none: nothing).
    pub android_manifest: Option<String>,
    /// (stage 20) Its table as KompozR's manifest standard reads it: what the packages are made of besides the
    /// fields above — the AppImage's update information ([`App::appimage_update`]), the releases it updates itself
    /// from and their signing key (`updates`: SHA256SUMS and its signature, release.rs).
    pub kompoz: manifest::App,
}

/// What the desktop gives the program as it opens files with it: the desktop entry's Exec field code (nothing, the
/// files' paths `%F`, their URIs `%U`) — the manifest standard's `opens`.
pub(crate) use kompoz_api_index::manifest::Opens;

/// The Exec field code of what the program is given.
pub(crate) fn field_code(opens: Opens) -> &'static str {
    match opens {
        Opens::Nothing => "",
        Opens::Files => " %F",
        Opens::Uris => " %U",
    }
}

impl App {
    /// Its crate as the other commands find it.
    pub fn crate_(&self) -> crate::project::AppCrate {
        crate::project::AppCrate {
            package: self.package.clone(),
            manifest: Some(self.manifest.clone()),
            dir: self.dir.clone(),
            workspace: self.workspace.clone(),
            target_dir: self.target_dir.clone(),
            id: Some(self.id.clone()),
            name: Some(self.name.clone()),
            version: self.version.clone(),
            android_manifest: self.android_manifest.clone(),
        }
    }

    /// (stage 20) The AppImage's update information for `arch` (`x86_64`, `aarch64`): `linux.appimage_update`
    /// where given, else derived from `updates.github` (`gh-releases-zsync|<owner>|<repo>|latest|<package>-*-linux-
    /// <arch>.AppImage.zsync`, `latest-all` where it takes pre-releases); none where the table has neither.
    pub fn appimage_update(&self, arch: &str) -> Option<String> {
        self.kompoz.appimage_update(&self.package, arch)
    }

    /// (stage 20) The signify public key a release's SHA256SUMS must be signed by (`updates.public_key`).
    pub fn public_key(&self) -> Option<&str> {
        self.kompoz.updates.as_ref()?.public_key.as_deref()
    }

    /// The largest icon (the one a single icon is made of).
    pub fn largest_icon(&self) -> Option<&Icon> {
        self.icons.iter().max_by_key(|i| i.size)
    }

    /// `cargo` run for this app: from its folder, `--manifest-path` its manifest (so an app outside KompozR's
    /// workspace builds in its own).
    pub fn cargo(&self, subcommand: &str) -> Command {
        let mut command = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
        command.current_dir(&self.dir).arg(subcommand).arg("--manifest-path").arg(&self.manifest);
        command.args(["-p", &self.package]);
        command
    }
}

/// The app `which` is (relative to `cwd`), with `bin` (else its program of its own name, else its only one).
pub(crate) fn load(cwd: &Path, which: &Which, bin: Option<&str>) -> Result<App, String> {
    let found = match which {
        Which::Here => crate::project::AppCrate::find(None, None, cwd)?,
        Which::Package(name) => crate::project::AppCrate::find(Some(name), None, cwd)?,
        Which::Manifest(path) => crate::project::AppCrate::find(None, Some(path), cwd)?,
    };
    let manifest = crate::project::canonical(&found.dir.join("Cargo.toml"))?;
    let output = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .current_dir(&found.dir)
        .args(["metadata", "--format-version", "1", "--no-deps", "--manifest-path"])
        .arg(&manifest)
        .output()
        .map_err(|e| format!("cargo metadata: {e}"))?;
    if !output.status.success() {
        return Err(format!("cargo metadata: {}", String::from_utf8_lossy(&output.stderr)));
    }
    let metadata = json::parse(&String::from_utf8_lossy(&output.stdout))?;
    let workspace = PathBuf::from(metadata.get("workspace_root").as_str().ok_or("cargo metadata: no workspace_root")?);
    let in_kompozr = crate::framework::is_checkout(&workspace);
    let package = metadata
        .get("packages")
        .as_array()
        .iter()
        .find(|p| p.get("name").as_str() == Some(found.package.as_str()))
        .ok_or_else(|| format!("{}: no package {}", manifest.display(), found.package))?;
    let target_dir =
        PathBuf::from(metadata.get("target_directory").as_str().ok_or("cargo metadata: no target_directory")?);
    let mut app = from_metadata(package, target_dir, in_kompozr, bin)?;
    app.manifest = manifest;
    app.workspace = workspace;
    Ok(app)
}

/// The app of a package of `cargo metadata`.
fn from_metadata(p: &Json, target_dir: PathBuf, in_kompozr: bool, bin: Option<&str>) -> Result<App, String> {
    let text = |key: &str| p.get(key).as_str().unwrap_or_default().to_string();
    let package = text("name");
    let manifest = PathBuf::from(text("manifest_path"));
    let dir = manifest.parent().map(Path::to_path_buf).unwrap_or_default();
    let bins: Vec<String> = p
        .get("targets")
        .as_array()
        .iter()
        .filter(|t| t.get("kind").strings().iter().any(|k| k == "bin"))
        .filter_map(|t| t.get("name").as_str().map(String::from))
        .collect();
    let bin = match bin {
        Some(b) if bins.iter().any(|n| n == b) => b.to_string(),
        Some(b) => return Err(format!("{package} has no program {b} (its programs: {bins:?})")),
        None => bins
            .iter()
            .find(|n| **n == package)
            .or_else(|| bins.first())
            .cloned()
            .ok_or_else(|| format!("{package} has no program to ship"))?,
    };
    // (the table read by KompozR's manifest standard: its keys, and the values they take)
    let kompoz = manifest::App::read(&package, p.get("metadata").get("kompoz"))?;
    let description = text("description");
    // (KompozR's own apps are KompozR's; any other app names itself: an id is its publisher's)
    let id = match kompoz.id.clone() {
        Some(id) => id,
        None if in_kompozr => format!("dev.kompozr.{}", package.replace('-', "_")),
        None => {
            return Err(format!(
                "{package}: no app id: set [package.metadata.kompoz] id = \"<reverse DNS: com.example.{}>\" in {}",
                package.replace('-', "_"),
                manifest.display()
            ));
        }
    };
    validate_id(&id)?;
    let name = kompoz.name.clone().unwrap_or_else(|| capitalized(&package));
    let summary = kompoz.summary.clone().unwrap_or_else(|| first_sentence(&description, &name));
    let developer = kompoz.developer.clone().unwrap_or_else(|| developer_of(&id));
    let icon_paths: Vec<String> = kompoz.icons.clone().unwrap_or_else(|| default_icons(&dir));
    let mut icons = Vec::new();
    for path in icon_paths {
        let full = dir.join(&path);
        let bytes = std::fs::read(&full).map_err(|e| format!("{}: {e} (an icon)", full.display()))?;
        let (width, height) = png_size(&bytes).ok_or_else(|| format!("{}: not a PNG", full.display()))?;
        if width != height {
            return Err(format!("{}: an icon must be square ({width}×{height})", full.display()));
        }
        icons.push(Icon { size: width, path: full });
    }
    icons.sort_by_key(|i| i.size);
    icons.dedup_by_key(|i| i.size);
    let mut categories = kompoz.categories.clone();
    if categories.is_empty() {
        categories.push("Utility".into());
    }
    let mime_types = kompoz.mime_types.clone();
    let opens = match kompoz.opens {
        Some(opens) => opens,
        None if mime_types.iter().any(|m| m.starts_with("x-scheme-handler/")) => Opens::Uris,
        None if !mime_types.is_empty() => Opens::Files,
        None => Opens::Nothing,
    };
    let mpv = kompoz.mpv;
    // (only a build the repository offers: refused here, before anything is built)
    crate::prebuilt::libmpv_package(&kompoz.mpv_codecs_left_out).map_err(|e| format!("{package}: {e}"))?;
    Ok(App {
        version: text("version"),
        license: text("license"),
        repository: text("repository"),
        homepage: p.get("homepage").as_str().map(String::from).unwrap_or_else(|| text("repository")),
        description,
        manifest,
        dir,
        target_dir: target_dir.clone(),
        workspace: target_dir.parent().map(Path::to_path_buf).unwrap_or_default(),
        bin,
        bins,
        name,
        id,
        summary,
        developer,
        icons,
        categories,
        includes: kompoz.include.clone(),
        licenses: kompoz.licenses.clone(),
        authentication: kompoz.authentication.clone(),
        mime_types,
        opens,
        mpv,
        mpv_codecs_left_out: kompoz.mpv_codecs_left_out.clone(),
        android_manifest: kompoz.android_manifest(),
        maintainer: kompoz
            .maintainer
            .clone()
            .or_else(|| p.get("authors").strings().into_iter().find(|a| a.contains('<') && a.ends_with('>'))),
        package,
        kompoz,
    })
}

/// A reverse-DNS id as AppStream and Flatpak take it (the manifest standard's: at least three parts of letters,
/// digits and `_`, `-` only outside the last, none starting with a digit).
pub(crate) fn validate_id(id: &str) -> Result<(), String> {
    manifest::app_id(id)
}

pub(crate) fn capitalized(package: &str) -> String {
    package
        .split(['-', '_'])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut chars = w.chars();
            chars.next().map(|c| c.to_uppercase().chain(chars).collect::<String>()).unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// A summary from a description: its first sentence (to a `.`, `:` or `;`), else the name.
fn first_sentence(description: &str, name: &str) -> String {
    let first = description.split(['.', ':', ';', '(']).next().unwrap_or("").trim();
    if first.is_empty() { name.to_string() } else { first.to_string() }
}

/// A developer's name from an id: its domain's name (`dev.kompozr.showcase` → `kompozr`).
fn developer_of(id: &str) -> String {
    id.split('.').nth(1).unwrap_or(id).to_string()
}

/// The icons by convention where none are named: `icons/*.png`, else `windows/icon-*.png`.
fn default_icons(dir: &Path) -> Vec<String> {
    for (folder, prefix) in [("icons", ""), ("windows", "icon-")] {
        let Ok(entries) = std::fs::read_dir(dir.join(folder)) else { continue };
        let mut found: Vec<String> = entries
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| n.starts_with(prefix) && n.ends_with(".png"))
            .map(|n| format!("{folder}/{n}"))
            .collect();
        if !found.is_empty() {
            found.sort();
            return found;
        }
    }
    Vec::new()
}

/// A PNG's width and height (its IHDR).
pub(crate) fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.get(..8)? != b"\x89PNG\r\n\x1a\n" || bytes.get(12..16)? != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes(bytes.get(16..20)?.try_into().ok()?);
    let height = u32::from_be_bytes(bytes.get(20..24)?.try_into().ok()?);
    Some((width, height))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_checked() {
        assert!(validate_id("dev.kompozr.showcase").is_ok());
        assert!(validate_id("io.github.some-one.my_app").is_ok());
        assert!(validate_id("showcase").is_err());
        assert!(validate_id("dev.kompozr.my-app").is_err());
        assert!(validate_id("dev.1kompozr.app").is_err());
    }

    #[test]
    fn defaults_come_from_the_package() {
        assert_eq!(capitalized("my-new_app"), "My New App");
        assert_eq!(first_sentence("KompozR's showcase: every component", "x"), "KompozR's showcase");
        assert_eq!(first_sentence("", "Name"), "Name");
        assert_eq!(developer_of("dev.kompozr.showcase"), "kompozr");
    }

    #[test]
    fn metadata_gives_the_app() {
        let dir = std::env::temp_dir().join(format!("kompoz-app-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("icons")).unwrap();
        let picture = kompoz_api_index::png::Picture { width: 32, height: 32, rgba: vec![0; 32 * 32 * 4] };
        std::fs::write(dir.join("icons/icon-32.png"), kompoz_api_index::png::encode(&picture)).unwrap();
        let manifest = dir.join("Cargo.toml").to_string_lossy().replace('\\', "\\\\");
        let text = format!(
            r#"{{"name": "my-app", "version": "1.2.3", "description": "Mine. Really.", "license": "MIT",
               "repository": null, "manifest_path": "{manifest}",
               "targets": [{{"kind": ["lib"], "name": "my_app"}}, {{"kind": ["bin"], "name": "my-app"}}],
               "metadata": {{"kompoz": {{"id": "org.example.my_app", "categories": ["Game"],
                   "mime_types": ["text/plain", "x-scheme-handler/myapp"], "mpv": false}}}}}}"#
        );
        let app = from_metadata(&json::parse(&text).unwrap(), dir.join("target"), false, None).unwrap();
        assert_eq!((app.bin.as_str(), app.name.as_str(), app.summary.as_str()), ("my-app", "My App", "Mine"));
        assert_eq!(app.id, "org.example.my_app");
        assert_eq!(app.icons, vec![Icon { size: 32, path: dir.join("icons/icon-32.png") }]);
        assert_eq!(app.categories, vec!["Game".to_string()]);
        assert_eq!(app.mime_types, ["text/plain", "x-scheme-handler/myapp"]);
        assert_eq!((app.opens, app.mpv), (Opens::Uris, Some(false)), "a scheme among them: URIs");
        let files = text.replace(", \"x-scheme-handler/myapp\"", "");
        let app = from_metadata(&json::parse(&files).unwrap(), dir.join("target"), false, None).unwrap();
        assert_eq!(app.opens, Opens::Files);
        let wrong = text.replace("\"text/plain\"", "\"plain\"");
        assert!(from_metadata(&json::parse(&wrong).unwrap(), dir.join("target"), false, None).is_err());
        assert!(from_metadata(&json::parse(&text).unwrap(), dir.join("target"), false, Some("other")).is_err());
        // libmpv without codecs: shipped, an offered set only, FFmpeg's codec names only.
        let without = text.replace("\"mpv\": false", "\"mpv\": {\"codecs_left_out\": [\"vvc\", \"hevc\"]}");
        let app = from_metadata(&json::parse(&without).unwrap(), dir.join("target"), false, None).unwrap();
        assert_eq!((app.mpv, app.mpv_codecs_left_out.clone()), (Some(true), vec!["vvc".to_string(), "hevc".into()]));
        let not_offered = without.replace("[\"vvc\", \"hevc\"]", "[\"hevc\"]");
        let e = from_metadata(&json::parse(&not_offered).unwrap(), dir.join("target"), false, None).unwrap_err();
        assert!(e.starts_with("my-app: ") && e.contains("no libmpv package is built without exactly"), "{e}");
        let unknown = without.replace("\"vvc\", ", "\"h265\", ");
        let e = from_metadata(&json::parse(&unknown).unwrap(), dir.join("target"), false, None).unwrap_err();
        assert!(e.contains("\"h265\" isn't a codec a libmpv package is built without"), "{e}");
        let bad = without.replace("\"vvc\", ", "\"H.265\", ");
        let e = from_metadata(&json::parse(&bad).unwrap(), dir.join("target"), false, None).unwrap_err();
        assert!(e.contains("isn't a codec's name"), "{e}");
        // The AppImage's update information: the manifest standard's forms only.
        assert_eq!(app.appimage_update("x86_64"), None);
        let info = "gh-releases-zsync|someone|my-app|latest|my-app-*-linux-x86_64.AppImage.zsync";
        let updated = text.replace("\"mpv\": false", &format!("\"linux\": {{\"appimage_update\": \"{info}\"}}"));
        let app = from_metadata(&json::parse(&updated).unwrap(), dir.join("target"), false, None).unwrap();
        assert_eq!(app.appimage_update("x86_64").as_deref(), Some(info));
        // (derived from `updates.github` where the table doesn't give it: the arch's, pre-releases' too where taken)
        let seed = kompoz_crypto::ed25519::SigningKey::from_seed(&[7; 32]);
        let key = kompoz_crypto::signify::SecretKey::from_signing_key([1; 8], seed).public_key().to_base64();
        let key = key.as_str();
        let releases = text.replace(
            "\"mpv\": false",
            &format!("\"updates\": {{\"github\": \"someone/my-app\", \"public_key\": \"{key}\"}}"),
        );
        let app = from_metadata(&json::parse(&releases).unwrap(), dir.join("target"), false, None).unwrap();
        assert_eq!(
            app.appimage_update("aarch64").as_deref(),
            Some("gh-releases-zsync|someone|my-app|latest|my-app-*-linux-aarch64.AppImage.zsync")
        );
        assert_eq!(app.public_key(), Some(key));
        let pre = releases.replace("\"github\"", "\"prereleases\": true, \"github\"");
        let app = from_metadata(&json::parse(&pre).unwrap(), dir.join("target"), false, None).unwrap();
        assert_eq!(
            app.appimage_update("x86_64").as_deref(),
            Some("gh-releases-zsync|someone|my-app|latest-all|my-app-*-linux-x86_64.AppImage.zsync")
        );
        let bad_key = releases.replace(key, "RWQ");
        assert!(from_metadata(&json::parse(&bad_key).unwrap(), dir.join("target"), false, None).is_err());
        let bad = updated.replace("|latest|", "|");
        let e = from_metadata(&json::parse(&bad).unwrap(), dir.join("target"), false, None).unwrap_err();
        assert!(e.starts_with("my-app: `linux.appimage_update` = ") && e.contains("five fields"), "{e}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
