//! KompozR's prebuilt Android bridges: each Android module of KompozR's (kompoz-platform's, each library's) and each
//! AndroidX, Media3, Kotlin or Guava library they use, built once with each KompozR release (`cargo xtask android
//! bridges` in KompozR, with Gradle and d8) so that an app is built without Gradle, Kotlin or a JDK.
//!
//! A folder (format 1), its index `kompozr-android-bridges.txt`, one record a line, fields split by tabs:
//!
//! ```text
//! format    1
//! kompozr   <KompozR's version the modules are of>
//! min-sdk   29
//! module    <crate>    <version>    <package>    <sources' hash>    <folder>   a KompozR module (`kompoz-platform`, …)
//! uses      <crate>    <group:artifact>                                one a library the module runs with
//! artifact  <group:artifact>    <version>    <package or ->    <folder>    a library (one version each)
//! ```
//!
//! A bridge's folder: `classes.dex` (`classes2.dex`, …: d8's, release mode, the app's minSdk; never an R class),
//! and where it has them `AndroidManifest.xml`, `res/` (as the AAR has it, compiled by aapt2 with the app),
//! `R.txt` (the resources its code reads through its package's R: the ids are the app's link's), `assets/`,
//! `jni/<abi>/` (native libraries), `resources/` (a JAR's other files: `META-INF/services/…`).
//!
//! The sources' hash ([`sources_hash`]) is the module's `android/` folder's: where the app's graph has the module's
//! sources (a path or Git dependency on KompozR, a checkout), the tool checks the bridges are of those sources.
//!
//! Where the tool finds them: `--bridges <dir>`, else `KOMPOZ_ANDROID_BRIDGES`, else the package store's
//! [`PACKAGE`] (the prebuilt package repository's, installed with `kompoz packages install`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

pub const INDEX: &str = "kompozr-android-bridges.txt";
pub const FORMAT: u32 = 1;
/// The bridges' package in the prebuilt package repository (its target: `android`).
pub const PACKAGE: &str = "kompozr-android-bridges";

#[derive(Clone, Debug, PartialEq)]
pub struct Module {
    pub krate: String,
    pub version: String,
    pub package: String,
    pub hash: String,
    pub dir: PathBuf,
    pub uses: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Artifact {
    pub id: String,
    pub version: String,
    pub package: Option<String>,
    pub dir: PathBuf,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Bridges {
    pub dir: PathBuf,
    pub kompozr: String,
    pub min_sdk: u32,
    pub modules: Vec<Module>,
    pub artifacts: Vec<Artifact>,
}

/// One bridge to ship: its package (none: a JAR's) and folder.
#[derive(Clone, Debug, PartialEq)]
pub struct Bundle {
    pub name: String,
    pub package: Option<String>,
    pub dir: PathBuf,
}

impl Bridges {
    pub fn read(dir: &Path) -> Result<Bridges, String> {
        let index = dir.join(INDEX);
        let text = std::fs::read_to_string(&index).map_err(|e| format!("{}: {e}", index.display()))?;
        let mut b = Bridges {
            dir: dir.to_path_buf(),
            kompozr: String::new(),
            min_sdk: 0,
            modules: Vec::new(),
            artifacts: Vec::new(),
        };
        let mut format = None;
        for line in text.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#')) {
            let f: Vec<&str> = line.split('\t').collect();
            let bad = || format!("{}: `{line}`", index.display());
            match f.as_slice() {
                ["format", v] => format = Some(v.parse::<u32>().map_err(|_| bad())?),
                ["kompozr", v] => b.kompozr = v.to_string(),
                ["min-sdk", v] => b.min_sdk = v.parse().map_err(|_| bad())?,
                ["module", krate, version, package, hash, folder] => b.modules.push(Module {
                    version: version.to_string(),
                    krate: krate.to_string(),
                    package: package.to_string(),
                    hash: hash.to_string(),
                    dir: dir.join(folder),
                    uses: Vec::new(),
                }),
                ["uses", krate, id] => {
                    b.modules.iter_mut().find(|m| m.krate == *krate).ok_or_else(bad)?.uses.push(id.to_string())
                }
                ["artifact", id, version, package, folder] => b.artifacts.push(Artifact {
                    id: id.to_string(),
                    version: version.to_string(),
                    package: (*package != "-").then(|| package.to_string()),
                    dir: dir.join(folder),
                }),
                _ => return Err(bad()),
            }
        }
        if format != Some(FORMAT) {
            return Err(format!("{}: format {format:?}, this tool reads format {FORMAT}", index.display()));
        }
        Ok(b)
    }

    /// The bridges an app with KompozR's modules `crates` ships, in the order their resources overlay each other
    /// (the libraries first, then KompozR's modules: a module's resource wins over a library's of the same name).
    pub fn bundles_for(&self, crates: &[String]) -> Result<Vec<Bundle>, String> {
        let mut modules = Vec::new();
        let mut uses = BTreeSet::new();
        for krate in crates {
            let m = self.modules.iter().find(|m| m.krate == *krate).ok_or_else(|| {
                format!(
                    "the Android bridges in {} have no module {krate} (theirs: {:?})",
                    self.dir.display(),
                    self.modules.iter().map(|m| &m.krate).collect::<Vec<_>>()
                )
            })?;
            uses.extend(m.uses.iter().cloned());
            modules.push(Bundle { name: m.krate.clone(), package: Some(m.package.clone()), dir: m.dir.clone() });
        }
        let mut out = Vec::new();
        for id in uses {
            let a = self
                .artifacts
                .iter()
                .find(|a| a.id == id)
                .ok_or_else(|| format!("the Android bridges in {} have no library {id}", self.dir.display()))?;
            out.push(Bundle {
                name: format!("{}:{}", a.id, a.version),
                package: a.package.clone(),
                dir: a.dir.clone(),
            });
        }
        out.extend(modules);
        Ok(out)
    }
}

/// The bridges an app is built with: `named` (`--bridges`), else `KOMPOZ_ANDROID_BRIDGES`, else the package store's;
/// none where there are none.
pub fn find(named: Option<&Path>) -> Option<PathBuf> {
    named
        .map(Path::to_path_buf)
        .or_else(|| std::env::var_os("KOMPOZ_ANDROID_BRIDGES").filter(|v| !v.is_empty()).map(PathBuf::from))
        .or_else(|| crate::repository::installed_path(PACKAGE, "android"))
}

/// A module's sources' hash: its `android/` folder's files (not `build/`, `.gradle/`), by their paths relative to it
/// (`/`-separated, sorted), each its path, a newline, its size (8 bytes, little-endian) and its bytes (carriage
/// returns left out of both), in one SHA-256. KompozR's xtask hashes the same way.
pub fn sources_hash(dir: &Path) -> Result<String, String> {
    fn walk(dir: &Path, base: &Path, out: &mut BTreeMap<String, PathBuf>) -> Result<(), String> {
        for entry in std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
            let path = entry.map_err(|e| format!("{}: {e}", dir.display()))?.path();
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
            if path.is_dir() {
                if dir == base && matches!(name, "build" | ".gradle" | ".cxx") {
                    continue;
                }
                walk(&path, base, out)?;
            } else {
                let relative = path.strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/");
                out.insert(relative, path);
            }
        }
        Ok(())
    }
    let mut files = BTreeMap::new();
    walk(dir, dir, &mut files)?;
    let mut h = crate::sha256::Sha256::new();
    for (relative, path) in files {
        let mut bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        // (without carriage returns: a Git checkout on Windows may have CRLF where the bridges' had LF)
        bytes.retain(|&b| b != b'\r');
        h.update(relative.as_bytes());
        h.update(b"\n");
        h.update(&(bytes.len() as u64).to_le_bytes());
        h.update(&bytes);
    }
    Ok(h.digest().iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_index_reads_and_gives_an_apps_bundles() {
        let dir = std::env::temp_dir().join(format!("kompoz-bridges-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join(INDEX),
            "format\t1\nkompozr\t0.3.0\nmin-sdk\t29\n\
             module\tkompoz-platform\t0.3.0\tdev.kompozr\tabc\tmodules/kompoz-platform\n\
             uses\tkompoz-platform\torg.jetbrains.kotlin:kotlin-stdlib\n\
             module\tkompoz-media\t0.3.0\tdev.kompozr.media\tdef\tmodules/kompoz-media\n\
             uses\tkompoz-media\torg.jetbrains.kotlin:kotlin-stdlib\nuses\tkompoz-media\tandroidx.core:core\n\
             artifact\torg.jetbrains.kotlin:kotlin-stdlib\t2.4.21\t-\tartifacts/kotlin-stdlib\n\
             artifact\tandroidx.core:core\t1.9.0\tandroidx.core\tartifacts/core\n",
        )
        .unwrap();
        let b = Bridges::read(&dir).unwrap();
        assert_eq!((b.kompozr.as_str(), b.min_sdk, b.modules.len()), ("0.3.0", 29, 2));
        let names = |crates: &[&str]| -> Vec<String> {
            b.bundles_for(&crates.iter().map(|c| c.to_string()).collect::<Vec<_>>())
                .unwrap()
                .into_iter()
                .map(|x| x.name)
                .collect()
        };
        assert_eq!(names(&["kompoz-platform"]), ["org.jetbrains.kotlin:kotlin-stdlib:2.4.21", "kompoz-platform"]);
        assert_eq!(
            names(&["kompoz-platform", "kompoz-media"]),
            [
                "androidx.core:core:1.9.0",
                "org.jetbrains.kotlin:kotlin-stdlib:2.4.21",
                "kompoz-platform",
                "kompoz-media"
            ]
        );
        assert!(b.bundles_for(&["kompoz-camera".into()]).is_err());
        std::fs::create_dir_all(dir.join("src/build")).unwrap();
        std::fs::write(dir.join("src/a.kt"), "a").unwrap();
        let before = sources_hash(&dir.join("src")).unwrap();
        std::fs::write(dir.join("src/build/x"), "x").unwrap();
        assert_eq!(sources_hash(&dir.join("src")).unwrap(), before);
        std::fs::write(dir.join("src/a.kt"), "b").unwrap();
        assert_ne!(sources_hash(&dir.join("src")).unwrap(), before);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
