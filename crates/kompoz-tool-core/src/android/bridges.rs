//! KompozR's prebuilt Android bridges: each Android module of KompozR's (kompoz-platform's, each library's) and each
//! AndroidX, Media3, Kotlin or Guava library they use, built once with each KompozR release (`cargo xtask android
//! bridges` in KompozR, with Gradle and d8) so that an app is built without Gradle, Kotlin or a JDK.
//!
//! The index of a folder of bridges (`kompozr-android-bridges.txt`), each bridge's folder and a module's sources'
//! hash are KompozR's own: kompoz-api-index's `bridges` module (the format, its one parser and writer, the hash
//! KompozR's xtask wrote the index with). The tool reads the index as a reader of its format's version: a newer
//! minor's unknown records are left out, a newer major is refused with "update the tool".
//!
//! Where the tool finds them: `--bridges <dir>`, else `KOMPOZ_ANDROID_BRIDGES`, else the package store's
//! [`PACKAGE`] (the prebuilt package repository's, installed with `kompoz packages install`).

pub use kompoz_api_index::bridges::{Artifact, INDEX, Index, Module, sources_hash};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// The bridges' package in the prebuilt package repository (its target: `android`).
pub const PACKAGE: &str = "kompozr-android-bridges";

/// A folder of bridges: where it is, and its index.
#[derive(Clone, Debug, PartialEq)]
pub struct Bridges {
    pub dir: PathBuf,
    pub index: Index,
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
        Ok(Bridges { dir: dir.to_path_buf(), index: Index::read(dir)? })
    }

    /// The bridges an app with KompozR's modules `crates` ships, in the order their resources overlay each other
    /// (the libraries first, then KompozR's modules: a module's resource wins over a library's of the same name).
    pub fn bundles_for(&self, crates: &[String]) -> Result<Vec<Bundle>, String> {
        let mut modules = Vec::new();
        let mut uses = BTreeSet::new();
        for krate in crates {
            let m = self.index.module(krate).ok_or_else(|| {
                format!(
                    "the Android bridges in {} have no module {krate} (theirs: {:?})",
                    self.dir.display(),
                    self.index.modules.iter().map(|m| &m.krate).collect::<Vec<_>>()
                )
            })?;
            uses.extend(m.uses.iter().cloned());
            modules.push(Bundle {
                name: m.krate.clone(),
                package: Some(m.package.clone()),
                dir: self.dir.join(&m.folder),
            });
        }
        let mut out = Vec::new();
        for id in uses {
            let a = self
                .index
                .artifact(&id)
                .ok_or_else(|| format!("the Android bridges in {} have no library {id}", self.dir.display()))?;
            out.push(Bundle {
                name: format!("{}:{}", a.id, a.version),
                package: a.package.clone(),
                dir: self.dir.join(&a.folder),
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
        assert_eq!((b.index.kompozr.as_str(), b.index.min_sdk, b.index.modules.len()), ("0.3.0", 29, 2));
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
