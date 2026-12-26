//! Whether an app's KompozR packages go together: the core every app has, each library's declared range of cores,
//! its sibling libraries' versions, and KompozR's tested set and compatibility matrix — read from the app's resolved
//! graph (`cargo metadata`), the way `kompoz doctor` reports it and `kompoz add` checks a library before keeping it.
//!
//! ## What this reads (KompozR's versioning, stage 20)
//!
//! KompozR defines the scheme and reads it itself: the `compat` module of its API index (`kompoz-api-index`), which
//! this tool depends on rather than parsing a second time. Each KompozR package (and any third-party library made
//! for KompozR) says in its Cargo.toml:
//!
//! ```toml
//! [package.metadata.kompoz]
//! part = "library"     # "core" (a crate of the core, released with it), "library" (an add-on), "tool"
//! core = "0.3.0"       # a library's and a tool's: the cores it works with (Cargo's requirement syntax)
//! ```
//!
//! Its requirements of sibling libraries are its ordinary Cargo dependencies' (`dependencies[].req` of `cargo
//! metadata`). The umbrella crate (`kompoz`) ships two files beside its manifest: the tested set
//! ([`SET_FILE`], `kompoz-set 1`: every package of the release with the version tested together, and the library each
//! crate is part of) and the compatibility matrix ([`MATRIX_FILE`], `kompoz-compat-matrix 1`: each (package version,
//! core version) pair CI built together). A library's name is the set's (its crate record's library field); a
//! third-party library, absent from the set, is named by its crate. A package that declares no `core` is
//! "undeclared": neither compatible nor not.
//!
//! The core's version is that of the core's crates in the graph ([`CORE_CRATE`]'s); `kompoz-runtime`'s `links =
//! "kompozr-core"` ([`CORE_LINKS`]) makes Cargo refuse two cores as it resolves, and an older graph with two is the
//! first problem reported.

pub use kompoz_api_index::compat::{CORE_LINKS, Finding, Matrix, Part, SET_FILE, Set, Version, VersionReq};
use kompoz_api_index::json::Json;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// The compatibility matrix's file, beside the umbrella's manifest (with [`SET_FILE`]).
pub const MATRIX_FILE: &str = "compat-matrix.txt";

/// The crate whose version is the core's.
pub const CORE_CRATE: &str = "kompoz-runtime";

/// The umbrella crate: its folder has the tested set and the matrix.
pub const UMBRELLA: &str = "kompoz";

/// Parses a version (`0.3.0`).
pub fn version(text: &str) -> Result<Version, String> {
    Version::parse(text)
}

/// Parses a version requirement (`>=0.3, <0.5`, `0.3`).
pub fn requirement(text: &str) -> Result<VersionReq, String> {
    VersionReq::parse(text)
}

/// What a KompozR package of the graph says of itself.
#[derive(Clone, Debug, PartialEq)]
pub struct Package {
    pub name: String,
    pub version: Version,
    /// What it is (`part`), where it says.
    pub part: Option<Part>,
    /// The library it is part of: the tested set's, else (a third-party library) its crate's name; none for the
    /// core's crates.
    pub library: Option<String>,
    /// The cores it works with, where it says.
    pub core: Option<VersionReq>,
    /// Its requirements of the graph's other KompozR packages (its Cargo dependencies': name, requirement).
    pub wants: Vec<(String, VersionReq)>,
    /// Its folder.
    pub dir: PathBuf,
}

/// A problem of the graph, with what solves it.
#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    /// The package that has it.
    pub package: String,
    pub what: String,
    /// What to do.
    pub fix: String,
}

/// The graph's KompozR packages and how they go together.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    /// The core's versions in the graph (one, where all is well).
    pub cores: Vec<Version>,
    pub packages: Vec<Package>,
    pub problems: Vec<Problem>,
    /// Packages that declare nothing of the cores they work with (no `core`): neither compatible nor not.
    pub undeclared: Vec<String>,
    /// Packages declared compatible with the app's core but never built with it (the matrix hasn't the pair).
    pub untested: Vec<Finding>,
    /// The tested set, where the graph's umbrella has one.
    pub set: Option<Set>,
    /// Whether the graph's umbrella has the matrix.
    pub matrix: bool,
    /// Packages whose version isn't the tested set's (package, version, tested).
    pub off_the_set: Vec<(String, Version, Version)>,
    /// What couldn't be read (a set or matrix of another format).
    pub notes: Vec<String>,
}

impl Report {
    pub fn is_ok(&self) -> bool {
        self.problems.is_empty()
    }
}

/// Whether a package is one of KompozR's (its name `kompoz` or `kompoz-…`), or declares a KompozR part or core.
fn is_kompozr(p: &Json) -> bool {
    let meta = p.get("metadata").get("kompoz");
    p.get("name").as_str().is_some_and(|n| n == UMBRELLA || n.starts_with("kompoz-"))
        || meta.get("part").as_str().is_some()
        || meta.get("core").as_str().is_some()
}

/// The newest package of `name` in `cargo metadata`'s JSON.
fn newest<'a>(metadata: &'a Json, name: &str) -> Option<&'a Json> {
    metadata
        .get("packages")
        .as_array()
        .iter()
        .filter(|p| p.get("name").as_str() == Some(name))
        .filter_map(|p| Some((version(p.get("version").as_str()?).ok()?, p)))
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, p)| p)
}

/// A package's folder.
fn dir_of(p: &Json) -> Option<PathBuf> {
    Path::new(p.get("manifest_path").as_str()?).parent().map(Path::to_path_buf)
}

/// The folder with the tested set and the matrix: the graph's umbrella's (the newest), else — an app depending on
/// KompozR's crates directly — the umbrella's folder beside the core's crate where cargo has it (a KompozR checkout
/// or a Git source: `kompoz`; the registry's sources: `kompoz-<the core's version>`).
pub fn tested_dir(metadata: &Json) -> Option<PathBuf> {
    if let Some(dir) = newest(metadata, UMBRELLA).and_then(dir_of) {
        return Some(dir);
    }
    let core = newest(metadata, CORE_CRATE)?;
    let parent = dir_of(core)?.parent()?.to_path_buf();
    let versioned = format!("{UMBRELLA}-{}", core.get("version").as_str()?);
    [UMBRELLA, versioned.as_str()].iter().map(|d| parent.join(d)).find(|d| d.join(SET_FILE).is_file())
}

/// The tested set and the matrix of the folder [`tested_dir`] finds, each where it is there; what couldn't be read
/// said in `notes`.
pub fn tested(metadata: &Json, notes: &mut Vec<String>) -> (Option<Set>, Option<Matrix>) {
    let Some(dir) = tested_dir(metadata) else { return (None, None) };
    let mut read = |file: &str| -> Option<String> {
        let path = dir.join(file);
        if !path.is_file() {
            return None;
        }
        std::fs::read_to_string(&path).map_err(|e| notes.push(format!("{}: {e}", path.display()))).ok()
    };
    let (set, matrix) = (read(SET_FILE), read(MATRIX_FILE));
    let set =
        set.and_then(|t| Set::parse(&t).map_err(|e| notes.push(format!("{}: {e}", dir.join(SET_FILE).display()))).ok());
    let matrix = matrix.and_then(|t| {
        Matrix::parse(&t).map_err(|e| notes.push(format!("{}: {e}", dir.join(MATRIX_FILE).display()))).ok()
    });
    (set, matrix)
}

/// The KompozR packages of `cargo metadata`'s JSON (all of its packages: an app's whole graph), their libraries
/// named by `set`'s records where it has them.
pub fn packages_of(metadata: &Json, set: Option<&Set>) -> Vec<Package> {
    let all = metadata.get("packages").as_array();
    let names: BTreeSet<&str> = all.iter().filter(|p| is_kompozr(p)).filter_map(|p| p.get("name").as_str()).collect();
    let mut out: Vec<Package> = all
        .iter()
        .filter(|p| is_kompozr(p))
        .filter_map(|p| {
            let meta = p.get("metadata").get("kompoz");
            let name = p.get("name").as_str()?.to_string();
            let part = meta.get("part").as_str().and_then(|s| Part::parse(s).ok());
            let core = meta.get("core").as_str().and_then(|r| requirement(r).ok());
            let library = match (part, set.and_then(|s| s.krate(&name))) {
                (Some(Part::Core), _) => None,
                (_, Some(record)) => record.library.clone(),
                (Some(_), None) => Some(name.clone()),
                (None, None) => core.as_ref().map(|_| name.clone()),
            };
            let wants = p
                .get("dependencies")
                .as_array()
                .iter()
                .filter(|d| d.get("kind").as_str() != Some("dev"))
                .filter_map(|d| {
                    let n = d.get("name").as_str().filter(|n| names.contains(n))?;
                    Some((n.to_string(), requirement(d.get("req").as_str()?).ok()?))
                })
                .collect();
            Some(Package {
                version: version(p.get("version").as_str()?).ok()?,
                dir: dir_of(p)?,
                name,
                part,
                library,
                core,
                wants,
            })
        })
        .collect();
    out.sort_by(|a, b| (&a.name, &a.version).cmp(&(&b.name, &b.version)));
    out
}

/// How the graph's KompozR packages go together.
pub fn check(metadata: &Json) -> Report {
    let mut report = Report::default();
    let (set, matrix) = tested(metadata, &mut report.notes);
    let packages = packages_of(metadata, set.as_ref());
    report.matrix = matrix.is_some();
    let cores: BTreeSet<Version> =
        packages.iter().filter(|p| p.name == CORE_CRATE).map(|p| p.version.clone()).collect();
    report.cores = cores.into_iter().collect();
    if report.cores.len() > 1 {
        let all: Vec<String> = report.cores.iter().map(|v| v.to_string()).collect();
        report.problems.push(Problem {
            package: CORE_CRATE.into(),
            what: format!("two or more cores in one app: {}", all.join(", ")),
            fix: "make every KompozR library depend on the same core: `kompoz doctor` lists who wants which; update \
                  the older libraries (`cargo update -p <library>`) or keep the core they share"
                .into(),
        });
    }
    // The cores each library declares, against the app's (the newest, where there are several).
    if let Some(core) = report.cores.last().cloned() {
        let resolved: Vec<kompoz_api_index::compat::Resolved> = packages
            .iter()
            .map(|p| kompoz_api_index::compat::Resolved {
                name: p.name.clone(),
                version: p.version.clone(),
                core: p.core.clone(),
            })
            .collect();
        for finding in kompoz_api_index::compat::check(&resolved, &core, matrix.as_ref()) {
            match &finding {
                Finding::NeedsOtherCore { krate, version, wants, core, newest } => report.problems.push(Problem {
                    package: format!("{krate} {version}"),
                    what: format!("works with KompozR's core {wants}, the app's is {core}"),
                    fix: suggestion(krate, version, wants, core, newest.as_ref(), matrix.as_ref()),
                }),
                Finding::Untested { .. } => report.untested.push(finding),
            }
        }
    }
    // A sibling library in two versions (Cargo keeps semver-incompatible ones apart): who wants which.
    let mut versions: BTreeMap<&str, BTreeSet<&Version>> = BTreeMap::new();
    for p in &packages {
        versions.entry(p.name.as_str()).or_default().insert(&p.version);
    }
    for (sibling, have) in versions.iter().filter(|(n, v)| v.len() > 1 && **n != CORE_CRATE) {
        let mut who = Vec::new();
        for v in have {
            let by: Vec<String> = packages
                .iter()
                .filter_map(|p| {
                    let (_, req) = p.wants.iter().find(|(n, r)| n == sibling && r.matches(v))?;
                    Some(format!("{} {} ({req})", p.name, p.version))
                })
                .collect();
            who.push(if by.is_empty() { v.to_string() } else { format!("{v} for {}", by.join(", ")) });
        }
        report.problems.push(Problem {
            package: sibling.to_string(),
            what: format!("two or more versions in one app: {}", who.join("; ")),
            fix: format!(
                "the libraries wanting the older {sibling} want an update (`cargo update -p <library>`; `kompoz \
                 doctor` after it), or take a {sibling} every one of them takes"
            ),
        });
    }
    for p in &packages {
        if p.core.is_none() && p.name != CORE_CRATE && p.part != Some(Part::Core) {
            report.undeclared.push(format!("{} {}", p.name, p.version));
        }
        if let Some(tested) = set.as_ref().and_then(|s| s.krate(&p.name))
            && tested.version != p.version
        {
            report.off_the_set.push((p.name.clone(), p.version.clone(), tested.version.clone()));
        }
    }
    report.undeclared.dedup();
    report.packages = packages;
    report.set = set;
    report
}

/// What to do about a library that wants other cores than the app's: the newest version of it the matrix has
/// tested with the app's core, else the cores its own version was tested with.
fn suggestion(
    krate: &str,
    version: &Version,
    wants: &VersionReq,
    core: &Version,
    newest: Option<&Version>,
    matrix: Option<&Matrix>,
) -> String {
    if let Some(n) = newest {
        return format!(
            "use {krate} {n}, the newest one tested with core {core} (`cargo update -p {krate} --precise {n}`, its \
             requirement in Cargo.toml changed where it doesn't take {n}), or a core it takes ({wants})"
        );
    }
    let cores: Vec<String> =
        matrix.map(|m| m.cores_of(krate, version)).unwrap_or_default().iter().map(|v| v.to_string()).collect();
    let tested = if cores.is_empty() { String::new() } else { format!(" (it was tested with {})", cores.join(", ")) };
    format!(
        "no version of {krate} was tested with core {core}: use a core it takes, {wants}{tested} — KompozR's core \
         and libraries together (`kompoz` and its libraries: `cargo update -p kompoz`) — or wait for a {krate} for \
         core {core}"
    )
}

/// The report as text (`kompoz doctor`'s part).
pub fn to_text(r: &Report) -> String {
    let mut t = String::new();
    let set = r.set.as_ref().and_then(|s| s.version.as_ref()).map(|v| format!(" (KompozR {v}'s tested set)"));
    match r.cores.as_slice() {
        [] => t.push_str("  no KompozR core in the app's graph\n"),
        [one] => t.push_str(&format!("  core {one}{}\n", set.unwrap_or_default())),
        many => t.push_str(&format!("  cores {}\n", many.iter().map(|v| v.to_string()).collect::<Vec<_>>().join(", "))),
    }
    let libraries: BTreeSet<String> = r
        .packages
        .iter()
        .filter(|p| p.part != Some(Part::Core) && p.name != CORE_CRATE)
        .filter_map(|p| match &p.library {
            Some(l) if *l != p.name => Some(format!("{} {} ({l})", p.name, p.version)),
            Some(_) => Some(format!("{} {}", p.name, p.version)),
            None => p.core.as_ref().map(|_| format!("{} {}", p.name, p.version)),
        })
        .collect();
    for l in &libraries {
        t.push_str(&format!("  {l}\n"));
    }
    if r.problems.is_empty() {
        t.push_str("  the app's KompozR packages go together\n");
    }
    for p in &r.problems {
        t.push_str(&format!("  ✗ {}: {}\n    → {}\n", p.package, p.what, p.fix));
    }
    for u in &r.untested {
        t.push_str(&format!("  ! {u}\n"));
    }
    if !r.undeclared.is_empty() {
        t.push_str(&format!(
            "  {} package(s) say nothing of the cores they work with (no [package.metadata.kompoz] core): {}\n",
            r.undeclared.len(),
            r.undeclared.join(", ")
        ));
    }
    for (name, have, tested) in &r.off_the_set {
        t.push_str(&format!("  {name} {have}: the tested set has {tested}\n"));
    }
    for n in &r.notes {
        t.push_str(&format!("  ! {n}\n"));
    }
    t
}

/// The report as JSON.
pub fn to_json(r: &Report) -> String {
    let q = kompoz_api_index::json::quote;
    let strings = |v: &[String]| v.iter().map(|s| q(s)).collect::<Vec<_>>().join(",");
    let problems: Vec<String> = r
        .problems
        .iter()
        .map(|p| format!("{{\"package\":{},\"what\":{},\"fix\":{}}}", q(&p.package), q(&p.what), q(&p.fix)))
        .collect();
    let packages: Vec<String> = r
        .packages
        .iter()
        .map(|p| {
            format!(
                "{{\"name\":{},\"version\":{},\"part\":{},\"library\":{},\"core\":{}}}",
                q(&p.name),
                q(&p.version.to_string()),
                p.part.map_or("null".into(), |x| q(x.as_str())),
                p.library.as_deref().map_or("null".into(), q),
                p.core.as_ref().map_or("null".into(), |c| q(c.as_str()))
            )
        })
        .collect();
    let untested: Vec<String> = r.untested.iter().map(|u| u.to_string()).collect();
    let off: Vec<String> = r
        .off_the_set
        .iter()
        .map(|(n, v, t)| {
            format!("{{\"name\":{},\"version\":{},\"tested\":{}}}", q(n), q(&v.to_string()), q(&t.to_string()))
        })
        .collect();
    format!(
        "{{\"cores\":[{}],\"ok\":{},\"set\":{},\"matrix\":{},\"packages\":[{}],\"problems\":[{}],\"untested\":[{}],\
         \"undeclared\":[{}],\"offTheSet\":[{}],\"notes\":[{}]}}",
        r.cores.iter().map(|v| q(&v.to_string())).collect::<Vec<_>>().join(","),
        r.is_ok(),
        r.set.as_ref().and_then(|s| s.version.as_ref()).map_or("null".into(), |v| q(&v.to_string())),
        r.matrix,
        packages.join(","),
        problems.join(","),
        strings(&untested),
        strings(&r.undeclared),
        off.join(","),
        strings(&r.notes)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `cargo metadata`'s JSON of `packages`: (name, version, metadata, dependencies as (name, req)), in `root`.
    fn metadata(root: &str, packages: &[(&str, &str, &str, &[(&str, &str)])]) -> Json {
        let items: Vec<String> = packages
            .iter()
            .map(|(name, version, meta, deps)| {
                let deps: Vec<String> = deps
                    .iter()
                    .map(|(n, r)| format!(r#"{{"name":"{n}","req":"{r}","kind":null}}"#))
                    .collect();
                format!(
                    r#"{{"name":"{name}","version":"{version}","manifest_path":"{root}/{name}-{version}/Cargo.toml","metadata":{meta},"dependencies":[{}]}}"#,
                    deps.join(",")
                )
            })
            .collect();
        kompoz_api_index::json::parse(&format!(r#"{{"packages":[{}]}}"#, items.join(","))).unwrap()
    }

    const LIBRARY: &str = r#"{"kompoz":{"part":"library","core":"0.3"}}"#;
    const CORE: &str = r#"{"kompoz":{"part":"core"}}"#;

    #[test]
    fn a_library_for_another_core_is_a_problem_with_a_fix() {
        let m = metadata(
            "/r",
            &[
                ("kompoz-runtime", "0.3.2", CORE, &[]),
                ("kompoz-media", "0.4.0", r#"{"kompoz":{"part":"library","core":">=0.4, <0.6"}}"#, &[]),
                ("kompoz-camera", "0.3.1", LIBRARY, &[]),
                ("kompoz-maps", "1.0.0", r#"{"kompoz":{"part":"library"}}"#, &[]),
                ("libc", "0.2.1", "null", &[]),
            ],
        );
        let r = check(&m);
        assert_eq!(r.cores, [Version::new(0, 3, 2)]);
        assert_eq!(r.problems.len(), 1);
        assert_eq!(r.problems[0].package, "kompoz-media 0.4.0");
        assert!(r.problems[0].fix.contains("no version of kompoz-media was tested"), "{}", r.problems[0].fix);
        assert_eq!(r.undeclared, ["kompoz-maps 1.0.0"]);
        assert_eq!(r.packages.len(), 4);
        // (no set: a library is named by its crate, never by its part)
        let text = to_text(&r);
        assert!(text.contains("core 0.3.2") && text.contains("✗ kompoz-media 0.4.0"), "{text}");
        assert!(text.contains("  kompoz-camera 0.3.1\n") && !text.contains("(library)"), "{text}");
        let json = kompoz_api_index::json::parse(&to_json(&r)).unwrap();
        assert_eq!(json.get("ok").as_bool(), Some(false));
        assert_eq!(json.get("packages").as_array()[1].get("part").as_str(), Some("library"));
    }

    #[test]
    fn two_cores_and_a_sibling_in_two_versions() {
        let m = metadata(
            "/r",
            &[
                ("kompoz-runtime", "0.5.0", CORE, &[]),
                ("kompoz-runtime", "0.4.0", CORE, &[]),
                ("kompoz-webview", "0.3.0", LIBRARY, &[("kompoz-video", "^0.3"), ("kompoz-runtime", "^0.4")]),
                ("kompoz-player", "0.5.0", LIBRARY, &[("kompoz-video", "^0.5")]),
                ("kompoz-video", "0.3.0", LIBRARY, &[]),
                ("kompoz-video", "0.5.0", LIBRARY, &[]),
            ],
        );
        let r = check(&m);
        assert_eq!(r.cores.len(), 2);
        let what: Vec<&str> = r.problems.iter().map(|p| p.what.as_str()).collect();
        assert!(what[0].starts_with("two or more cores"));
        assert!(what.iter().any(|w| w.starts_with("works with KompozR's core 0.3")), "{what:?}");
        let sibling = r.problems.iter().find(|p| p.package == "kompoz-video").unwrap();
        assert_eq!(
            sibling.what,
            "two or more versions in one app: 0.3.0 for kompoz-webview 0.3.0 (^0.3); 0.5.0 for kompoz-player 0.5.0 \
             (^0.5)"
        );
    }

    #[test]
    fn the_set_names_libraries_and_the_matrix_suggests_versions() {
        let root = std::env::temp_dir().join(format!("kompoz-compat-{}", std::process::id()));
        let umbrella = root.join("kompoz-0.3.0");
        std::fs::create_dir_all(&umbrella).unwrap();
        std::fs::write(
            umbrella.join(SET_FILE),
            "kompoz-set 1\nset\t0.3.0\ncore\t0.3.0\ncrate\tkompoz-runtime\t0.3.0\tcore\t-\t-\n\
             crate\tkompoz-media-hls\t0.3.0\tlibrary\tmedia-streaming\t0.3.0\n\
             crate\tkompoz-av1\t0.3.0\tlibrary\t-\t0.3.0\ncrate\tkompoz-lsp\t0.3.0\ttool\t-\t0.3.0\n\
             crate\tkompoz-camera\t0.3.0\tlibrary\tcamera\t0.3.0\n",
        )
        .unwrap();
        std::fs::write(
            umbrella.join(MATRIX_FILE),
            "kompoz-compat-matrix 1\ntested\tkompoz-media-hls\t0.3.0\t0.3.0\ntested\tkompoz-av1\t0.3.0\t0.3.0\n\
             tested\tkompoz-camera\t0.3.0\t0.3.0\ntested\tkompoz-camera\t0.3.1\t0.3.0\n\
             tested\tkompoz-camera\t0.4.0\t0.4.0\n",
        )
        .unwrap();
        let root_text = root.to_string_lossy().replace('\\', "/");
        let m = metadata(
            &root_text,
            &[
                ("kompoz", "0.3.0", CORE, &[]),
                ("kompoz-runtime", "0.3.0", CORE, &[]),
                ("kompoz-media-hls", "0.3.0", LIBRARY, &[]),
                ("kompoz-av1", "0.3.0", LIBRARY, &[]),
                ("kompoz-camera", "0.4.0", r#"{"kompoz":{"part":"library","core":"0.4"}}"#, &[]),
                ("kompoz-maps", "1.2.0", LIBRARY, &[]),
                ("kompoz-extra", "0.3.5", LIBRARY, &[]),
            ],
        );
        let r = check(&m);
        let _ = std::fs::remove_dir_all(&root);
        assert!(r.notes.is_empty(), "{:?}", r.notes);
        assert!(r.matrix && r.set.is_some());
        let library = |n: &str| r.packages.iter().find(|p| p.name == n).unwrap().library.clone();
        assert_eq!(library("kompoz-media-hls").as_deref(), Some("media-streaming"));
        assert_eq!(library("kompoz-av1"), None);
        assert_eq!(library("kompoz-maps").as_deref(), Some("kompoz-maps"));
        assert_eq!(library("kompoz-runtime"), None);
        let camera = r.problems.iter().find(|p| p.package == "kompoz-camera 0.4.0").unwrap();
        assert!(
            camera.fix.starts_with("use kompoz-camera 0.3.1, the newest one tested with core 0.3.0"),
            "{}",
            camera.fix
        );
        // (declared compatible, never built with the core: the matrix hasn't the pair)
        let untested: Vec<String> = r.untested.iter().map(|u| u.to_string()).collect();
        assert_eq!(untested.len(), 2, "{untested:?}");
        assert!(untested[0].starts_with("kompoz-extra 0.3.5"), "{untested:?}");
        assert_eq!(r.off_the_set, [("kompoz-camera".to_string(), Version::new(0, 4, 0), Version::new(0, 3, 0))]);
        let text = to_text(&r);
        assert!(text.contains("core 0.3.0 (KompozR 0.3.0's tested set)"), "{text}");
        assert!(text.contains("kompoz-media-hls 0.3.0 (media-streaming)") && text.contains("  kompoz-av1 0.3.0\n"));
        assert!(!text.contains("(library)") && !text.contains("(tool)"), "{text}");
    }

    #[test]
    fn a_graph_that_goes_together() {
        let m = metadata(
            "/r",
            &[("kompoz-runtime", "0.3.0", CORE, &[]), ("kompoz-media", "0.3.0", LIBRARY, &[("kompoz-runtime", "0.3")])],
        );
        let r = check(&m);
        assert!(r.is_ok() && r.undeclared.is_empty() && r.untested.is_empty());
        assert!(to_text(&r).contains("go together"));
    }
}
