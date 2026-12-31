//! Where an app takes KompozR from, and what the tool knows of KompozR itself.
//!
//! ## The switch (until KompozR's crates are on crates.io)
//!
//! KompozR's packages are not published on crates.io yet. Until they are, [`PUBLISHED`] is `false`, and an app
//! `kompoz new` makes takes KompozR from its Git repository at the tag of [`FRAMEWORK_VERSION`] (or, given
//! `--framework path:<checkout>` or `KOMPOZR_SOURCE=<checkout>`, from a checkout by path: what KompozR's own
//! developers and this tool's tests use). Once the crates are published, [`PUBLISHED`] becomes `true` and the
//! default is crates.io's `kompoz = "<version>"`; nothing else changes (`add` writes the library's crate as the
//! app's other KompozR dependencies are written: the same source).
//!
//! The tool itself links none of KompozR's crates but one: what it needs of KompozR (the libraries' table, each
//! package's `[package.metadata.kompoz]`, the tested set and the compatibility matrix, the Android modules, the web's
//! JavaScript, the license files) it reads from the app's resolved dependency graph, where cargo has put them (a
//! path, a Git checkout, the registry's sources), so one tool serves apps on any KompozR version it understands. The
//! one is `kompoz-api-index` (std-only), whose `compat` module is KompozR's own reader of its versions, the set and
//! the matrix: it comes the same way as an app's KompozR (the workspace's Cargo.toml: KompozR's Git repository at a
//! revision until [`PUBLISHED`], then crates.io's version).

use std::path::{Path, PathBuf};

/// Whether KompozR's crates are on crates.io (THE SWITCH; see the module's documentation).
pub const PUBLISHED: bool = false;

/// The KompozR version this tool makes new apps with, and was tested with: its umbrella's (`kompoz`'s), the tested
/// set's number.
pub const FRAMEWORK_VERSION: &str = "0.3.0";

/// The core release of [`FRAMEWORK_VERSION`]'s set (its kompoz-set.txt's `core`): what a library `kompoz new
/// --library` makes declares it works with. Up to KompozR 0.6.0 a set's number was its core's; from 0.7.0 `kompoz`'s
/// version is the set's own number, so the two are kept apart.
pub const FRAMEWORK_CORE: &str = "0.3.0";

/// The first KompozR release whose umbrella's version is its set's own number, not its core's.
pub const SET_NUMBERS_SINCE: (u64, u64) = (0, 7);

/// KompozR's repository.
pub const REPOSITORY: &str = "https://github.com/kasimtmc/KompozR";

/// The environment variable naming a KompozR checkout new apps take KompozR from by path (and the tests' checkout).
pub const SOURCE_VARIABLE: &str = "KOMPOZR_SOURCE";

/// Where an app takes KompozR from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// A checkout of KompozR's repository (its root: the folder with `crates/core/kompoz`).
    Path(PathBuf),
    /// KompozR's Git repository (`url`) at a tag, a branch or a revision (`reference`: `tag = "v0.3.0"`).
    Git { url: String, reference: GitReference },
    /// crates.io, at a version requirement (`0.3`).
    Registry { version: String },
}

/// A Git dependency's place: `tag = …`, `branch = …` or `rev = …`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GitReference {
    Tag(String),
    Branch(String),
    Rev(String),
}

impl GitReference {
    /// Its key and value in a dependency's table.
    pub fn key_value(&self) -> (&'static str, &str) {
        match self {
            GitReference::Tag(t) => ("tag", t),
            GitReference::Branch(b) => ("branch", b),
            GitReference::Rev(r) => ("rev", r),
        }
    }
}

impl Source {
    /// The default: `KOMPOZR_SOURCE`'s checkout where it is set, else crates.io once [`PUBLISHED`], else the Git
    /// repository at this tool's KompozR version's tag.
    pub fn default_for_new() -> Source {
        if let Some(path) = std::env::var_os(SOURCE_VARIABLE).filter(|v| !v.is_empty()) {
            return Source::Path(PathBuf::from(path));
        }
        if PUBLISHED {
            Source::Registry { version: minor_requirement(FRAMEWORK_VERSION) }
        } else {
            Source::Git { url: REPOSITORY.into(), reference: GitReference::Tag(format!("v{FRAMEWORK_VERSION}")) }
        }
    }

    /// `--framework`'s value: `path:<checkout>`, `git` (this version's tag), `git:<url>[#tag=…|#branch=…|#rev=…|#<tag>]`,
    /// `crates-io` (this version), `crates-io:<version requirement>`.
    pub fn parse(text: &str) -> Result<Source, String> {
        let (kind, rest) = text.split_once(':').unwrap_or((text, ""));
        match kind {
            "path" if !rest.is_empty() => Ok(Source::Path(PathBuf::from(rest))),
            "git" => {
                let (url, reference) = rest.split_once('#').unwrap_or((rest, ""));
                let url = if url.is_empty() { REPOSITORY } else { url };
                let reference = match reference.split_once('=') {
                    Some(("tag", t)) => GitReference::Tag(t.into()),
                    Some(("branch", b)) => GitReference::Branch(b.into()),
                    Some(("rev", r)) => GitReference::Rev(r.into()),
                    Some((other, _)) => return Err(format!("{other}: tag=, branch= or rev=")),
                    None if reference.is_empty() => GitReference::Tag(format!("v{FRAMEWORK_VERSION}")),
                    None => GitReference::Tag(reference.into()),
                };
                Ok(Source::Git { url: url.into(), reference })
            }
            "crates-io" => Ok(Source::Registry {
                version: if rest.is_empty() { minor_requirement(FRAMEWORK_VERSION) } else { rest.into() },
            }),
            _ => Err(format!(
                "{text}: path:<KompozR checkout>, git[:<url>[#tag=…|#branch=…|#rev=…]] or crates-io[:<version>]"
            )),
        }
    }

    /// A KompozR crate's dependency table's source keys, as TOML inline-table text (`path = "…"`, `git = "…", tag =
    /// "…"`, `version = "…"`), the crate's folder `relative_to` the app's (for a path) where given.
    pub fn dependency(&self, krate: &str, relative_to: Option<&Path>) -> Result<String, String> {
        Ok(match self {
            Source::Path(root) => {
                let dir = crate_dir(root, krate).ok_or_else(|| {
                    format!("{}: no {krate} in this KompozR checkout (crates/core or crates/libs)", root.display())
                })?;
                let dir = match relative_to {
                    Some(base) => relative(&dir, base),
                    None => dir,
                };
                format!("path = \"{}\"", toml_text(&dir.to_string_lossy().replace('\\', "/")))
            }
            Source::Git { url, reference } => {
                let (key, value) = reference.key_value();
                format!("git = \"{}\", {key} = \"{}\"", toml_text(url), toml_text(value))
            }
            Source::Registry { version } => format!("version = \"{}\"", toml_text(version)),
        })
    }
}

/// The first KompozR release with `kompoz::app_icon!()` (stage 20: the packages' icon embedded, the running app's
/// own).
pub const APP_ICON_SINCE: &str = "0.5.0";

impl Source {
    /// Whether the KompozR this names has `kompoz::app_icon!()`: a checkout that has the macro; a branch or a
    /// revision (KompozR as it is developed); a tag or a version requirement of [`APP_ICON_SINCE`] or later.
    pub fn has_app_icon(&self) -> bool {
        match self {
            Source::Path(root) => root.join("crates/core/kompoz-macros/src/app_icon.rs").is_file(),
            Source::Git { reference: GitReference::Tag(tag), .. } => {
                version_at_least(tag.trim_start_matches('v'), APP_ICON_SINCE)
            }
            Source::Git { .. } => true,
            Source::Registry { version } => {
                version_at_least(version.trim_start_matches(['^', '=', '~']), APP_ICON_SINCE)
            }
        }
    }
}

/// Whether `version` (`0.5`, `0.5.1`; a missing part is 0) is `least` or later; a version that isn't numbers isn't.
fn version_at_least(version: &str, least: &str) -> bool {
    let parts = |v: &str| -> Option<Vec<u64>> {
        let mut p: Vec<u64> = v.split('.').map(|x| x.parse().ok()).collect::<Option<_>>()?;
        p.resize(3, 0);
        Some(p)
    };
    matches!((parts(version), parts(least)), (Some(v), Some(l)) if v >= l)
}

/// `0.3.0` → `0.3` (cargo's caret: any 0.3.x).
pub fn minor_requirement(version: &str) -> String {
    let mut parts = version.split('.');
    match (parts.next(), parts.next()) {
        (Some(major), Some(minor)) => format!("{major}.{minor}"),
        _ => version.to_string(),
    }
}

/// The folders a KompozR checkout keeps its crates in: the core every app gets, the add-on libraries.
pub const CRATE_GROUPS: [&str; 2] = ["crates/core", "crates/libs"];

/// A KompozR crate's folder in a checkout, by its name (`kompoz-media` → `<root>/crates/libs/kompoz-media`).
pub fn crate_dir(root: &Path, krate: &str) -> Option<PathBuf> {
    CRATE_GROUPS.iter().map(|g| root.join(g).join(krate)).find(|d| d.join("Cargo.toml").is_file())
}

/// Whether `dir` is a checkout of KompozR's repository (its root).
pub fn is_checkout(dir: &Path) -> bool {
    dir.join("crates/core/kompoz/Cargo.toml").is_file()
}

/// The checkout a KompozR crate's folder is in (`…/crates/core/kompoz` → `…`), where it is in one (a path dependency
/// or a Git checkout; crates.io's sources are each crate alone).
pub fn checkout_of(crate_dir: &Path) -> Option<PathBuf> {
    crate_dir.ancestors().skip(1).find(|d| is_checkout(d)).map(Path::to_path_buf)
}

/// A checkout's version and repository (its Cargo.toml's `[workspace.package]`).
pub fn checkout_facts(root: &Path) -> Result<(String, String), String> {
    let text = std::fs::read_to_string(root.join("Cargo.toml")).map_err(|e| format!("{}: {e}", root.display()))?;
    let document: toml_edit::DocumentMut = text.parse().map_err(|e| format!("{}: {e}", root.display()))?;
    let package = document.get("workspace").and_then(|w| w.get("package"));
    let field = |key: &str| {
        package
            .and_then(|p| p.get(key))
            .and_then(|v| v.as_str())
            .map(String::from)
            .ok_or_else(|| format!("{}: KompozR's Cargo.toml has no workspace.package.{key}", root.display()))
    };
    Ok((field("version")?, field("repository")?))
}

/// Where `path` is relative to `base` (`../../crates/core/kompoz`), both absolute.
pub fn relative(path: &Path, base: &Path) -> PathBuf {
    let (p, b): (Vec<_>, Vec<_>) = (path.components().collect(), base.components().collect());
    let common = p.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let mut out = PathBuf::new();
    for _ in common..b.len() {
        out.push("..");
    }
    for c in &p[common..] {
        out.push(c);
    }
    out
}

/// A TOML basic string's content (its escapes).
pub fn toml_text(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// The KompozR checkout the tests use: `KOMPOZR_SOURCE`, else `../KompozR` beside this tool's repository.
pub fn checkout_for_tests() -> Option<PathBuf> {
    let named = std::env::var_os(SOURCE_VARIABLE).filter(|v| !v.is_empty()).map(PathBuf::from);
    let beside = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../KompozR");
    named.or(Some(beside)).filter(|d| is_checkout(d)).and_then(|d| std::fs::canonicalize(d).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn which_kompozr_has_app_icon() {
        let tag = |t: &str| Source::Git { url: REPOSITORY.into(), reference: GitReference::Tag(t.into()) };
        assert!(!tag("v0.4.0").has_app_icon() && !tag("v0.3.0").has_app_icon());
        assert!(tag("v0.5.0").has_app_icon() && tag("v1.0.0").has_app_icon() && tag("v0.10.1").has_app_icon());
        assert!(Source::parse("git:#branch=stage20").unwrap().has_app_icon());
        assert!(Source::parse("git:#rev=0123abc").unwrap().has_app_icon());
        assert!(!Source::Registry { version: "0.4".into() }.has_app_icon());
        assert!(Source::Registry { version: "^0.5".into() }.has_app_icon());
        assert!(!Source::Path(std::env::temp_dir().join("no-kompozr-here")).has_app_icon());
        if let Some(root) = checkout_for_tests()
            && root.join("crates/core/kompoz-macros/src/app_icon.rs").is_file()
        {
            assert!(Source::Path(root).has_app_icon());
        }
    }

    #[test]
    fn sources_are_read() {
        assert_eq!(Source::parse("path:/k").unwrap(), Source::Path("/k".into()));
        assert_eq!(
            Source::parse("git").unwrap(),
            Source::Git { url: REPOSITORY.into(), reference: GitReference::Tag(format!("v{FRAMEWORK_VERSION}")) }
        );
        assert_eq!(
            Source::parse("git:https://x/y#branch=stage20").unwrap(),
            Source::Git { url: "https://x/y".into(), reference: GitReference::Branch("stage20".into()) }
        );
        assert_eq!(
            Source::parse("git:https://x/y#v1.0.0").unwrap(),
            Source::Git { url: "https://x/y".into(), reference: GitReference::Tag("v1.0.0".into()) }
        );
        assert_eq!(Source::parse("crates-io").unwrap(), Source::Registry { version: "0.3".into() });
        assert_eq!(Source::parse("crates-io:1.2.3").unwrap(), Source::Registry { version: "1.2.3".into() });
        assert!(Source::parse("path:").is_err());
        assert!(Source::parse("svn").is_err());
        assert!(Source::parse("git:u#frob=1").is_err());
    }

    #[test]
    fn dependencies_are_written() {
        let git = Source::parse("git:https://x/y#rev=abc").unwrap();
        assert_eq!(git.dependency("kompoz", None).unwrap(), "git = \"https://x/y\", rev = \"abc\"");
        let registry = Source::Registry { version: "0.3".into() };
        assert_eq!(registry.dependency("kompoz-media", None).unwrap(), "version = \"0.3\"");
        assert!(Source::Path("/nowhere".into()).dependency("kompoz", None).is_err());
        assert_eq!(relative(Path::new("/w/crates"), Path::new("/w/examples/app")), PathBuf::from("../../crates"));
        assert_eq!(minor_requirement("1.2.3"), "1.2");
    }
}
