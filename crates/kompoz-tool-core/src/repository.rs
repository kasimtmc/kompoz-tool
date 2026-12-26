//! The prebuilt package repository: the non-Rust parts KompozR's libraries need on a platform that doesn't give them
//! — GStreamer piece by piece (the media library on Linux), WPE WebKit for three architectures (the WebView on
//! Linux), libmpv (the mpv library), Mesa's lavapipe and Khronos' Vulkan loader (Windows' software Vulkan) — built
//! once, published as files of the tool's GitHub releases, and installed by the tool (`kompoz add`, `kompoz packages
//! install`, `kompoz doctor --install`) into the user's package store, where `kompoz package` and `kompoz dev` find
//! them.
//!
//! ## The repository
//!
//! A folder of files, on a web server (a release's assets: `<base>/index.json`, `<base>/<archive>`) or on disk
//! (`--repository <dir>`: the same files; how the packages are tested, and how a machine without the network is
//! given them). `index.json`, format 1:
//!
//! ```json
//! {"format": 1,
//!  "packages": [
//!   {"name": "gstreamer-core", "version": "1.26.2", "revision": 1,
//!    "summary": "GStreamer's core library and its core elements",
//!    "license": "LGPL-2.1-or-later",
//!    "libraries": ["media"],                     the KompozR libraries it is for
//!    "depends": ["glib"],                        installed first
//!    "archives": [
//!     {"target": "x86_64-unknown-linux-gnu",     one archive a target (Rust's triple)
//!      "file": "gstreamer-core-1.26.2-1-x86_64-unknown-linux-gnu.tar.gz",
//!      "size": 1234567, "sha256": "<64 hex digits>"}]}]}
//! ```
//!
//! An archive is a gzipped tar (ustar, GNU's long names, symbolic links kept: a library's sonames), its files under
//! its top folder as they are installed (`lib/`, `bin/`, `share/licenses/<name>/`, …), with `kompoz-package.json` at
//! the top saying what it is (`name`, `version`, `revision`, `target`, `license`, `license_files`). Its SHA-256 is the
//! index's: checked before anything of it is unpacked (a download that doesn't match is removed and is an error).
//!
//! ## The store
//!
//! `$KOMPOZ_PACKAGES_HOME`, else the user's data folder's `kompoz/packages` (`$XDG_DATA_HOME`, `~/.local/share`;
//! `%LOCALAPPDATA%` on Windows; `~/Library/Application Support` on macOS): `<target>/<name>/` the package unpacked,
//! with `kompoz-installed.json` (its version, revision, archive's SHA-256, where it came from). One version of a
//! package a target; installing another replaces it whole (unpacked beside it first, then swapped).
//!
//! The downloads (curl, as the packaging's pinned tools are) are cached in the tool's cache folder by their SHA-256.
//! Nothing is downloaded without the user asking for it: `add` says what it fetches (and `--no-fetch` doesn't), the
//! commands that install ask first unless `--yes`.

use kompoz_api_index::json;
use std::collections::BTreeSet;
use std::io::Read;
use std::path::{Path, PathBuf};

/// The index's format this reads.
pub const FORMAT: u32 = 1;

/// The repository's default place: the tool's GitHub release of the packages of this format (until it is
/// published, nothing is there: `--repository <dir>` or `KOMPOZ_PACKAGES` names another).
pub const DEFAULT_REPOSITORY: &str = "https://github.com/kasimtmc/kompoz-tool/releases/download/packages-1";

/// The file at an archive's top saying what it is.
pub const PACKAGE_FILE: &str = "kompoz-package.json";
/// The file the store keeps beside an installed package.
pub const INSTALLED_FILE: &str = "kompoz-installed.json";

/// A repository: a base URL or a folder.
#[derive(Clone, Debug, PartialEq)]
pub enum Repository {
    Url(String),
    Folder(PathBuf),
}

impl Repository {
    /// `--repository`'s value, else `KOMPOZ_PACKAGES`, else [`DEFAULT_REPOSITORY`].
    pub fn chosen(named: Option<&str>) -> Repository {
        let text = named
            .map(String::from)
            .or_else(|| std::env::var("KOMPOZ_PACKAGES").ok().filter(|v| !v.is_empty()))
            .unwrap_or_else(|| DEFAULT_REPOSITORY.to_string());
        Repository::parse(&text)
    }

    pub fn parse(text: &str) -> Repository {
        if text.starts_with("https://") || text.starts_with("http://") {
            Repository::Url(text.trim_end_matches('/').to_string())
        } else {
            Repository::Folder(PathBuf::from(text.strip_prefix("file://").unwrap_or(text)))
        }
    }

    pub fn describe(&self) -> String {
        match self {
            Repository::Url(u) => u.clone(),
            Repository::Folder(f) => f.display().to_string(),
        }
    }

    /// A file of the repository: its bytes (downloaded for a URL: `curl`).
    fn fetch(&self, name: &str) -> Result<Vec<u8>, String> {
        if name.contains("..") || name.starts_with('/') || name.contains('\\') {
            return Err(format!("{name}: not a file of the repository"));
        }
        match self {
            Repository::Folder(dir) => {
                std::fs::read(dir.join(name)).map_err(|e| format!("{}: {e}", dir.join(name).display()))
            }
            Repository::Url(base) => {
                let url = format!("{base}/{name}");
                let out = std::process::Command::new("curl")
                    .args(["-fsSL", "--retry", "3", &url])
                    .output()
                    .map_err(|e| format!("curl {url}: {e}"))?;
                if !out.status.success() {
                    return Err(format!("{url}: {}", String::from_utf8_lossy(&out.stderr).trim()));
                }
                Ok(out.stdout)
            }
        }
    }

    /// The repository's index.
    pub fn index(&self) -> Result<Index, String> {
        let bytes = self.fetch("index.json")?;
        Index::parse(&String::from_utf8_lossy(&bytes)).map_err(|e| format!("{}: {e}", self.describe()))
    }
}

/// A package's archive for a target.
#[derive(Clone, Debug, PartialEq)]
pub struct Archive {
    pub target: String,
    pub file: String,
    pub size: u64,
    pub sha256: String,
}

/// A package of the index.
#[derive(Clone, Debug, PartialEq)]
pub struct Package {
    pub name: String,
    pub version: String,
    pub revision: u32,
    pub summary: String,
    pub license: String,
    pub libraries: Vec<String>,
    pub depends: Vec<String>,
    pub archives: Vec<Archive>,
}

impl Package {
    pub fn archive_for(&self, target: &str) -> Option<&Archive> {
        self.archives.iter().find(|a| a.target == target)
    }

    /// `1.26.2-1`.
    pub fn full_version(&self) -> String {
        format!("{}-{}", self.version, self.revision)
    }
}

/// The repository's index.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Index {
    pub packages: Vec<Package>,
}

/// A name a package may have: lowercase ASCII letters, digits, `-`, `.`, `_`, `+`.
fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "-._+".contains(c))
        && !name.starts_with('.')
}

impl Index {
    pub fn parse(text: &str) -> Result<Index, String> {
        let j = json::parse(text)?;
        let format = j.get("format").as_f64().ok_or("index.json: no format")?;
        if format as u32 != FORMAT {
            return Err(format!("index.json: format {format}, this tool reads {FORMAT} (a newer tool reads it)"));
        }
        let mut packages = Vec::new();
        for p in j.get("packages").as_array() {
            let text = |k: &str| p.get(k).as_str().map(String::from);
            let name = text("name").ok_or("index.json: a package without a name")?;
            if !valid_name(&name) {
                return Err(format!("index.json: {name:?} isn't a package's name"));
            }
            let mut archives = Vec::new();
            for a in p.get("archives").as_array() {
                let file = a.get("file").as_str().ok_or(format!("{name}: an archive without a file"))?.to_string();
                let sha256 = a.get("sha256").as_str().unwrap_or_default().to_ascii_lowercase();
                if sha256.len() != 64 || !sha256.chars().all(|c| c.is_ascii_hexdigit()) {
                    return Err(format!("{name}: {file}'s sha256 isn't 64 hex digits"));
                }
                if file.contains('/') || file.contains('\\') || file.contains("..") {
                    return Err(format!("{name}: {file:?} isn't a file of the repository"));
                }
                archives.push(Archive {
                    target: a.get("target").as_str().ok_or(format!("{name}: {file} has no target"))?.to_string(),
                    file,
                    size: a.get("size").as_f64().unwrap_or(0.0) as u64,
                    sha256,
                });
            }
            packages.push(Package {
                version: text("version").ok_or(format!("{name}: no version"))?,
                revision: p.get("revision").as_f64().unwrap_or(1.0) as u32,
                summary: text("summary").unwrap_or_default(),
                license: text("license").ok_or(format!("{name}: no license"))?,
                libraries: p.get("libraries").strings(),
                depends: p.get("depends").strings(),
                archives,
                name,
            });
        }
        let names: BTreeSet<&str> = packages.iter().map(|p| p.name.as_str()).collect();
        for p in &packages {
            if let Some(missing) = p.depends.iter().find(|d| !names.contains(d.as_str())) {
                return Err(format!("index.json: {} depends on {missing}, which isn't there", p.name));
            }
        }
        Ok(Index { packages })
    }

    pub fn get(&self, name: &str) -> Option<&Package> {
        self.packages.iter().find(|p| p.name == name)
    }

    /// `names` with what they depend on, each once, a dependency before what needs it.
    pub fn with_dependencies(&self, names: &[String]) -> Result<Vec<&Package>, String> {
        fn visit<'a>(
            index: &'a Index,
            name: &str,
            out: &mut Vec<&'a Package>,
            path: &mut Vec<String>,
        ) -> Result<(), String> {
            if out.iter().any(|p| p.name == name) {
                return Ok(());
            }
            if path.iter().any(|p| p == name) {
                return Err(format!("packages depending on each other: {} → {name}", path.join(" → ")));
            }
            let p = index.get(name).ok_or_else(|| format!("{name}: no such package in the repository"))?;
            path.push(name.to_string());
            for d in &p.depends {
                visit(index, d, out, path)?;
            }
            path.pop();
            out.push(p);
            Ok(())
        }
        let mut out = Vec::new();
        for n in names {
            visit(self, n, &mut out, &mut Vec::new())?;
        }
        Ok(out)
    }

    /// The index as its JSON (how a repository's maintainer writes it: [`archive_package`] gives each archive).
    pub fn to_json(&self) -> String {
        let q = json::quote;
        let packages: Vec<String> = self
            .packages
            .iter()
            .map(|p| {
                let archives: Vec<String> = p
                    .archives
                    .iter()
                    .map(|a| {
                        format!(
                            "{{\"target\":{},\"file\":{},\"size\":{},\"sha256\":{}}}",
                            q(&a.target),
                            q(&a.file),
                            a.size,
                            q(&a.sha256)
                        )
                    })
                    .collect();
                let list = |v: &[String]| v.iter().map(|s| q(s)).collect::<Vec<_>>().join(",");
                format!(
                    "{{\"name\":{},\"version\":{},\"revision\":{},\"summary\":{},\"license\":{},\"libraries\":[{}],\
                     \"depends\":[{}],\"archives\":[{}]}}",
                    q(&p.name),
                    q(&p.version),
                    p.revision,
                    q(&p.summary),
                    q(&p.license),
                    list(&p.libraries),
                    list(&p.depends),
                    archives.join(",")
                )
            })
            .collect();
        format!("{{\"format\":{FORMAT},\"packages\":[{}]}}\n", packages.join(",\n"))
    }
}

/// The packages a KompozR library needs prebuilt on a target: its crates' own `[package.metadata.kompoz.prebuilt]`
/// (`<os> = ["name", …]`, os as Rust's `target_os`) where they say, else the tool's table.
pub fn needed_by(library: &str, target: &str) -> Vec<String> {
    let os = target_os(target);
    let names: &[&str] = match (library, os) {
        ("media", "linux") => &["gstreamer-core", "gstreamer-base", "gstreamer-good"],
        ("webview", "linux") => &["wpewebkit"],
        ("mpv", "linux" | "windows") => &["libmpv"],
        ("core", "windows") => &["lavapipe", "vulkan-loader"],
        _ => &[],
    };
    names.iter().map(|s| s.to_string()).collect()
}

/// A target's OS (`x86_64-unknown-linux-gnu` → `linux`, `aarch64-linux-android` → `android`).
pub fn target_os(target: &str) -> &'static str {
    if target.contains("android") {
        "android"
    } else if target.contains("-linux-") {
        "linux"
    } else if target.contains("-windows-") {
        "windows"
    } else if target.contains("-apple-darwin") {
        "macos"
    } else if target.starts_with("wasm32") {
        "web"
    } else {
        "other"
    }
}

/// The package store's root.
pub fn store() -> PathBuf {
    if let Some(home) = std::env::var_os("KOMPOZ_PACKAGES_HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(home);
    }
    let home =
        std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from).unwrap_or_default();
    let data = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or(home.join("AppData/Local"))
    } else if cfg!(target_os = "macos") {
        home.join("Library/Application Support")
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or(home.join(".local/share"))
    };
    data.join("kompoz/packages")
}

/// A package installed in the store.
#[derive(Clone, Debug, PartialEq)]
pub struct Installed {
    pub name: String,
    pub version: String,
    pub revision: u32,
    pub target: String,
    pub license: String,
    pub sha256: String,
    pub from: String,
    pub dir: PathBuf,
}

/// The packages installed for `target`.
pub fn installed_for(target: &str) -> Vec<Installed> {
    installed_in(&store(), target)
}

fn installed_in(store: &Path, target: &str) -> Vec<Installed> {
    let Ok(entries) = std::fs::read_dir(store.join(target)) else { return Vec::new() };
    let mut out: Vec<Installed> = entries
        .flatten()
        .filter_map(|e| {
            let dir = e.path();
            let j = json::parse(&std::fs::read_to_string(dir.join(INSTALLED_FILE)).ok()?).ok()?;
            let text = |k: &str| j.get(k).as_str().unwrap_or_default().to_string();
            Some(Installed {
                name: text("name"),
                version: text("version"),
                revision: j.get("revision").as_f64().unwrap_or(1.0) as u32,
                target: target.to_string(),
                license: text("license"),
                sha256: text("sha256"),
                from: text("from"),
                dir,
            })
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// An installed package's folder, where it is installed for `target`.
pub fn installed_path(name: &str, target: &str) -> Option<PathBuf> {
    let dir = store().join(target).join(name);
    dir.join(INSTALLED_FILE).is_file().then_some(dir)
}

/// What [`install`] did of a package.
#[derive(Clone, Debug, PartialEq)]
pub enum Done {
    Installed { name: String, version: String },
    AlreadyThere { name: String, version: String },
}

/// `names` (with their dependencies) installed for `target` from `repository` into `store`: each archive fetched
/// (cached by its SHA-256 in `cache`), checked against the index's SHA-256 and size, unpacked beside its place, its
/// `kompoz-package.json` checked against the index, then swapped in. A package already there in the same version and
/// revision is left as it is.
pub fn install(
    repository: &Repository,
    index: &Index,
    names: &[String],
    target: &str,
    store: &Path,
    cache: &Path,
) -> Result<Vec<Done>, String> {
    let mut done = Vec::new();
    for p in index.with_dependencies(names)? {
        let archive = p.archive_for(target).ok_or_else(|| {
            let targets: Vec<&str> = p.archives.iter().map(|a| a.target.as_str()).collect();
            format!("{} has no archive for {target} (it has: {})", p.name, targets.join(", "))
        })?;
        let place = store.join(target).join(&p.name);
        let there = installed_in(store, target).into_iter().find(|i| i.name == p.name);
        if there
            .as_ref()
            .is_some_and(|i| i.version == p.version && i.revision == p.revision && i.sha256 == archive.sha256)
        {
            done.push(Done::AlreadyThere { name: p.name.clone(), version: p.full_version() });
            continue;
        }
        let bytes = fetch_checked(repository, archive, cache)?;
        let partial = store.join(target).join(format!(".{}.partial", p.name));
        let _ = std::fs::remove_dir_all(&partial);
        unpack_tar_gz(&bytes, &partial)?;
        let said = json::parse(
            &std::fs::read_to_string(partial.join(PACKAGE_FILE))
                .map_err(|e| format!("{}: no {PACKAGE_FILE} in its archive ({e})", archive.file))?,
        )?;
        for (key, want) in [("name", p.name.as_str()), ("version", p.version.as_str()), ("target", target)] {
            if said.get(key).as_str() != Some(want) {
                let _ = std::fs::remove_dir_all(&partial);
                return Err(format!(
                    "{}: its {PACKAGE_FILE} says {key} {:?}, the index {want:?}",
                    archive.file,
                    said.get(key).as_str()
                ));
            }
        }
        let q = json::quote;
        // (the archive's own license, its target's: one package's targets may differ, the index says all of theirs)
        let license = said.get("license").as_str().filter(|l| !l.is_empty()).unwrap_or(&p.license).to_string();
        let record = format!(
            "{{\"name\":{},\"version\":{},\"revision\":{},\"target\":{},\"license\":{},\"sha256\":{},\"from\":{},\
             \"depends\":[{}]}}\n",
            q(&p.name),
            q(&p.version),
            p.revision,
            q(target),
            q(&license),
            q(&archive.sha256),
            q(&repository.describe()),
            p.depends.iter().map(|d| q(d)).collect::<Vec<_>>().join(",")
        );
        std::fs::write(partial.join(INSTALLED_FILE), record).map_err(|e| format!("{}: {e}", partial.display()))?;
        let old = store.join(target).join(format!(".{}.old", p.name));
        let _ = std::fs::remove_dir_all(&old);
        if place.exists() {
            std::fs::rename(&place, &old).map_err(|e| format!("{}: {e}", place.display()))?;
        }
        std::fs::rename(&partial, &place).map_err(|e| format!("{}: {e}", place.display()))?;
        let _ = std::fs::remove_dir_all(&old);
        done.push(Done::Installed { name: p.name.clone(), version: p.full_version() });
    }
    Ok(done)
}

/// A package removed from the store (and nothing else).
pub fn remove(name: &str, target: &str, store: &Path) -> Result<bool, String> {
    let dir = store.join(target).join(name);
    if !dir.join(INSTALLED_FILE).is_file() {
        return Ok(false);
    }
    std::fs::remove_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    Ok(true)
}

/// An archive's bytes, from the cache where a copy with its SHA-256 is, else fetched and checked (size and SHA-256)
/// and cached.
fn fetch_checked(repository: &Repository, archive: &Archive, cache: &Path) -> Result<Vec<u8>, String> {
    let cached = cache.join("packages").join(&archive.sha256);
    if let Ok(bytes) = std::fs::read(&cached)
        && crate::package::sha256_hex(&bytes) == archive.sha256
    {
        return Ok(bytes);
    }
    if let Repository::Url(base) = repository {
        println!("packages: downloading {base}/{} ({} bytes)", archive.file, archive.size);
    }
    let bytes = repository.fetch(&archive.file)?;
    if archive.size != 0 && bytes.len() as u64 != archive.size {
        return Err(format!("{}: {} bytes, the index says {}", archive.file, bytes.len(), archive.size));
    }
    let got = crate::package::sha256_hex(&bytes);
    if got != archive.sha256 {
        return Err(format!("{}: its SHA-256 is {got}, the index says {}", archive.file, archive.sha256));
    }
    if let Some(parent) = cached.parent() {
        let _ = std::fs::create_dir_all(parent);
        let _ = std::fs::write(&cached, &bytes);
    }
    Ok(bytes)
}

/// A gzipped tar unpacked into `into`: files, folders and symbolic links (ustar's fields, GNU's long names, pax's
/// paths), a path leaving `into` (absolute, or with `..`) an error.
pub fn unpack_tar_gz(bytes: &[u8], into: &Path) -> Result<(), String> {
    let tar = gunzip(bytes)?;
    std::fs::create_dir_all(into).map_err(|e| format!("{}: {e}", into.display()))?;
    let mut at = 0;
    let mut long_name: Option<String> = None;
    while at + 512 <= tar.len() {
        let h = &tar[at..at + 512];
        if h.iter().all(|&b| b == 0) {
            break;
        }
        let field = |r: std::ops::Range<usize>| {
            let f = &h[r];
            String::from_utf8_lossy(&f[..f.iter().position(|&b| b == 0).unwrap_or(f.len())]).into_owned()
        };
        let octal = |r: std::ops::Range<usize>| u64::from_str_radix(field(r).trim(), 8).unwrap_or(0);
        let size = octal(124..136) as usize;
        let flag = h[156];
        let data_start = at + 512;
        let data = tar.get(data_start..data_start + size).ok_or("a tar archive cut short")?;
        at = data_start + size.div_ceil(512) * 512;
        let mut name = match long_name.take() {
            Some(n) => n,
            None => {
                let prefix = field(345..500);
                let name = field(0..100);
                if prefix.is_empty() { name } else { format!("{prefix}/{name}") }
            }
        };
        match flag {
            b'L' => {
                long_name = Some(String::from_utf8_lossy(data).trim_end_matches('\0').to_string());
                continue;
            }
            b'x' => {
                // (pax: a `path=` record names the next entry)
                let text = String::from_utf8_lossy(data);
                long_name = text.lines().find_map(|l| l.split_once(" path=").map(|(_, p)| p.to_string()));
                continue;
            }
            b'g' => continue,
            _ => {}
        }
        name = name.trim_start_matches("./").to_string();
        if name.is_empty() {
            continue;
        }
        let relative = Path::new(&name);
        if relative.is_absolute() || relative.components().any(|c| !matches!(c, std::path::Component::Normal(_))) {
            return Err(format!("{name}: a path leaving the archive's folder"));
        }
        let path = into.join(relative);
        match flag {
            b'5' => std::fs::create_dir_all(&path).map_err(|e| format!("{}: {e}", path.display()))?,
            b'2' => {
                let target = field(157..257);
                if Path::new(&target).is_absolute() {
                    return Err(format!("{name} → {target}: a link leaving the archive's folder"));
                }
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
                }
                let _ = std::fs::remove_file(&path);
                crate::package::symlink(&target, &path)?;
            }
            b'0' | 0 => {
                let mode = octal(100..108) as u32;
                crate::package::write_file(&path, data, if mode == 0 { 0o644 } else { mode & 0o777 })?;
            }
            other => return Err(format!("{name}: a tar entry of a kind this doesn't unpack ({})", other as char)),
        }
    }
    Ok(())
}

/// A gzip member's data (RFC 1952).
fn gunzip(bytes: &[u8]) -> Result<Vec<u8>, String> {
    if bytes.len() < 18 || bytes[..3] != [0x1f, 0x8b, 8] {
        return Err("not a gzip file".into());
    }
    let flags = bytes[3];
    let mut at = 10;
    if flags & 4 != 0 {
        let extra = u16::from_le_bytes([bytes[at], bytes[at + 1]]) as usize;
        at += 2 + extra;
    }
    for flag in [8, 16] {
        if flags & flag != 0 {
            at += bytes[at..].iter().position(|&b| b == 0).ok_or("gzip: a name without its end")? + 1;
        }
    }
    if flags & 2 != 0 {
        at += 2;
    }
    let body = bytes.get(at..bytes.len() - 8).ok_or("gzip: cut short")?;
    let data = miniz_oxide::inflate::decompress_to_vec(body).map_err(|e| format!("gzip: {e:?}"))?;
    let size = u32::from_le_bytes(bytes[bytes.len() - 4..].try_into().unwrap_or_default());
    if size != data.len() as u32 {
        return Err("gzip: its size isn't its data's".into());
    }
    Ok(data)
}

/// A package's folder made into its archive (for a repository's maintainer, and the tests): `kompoz-package.json`
/// written at its top, the folder tarred and gzipped as `<out>/<name>-<version>-<revision>-<target>.tar.gz`; the
/// archive's entry of the index.
pub fn archive_package(dir: &Path, p: &Package, target: &str, out: &Path) -> Result<Archive, String> {
    let q = json::quote;
    let licenses: Vec<String> =
        walk_files(dir).into_iter().filter(|f| f.starts_with("share/licenses/")).map(|f| q(&f)).collect();
    let said = format!(
        "{{\"name\":{},\"version\":{},\"revision\":{},\"target\":{},\"license\":{},\"license_files\":[{}]}}\n",
        q(&p.name),
        q(&p.version),
        p.revision,
        q(target),
        q(&p.license),
        licenses.join(",")
    );
    std::fs::write(dir.join(PACKAGE_FILE), said).map_err(|e| format!("{}: {e}", dir.display()))?;
    let file = format!("{}-{}-{}-{target}.tar.gz", p.name, p.version, p.revision);
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    crate::package::archive::write_tar_gz(dir, "", &out.join(&file))?;
    let bytes = std::fs::read(out.join(&file)).map_err(|e| format!("{file}: {e}"))?;
    Ok(Archive { target: target.into(), file, size: bytes.len() as u64, sha256: crate::package::sha256_hex(&bytes) })
}

/// A folder's files, as `/`-separated paths relative to it.
fn walk_files(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut todo = vec![(dir.to_path_buf(), String::new())];
    while let Some((d, prefix)) = todo.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let name = format!("{prefix}{}", e.file_name().to_string_lossy());
            if e.path().is_dir() {
                todo.push((e.path(), format!("{name}/")));
            } else {
                out.push(name);
            }
        }
    }
    out.sort();
    out
}

/// Reads a whole stream (curl's output piped, a file).
pub fn read_all(mut r: impl Read) -> Result<Vec<u8>, String> {
    let mut v = Vec::new();
    r.read_to_end(&mut v).map_err(|e| e.to_string())?;
    Ok(v)
}

const USAGE: &str = "usage: kompoz packages list [--available] [--target <triple>] [--repository <url or dir>] | \
                     kompoz packages install <name>… [--target <triple>] [--repository <url or dir>] [--yes] | \
                     kompoz packages remove <name>… [--target <triple>] | kompoz packages update [--target <triple>] \
                     [--repository <url or dir>] [--yes] | kompoz packages archive <dir> --name <n> --version <v> \
                     [--revision <r>] --license <spdx> --target <triple> --out <dir>";

/// `kompoz packages …`.
pub fn run(args: &[&str]) -> Result<(), String> {
    let (verb, rest) = args.split_first().ok_or(USAGE)?;
    let mut target = crate::licenses::host_target();
    let (mut repository, mut yes, mut available) = (None, false, false);
    let mut names: Vec<String> = Vec::new();
    let mut fields = std::collections::BTreeMap::new();
    let mut it = rest.iter();
    while let Some(&arg) = it.next() {
        let mut value = || it.next().map(|v| v.to_string()).ok_or_else(|| format!("{arg}: a value is missing"));
        match arg {
            "--target" => target = value()?,
            "--repository" => repository = Some(value()?),
            "--yes" | "-y" => yes = true,
            "--available" => available = true,
            "--name" | "--version" | "--revision" | "--license" | "--out" => {
                fields.insert(arg.trim_start_matches("--").to_string(), value()?);
            }
            a if a.starts_with('-') => return Err(format!("{a}?\n{USAGE}")),
            a => names.push(a.to_string()),
        }
    }
    let repo = Repository::chosen(repository.as_deref());
    match *verb {
        "list" => {
            let installed = installed_for(&target);
            println!("installed for {target} ({}):", store().join(&target).display());
            for i in &installed {
                println!("  {} {}-{} ({}) from {}", i.name, i.version, i.revision, i.license, i.from);
            }
            if available {
                let index = repo.index()?;
                println!("in {} for {target}:", repo.describe());
                for p in index.packages.iter().filter(|p| p.archive_for(&target).is_some()) {
                    let mark = if installed.iter().any(|i| i.name == p.name) { "*" } else { " " };
                    println!(
                        "{mark} {} {} ({}) — {} [for {}]",
                        p.name,
                        p.full_version(),
                        p.license,
                        p.summary,
                        p.libraries.join(", ")
                    );
                }
            }
            Ok(())
        }
        "install" | "update" => {
            let index = repo.index()?;
            let names =
                if *verb == "update" { installed_for(&target).into_iter().map(|i| i.name).collect() } else { names };
            if names.is_empty() {
                return Err(format!("which packages?\n{USAGE}"));
            }
            let plan = index.with_dependencies(&names)?;
            let size: u64 = plan.iter().filter_map(|p| p.archive_for(&target)).map(|a| a.size).sum();
            println!(
                "packages: {} for {target} from {} ({:.1} MB)",
                plan.iter().map(|p| format!("{} {}", p.name, p.full_version())).collect::<Vec<_>>().join(", "),
                repo.describe(),
                size as f64 / 1e6
            );
            if !yes && !crate::doctor::confirm("install them?")? {
                return Err("nothing installed".into());
            }
            for d in install(&repo, &index, &names, &target, &store(), &crate::package::cache_dir())? {
                match d {
                    Done::Installed { name, version } => println!("packages: installed {name} {version}"),
                    Done::AlreadyThere { name, version } => println!("packages: {name} {version} already there"),
                }
            }
            Ok(())
        }
        "remove" => {
            for n in &names {
                if remove(n, &target, &store())? {
                    println!("packages: removed {n}");
                } else {
                    println!("packages: {n} isn't installed for {target}");
                }
            }
            Ok(())
        }
        "archive" => {
            let dir = names.first().ok_or(USAGE)?;
            let field = |k: &str| fields.get(k).cloned().ok_or_else(|| format!("--{k} is missing\n{USAGE}"));
            let p = Package {
                name: field("name")?,
                version: field("version")?,
                revision: fields.get("revision").and_then(|r| r.parse().ok()).unwrap_or(1),
                summary: String::new(),
                license: field("license")?,
                libraries: Vec::new(),
                depends: Vec::new(),
                archives: Vec::new(),
            };
            let a = archive_package(Path::new(dir), &p, &target, Path::new(&field("out")?))?;
            println!(
                "{{\"target\":{},\"file\":{},\"size\":{},\"sha256\":{}}}",
                json::quote(&a.target),
                json::quote(&a.file),
                a.size,
                json::quote(&a.sha256)
            );
            Ok(())
        }
        _ => Err(USAGE.into()),
    }
}

/// `true` where `j` is a JSON object (a test's helper, kept beside the parser's users).
#[cfg(test)]
fn is_object(j: &json::Json) -> bool {
    matches!(j, json::Json::Object(_))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("kompoz-repository-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn package(name: &str, version: &str, depends: &[&str]) -> Package {
        Package {
            name: name.into(),
            version: version.into(),
            revision: 1,
            summary: format!("{name}, prebuilt"),
            license: "LGPL-2.1-or-later".into(),
            libraries: vec!["media".into()],
            depends: depends.iter().map(|d| d.to_string()).collect(),
            archives: Vec::new(),
        }
    }

    /// A repository on disk: two packages, one depending on the other, each an archive with a library, a link to it
    /// and a license; installed into a store, checked, installed again (nothing to do), a newer one swapped in, a
    /// wrong checksum refused, removed.
    #[test]
    fn a_local_repository_installs_into_the_store() {
        let root = temp("local");
        let (repo_dir, store_dir, cache) = (root.join("repo"), root.join("store"), root.join("cache"));
        let target = "x86_64-unknown-linux-gnu";
        let mut index = Index::default();
        for (name, depends) in [("glib", vec![]), ("gstreamer-core", vec!["glib"])] {
            let src = root.join("src").join(name);
            std::fs::create_dir_all(src.join("lib")).unwrap();
            std::fs::create_dir_all(src.join(format!("share/licenses/{name}"))).unwrap();
            std::fs::write(src.join(format!("lib/lib{name}.so.1.0")), format!("{name} library")).unwrap();
            #[cfg(unix)]
            std::os::unix::fs::symlink(format!("lib{name}.so.1.0"), src.join(format!("lib/lib{name}.so.1"))).unwrap();
            std::fs::write(src.join(format!("share/licenses/{name}/COPYING")), "LGPL").unwrap();
            let mut p = package(name, "1.26.2", &depends);
            let archive = archive_package(&src, &p, target, &repo_dir).unwrap();
            p.archives.push(archive);
            index.packages.push(p);
        }
        std::fs::write(repo_dir.join("index.json"), index.to_json()).unwrap();
        let repo = Repository::parse(&repo_dir.to_string_lossy());
        let read = repo.index().unwrap();
        assert_eq!(read, index);
        let done = install(&repo, &read, &["gstreamer-core".into()], target, &store_dir, &cache).unwrap();
        assert_eq!(
            done,
            [
                Done::Installed { name: "glib".into(), version: "1.26.2-1".into() },
                Done::Installed { name: "gstreamer-core".into(), version: "1.26.2-1".into() },
            ]
        );
        let core = store_dir.join(target).join("gstreamer-core");
        assert_eq!(
            std::fs::read_to_string(core.join("lib/libgstreamer-core.so.1.0")).unwrap(),
            "gstreamer-core library"
        );
        #[cfg(unix)]
        assert_eq!(
            std::fs::read_link(core.join("lib/libgstreamer-core.so.1")).unwrap(),
            Path::new("libgstreamer-core.so.1.0")
        );
        let installed = installed_in(&store_dir, target);
        assert_eq!(installed.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), ["glib", "gstreamer-core"]);
        assert!(is_object(&json::parse(&std::fs::read_to_string(core.join(PACKAGE_FILE)).unwrap()).unwrap()));
        // (again: nothing to do)
        let again = install(&repo, &read, &["gstreamer-core".into()], target, &store_dir, &cache).unwrap();
        assert!(again.iter().all(|d| matches!(d, Done::AlreadyThere { .. })));
        // (a newer revision swapped in)
        let mut newer = read.clone();
        let src = root.join("src/glib");
        std::fs::write(src.join("lib/libglib.so.1.0"), "glib, revision 2").unwrap();
        let p = newer.packages.iter_mut().find(|p| p.name == "glib").unwrap();
        p.revision = 2;
        p.archives = vec![archive_package(&src, p, target, &repo_dir).unwrap()];
        let done = install(&repo, &newer, &["glib".into()], target, &store_dir, &cache).unwrap();
        assert_eq!(done, [Done::Installed { name: "glib".into(), version: "1.26.2-2".into() }]);
        assert_eq!(
            std::fs::read_to_string(store_dir.join(target).join("glib/lib/libglib.so.1.0")).unwrap(),
            "glib, revision 2"
        );
        // (a wrong checksum: refused, nothing changed)
        let mut wrong = newer.clone();
        wrong.packages.iter_mut().find(|p| p.name == "glib").unwrap().revision = 3;
        wrong.packages.iter_mut().find(|p| p.name == "glib").unwrap().archives[0].sha256 = "0".repeat(64);
        let err = install(&repo, &wrong, &["glib".into()], target, &store_dir, &root.join("cache2")).unwrap_err();
        assert!(err.contains("SHA-256"), "{err}");
        assert_eq!(installed_in(&store_dir, target)[0].revision, 2);
        // (no archive for another target)
        assert!(
            install(&repo, &read, &["glib".into()], "aarch64-pc-windows-msvc", &store_dir, &cache)
                .unwrap_err()
                .contains("no archive")
        );
        assert!(remove("glib", target, &store_dir).unwrap());
        assert!(!remove("glib", target, &store_dir).unwrap());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_index_is_checked() {
        let ok = r#"{"format":1,"packages":[{"name":"libmpv","version":"0.40.0","license":"GPL-2.0-or-later",
            "archives":[{"target":"x86_64-pc-windows-msvc","file":"libmpv.tar.gz","size":3,"sha256":"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"}]}]}"#;
        let index = Index::parse(ok).unwrap();
        assert_eq!(index.packages[0].archives[0].sha256, "a".repeat(64));
        assert!(Index::parse(&ok.replace("\"format\":1", "\"format\":2")).unwrap_err().contains("newer tool"));
        assert!(Index::parse(&ok.replace("libmpv.tar.gz", "../x.tar.gz")).is_err());
        assert!(Index::parse(&ok.replace("\"name\":\"libmpv\"", "\"name\":\"Lib Mpv\"")).is_err());
        assert!(Index::parse(&ok.replace("AAAA", "ZZZZ")).is_err());
        assert!(
            Index::parse(&ok.replace("\"license\"", "\"depends\":[\"glib\"],\"license\""))
                .unwrap_err()
                .contains("glib")
        );
        let mut cyclic = Index::default();
        cyclic.packages.push(package("a", "1", &["b"]));
        cyclic.packages.push(package("b", "1", &["a"]));
        assert!(cyclic.with_dependencies(&["a".into()]).unwrap_err().contains("each other"));
    }

    #[test]
    fn a_path_leaving_the_folder_is_refused() {
        let root = temp("evil");
        let entries = vec![crate::package::archive::Entry {
            path: "../evil".into(),
            kind: crate::package::archive::Kind::Bytes { mode: 0o644, data: b"x".to_vec() },
        }];
        let bytes = crate::package::archive::gzip(&crate::package::archive::tar(&entries).unwrap());
        assert!(unpack_tar_gz(&bytes, &root.join("into")).unwrap_err().contains("leaving"));
        assert!(!root.join("evil").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn libraries_need_their_packages_per_platform() {
        assert_eq!(
            needed_by("media", "x86_64-unknown-linux-gnu"),
            ["gstreamer-core", "gstreamer-base", "gstreamer-good"]
        );
        assert!(needed_by("media", "aarch64-linux-android").is_empty());
        assert_eq!(needed_by("core", "x86_64-pc-windows-msvc"), ["lavapipe", "vulkan-loader"]);
        assert_eq!(needed_by("webview", "aarch64-unknown-linux-gnu"), ["wpewebkit"]);
        assert_eq!(target_os("wasm32-unknown-unknown"), "web");
    }
}
