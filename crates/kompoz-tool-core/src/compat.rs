//! Whether an app's KompozR packages go together: the core every app has, and each library's declared range of
//! cores and of its sibling libraries — read from the packages' own manifests in the app's resolved graph, the way
//! `kompoz doctor` reports it and `kompoz add` checks a library before keeping it.
//!
//! ## The metadata this reads (KompozR's versioning, stage 20 item 2)
//!
//! Each KompozR package (and any third-party library made for KompozR) says in its Cargo.toml:
//!
//! ```toml
//! [package.metadata.kompoz]
//! part = "media"                 # the KompozR library the crate is part of ("core" for the core's crates)
//! core = ">=0.3, <0.5"           # the cores it works with (a cargo version requirement); the core's own crates
//!                                # have none
//!
//! [package.metadata.kompoz.requires]
//! kompoz-video = "0.3"           # sibling packages and the versions it works with, besides its Cargo dependencies
//! ```
//!
//! and the umbrella crate (`kompoz`) carries the tested set (`[package.metadata.kompoz.tested]`: package → the
//! version tested together, Compose's BOM) beside its libraries' table. The keys are [`PART`], [`CORE`], [`REQUIRES`]
//! and [`TESTED`]: KompozR's versioning work defines them; where a package has none of them yet, nothing is
//! claimed of it (the report says "undeclared", never "compatible").
//!
//! The core's version is that of the core's crates in the graph (`kompoz-runtime`'s); two cores in one app is the
//! first problem reported (each library linking its own runtime: Cargo's `links` refuses it at resolution where
//! KompozR's runtime declares one).

use crate::json::Json;
use semver::{Version, VersionReq};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// `[package.metadata.kompoz]`'s key of a package's library.
pub const PART: &str = "part";
/// Its key of the cores it works with.
pub const CORE: &str = "core";
/// Its table of sibling packages' version requirements.
pub const REQUIRES: &str = "requires";
/// The umbrella's table of the tested set.
pub const TESTED: &str = "tested";

/// The crate whose version is the core's.
pub const CORE_CRATE: &str = "kompoz-runtime";

/// Parses a version (`0.3.0`).
pub fn version(text: &str) -> Result<Version, String> {
    Version::parse(text.trim()).map_err(|e| format!("{text}: not a version ({e})"))
}

/// Parses a version requirement (`>=0.3, <0.5`, `0.3`).
pub fn requirement(text: &str) -> Result<VersionReq, String> {
    VersionReq::parse(text.trim()).map_err(|e| format!("{text}: not a version requirement ({e})"))
}

/// What a KompozR package of the graph says of itself.
#[derive(Clone, Debug, PartialEq)]
pub struct Package {
    pub name: String,
    pub version: Version,
    /// Its library (`part`), where it says.
    pub part: Option<String>,
    /// The cores it works with, where it says.
    pub core: Option<VersionReq>,
    /// Its siblings' requirements.
    pub requires: BTreeMap<String, VersionReq>,
    /// Its folder.
    pub dir: std::path::PathBuf,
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
    /// Packages that declare nothing (no `core`): neither compatible nor not.
    pub undeclared: Vec<String>,
    /// The umbrella's tested set, where it has one: package → version.
    pub tested: BTreeMap<String, Version>,
    /// Packages whose version isn't the tested set's (package, version, tested).
    pub off_the_set: Vec<(String, Version, Version)>,
}

impl Report {
    pub fn is_ok(&self) -> bool {
        self.problems.is_empty()
    }
}

/// Whether a package is one of KompozR's (its name `kompoz` or `kompoz-…`), or declares a KompozR part.
fn is_kompozr(p: &Json) -> bool {
    p.get("name").as_str().is_some_and(|n| n == "kompoz" || n.starts_with("kompoz-"))
        || p.get("metadata").get("kompoz").get(PART).as_str().is_some()
        || p.get("metadata").get("kompoz").get(CORE).as_str().is_some()
}

/// The KompozR packages of `cargo metadata`'s JSON (all of its packages: an app's whole graph).
pub fn packages_of(metadata: &Json) -> Vec<Package> {
    let mut out: Vec<Package> = metadata
        .get("packages")
        .as_array()
        .iter()
        .filter(|p| is_kompozr(p))
        .filter_map(|p| {
            let meta = p.get("metadata").get("kompoz");
            let requires = match meta.get(REQUIRES) {
                Json::Object(members) => {
                    members.iter().filter_map(|(k, v)| Some((k.clone(), requirement(v.as_str()?).ok()?))).collect()
                }
                _ => BTreeMap::new(),
            };
            Some(Package {
                name: p.get("name").as_str()?.to_string(),
                version: version(p.get("version").as_str()?).ok()?,
                part: meta.get(PART).as_str().map(String::from),
                core: meta.get(CORE).as_str().and_then(|r| requirement(r).ok()),
                requires,
                dir: Path::new(p.get("manifest_path").as_str()?).parent()?.to_path_buf(),
            })
        })
        .collect();
    out.sort_by(|a, b| (&a.name, &a.version).cmp(&(&b.name, &b.version)));
    out
}

/// The umbrella's tested set (`[package.metadata.kompoz.tested]` of `kompoz`).
pub fn tested_set(metadata: &Json) -> BTreeMap<String, Version> {
    metadata
        .get("packages")
        .as_array()
        .iter()
        .filter(|p| p.get("name").as_str() == Some("kompoz"))
        .flat_map(|p| match p.get("metadata").get("kompoz").get(TESTED) {
            Json::Object(members) => {
                members.iter().filter_map(|(k, v)| Some((k.clone(), version(v.as_str()?).ok()?))).collect()
            }
            _ => Vec::new(),
        })
        .collect()
}

/// How the graph's KompozR packages go together.
pub fn check(metadata: &Json) -> Report {
    let packages = packages_of(metadata);
    let mut report = Report { tested: tested_set(metadata), ..Report::default() };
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
    let core = report.cores.last().cloned();
    let versions: BTreeMap<&str, Vec<&Version>> = packages.iter().fold(BTreeMap::new(), |mut m, p| {
        m.entry(p.name.as_str()).or_default().push(&p.version);
        m
    });
    for p in &packages {
        match (&p.core, &core) {
            (Some(wants), Some(have)) if !wants.matches(have) => report.problems.push(Problem {
                package: format!("{} {}", p.name, p.version),
                what: format!("works with the cores {wants}, the app's is {have}"),
                fix: suggestion(p, wants, have),
            }),
            (None, _) if p.name != CORE_CRATE && p.part.as_deref() != Some("core") => {
                report.undeclared.push(format!("{} {}", p.name, p.version));
            }
            _ => {}
        }
        for (sibling, wants) in &p.requires {
            let Some(have) = versions.get(sibling.as_str()) else { continue };
            if !have.iter().any(|v| wants.matches(v)) {
                let have: Vec<String> = have.iter().map(|v| v.to_string()).collect();
                report.problems.push(Problem {
                    package: format!("{} {}", p.name, p.version),
                    what: format!("wants {sibling} {wants}, the app has {}", have.join(", ")),
                    fix: format!(
                        "`cargo update -p {sibling}` to a version of {wants}, or another {} that works with it",
                        p.name
                    ),
                });
            }
        }
        if let Some(tested) = report.tested.get(&p.name)
            && *tested != p.version
        {
            report.off_the_set.push((p.name.clone(), p.version.clone(), tested.clone()));
        }
    }
    report.undeclared.dedup();
    report.packages = packages;
    report
}

/// What to do about a library that wants other cores than the app's.
fn suggestion(p: &Package, wants: &VersionReq, have: &Version) -> String {
    let newer_core = wants.comparators.iter().any(|c| {
        matches!(c.op, semver::Op::GreaterEq | semver::Op::Greater | semver::Op::Caret | semver::Op::Tilde)
            && Version::new(c.major, c.minor.unwrap_or(0), c.patch.unwrap_or(0)) > *have
    });
    if newer_core {
        format!(
            "it needs a newer core: update KompozR's core (`kompoz` and its libraries: `cargo update -p kompoz`; the \
             other libraries this affects are listed above), or add an older {} that works with {have} (`kompoz add \
             {}@<version>`)",
            p.name, p.name
        )
    } else {
        format!(
            "it is older than the app's core: update it (`cargo update -p {}`; `kompoz add {}` chooses the newest that \
             works with {have}); if none does yet, stay on a core it works with ({wants})",
            p.name, p.name
        )
    }
}

/// The report as text (`kompoz doctor`'s part).
pub fn to_text(r: &Report) -> String {
    let mut t = String::new();
    match r.cores.as_slice() {
        [] => t.push_str("  no KompozR core in the app's graph\n"),
        [one] => t.push_str(&format!("  core {one}\n")),
        many => t.push_str(&format!("  cores {}\n", many.iter().map(|v| v.to_string()).collect::<Vec<_>>().join(", "))),
    }
    let libraries: BTreeSet<String> = r
        .packages
        .iter()
        .filter(|p| p.part.as_deref().is_some_and(|l| l != "core"))
        .map(|p| format!("{} {} ({})", p.name, p.version, p.part.as_deref().unwrap_or("")))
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
    t
}

/// The report as JSON.
pub fn to_json(r: &Report) -> String {
    let q = crate::json::quote;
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
                "{{\"name\":{},\"version\":{},\"part\":{},\"core\":{}}}",
                q(&p.name),
                q(&p.version.to_string()),
                p.part.as_deref().map_or("null".into(), q),
                p.core.as_ref().map_or("null".into(), |c| q(&c.to_string()))
            )
        })
        .collect();
    format!(
        "{{\"cores\":[{}],\"ok\":{},\"packages\":[{}],\"problems\":[{}],\"undeclared\":[{}]}}",
        r.cores.iter().map(|v| q(&v.to_string())).collect::<Vec<_>>().join(","),
        r.is_ok(),
        packages.join(","),
        problems.join(","),
        r.undeclared.iter().map(|u| q(u)).collect::<Vec<_>>().join(",")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn metadata(packages: &[(&str, &str, &str)]) -> Json {
        let items: Vec<String> = packages
            .iter()
            .map(|(name, version, meta)| {
                format!(
                    r#"{{"name":"{name}","version":"{version}","manifest_path":"/r/{name}-{version}/Cargo.toml","metadata":{meta}}}"#
                )
            })
            .collect();
        crate::json::parse(&format!(r#"{{"packages":[{}]}}"#, items.join(","))).unwrap()
    }

    #[test]
    fn a_library_for_another_core_is_a_problem_with_a_fix() {
        let m = metadata(&[
            ("kompoz-runtime", "0.3.2", r#"{"kompoz":{"part":"core"}}"#),
            ("kompoz-media", "0.4.0", r#"{"kompoz":{"part":"media","core":">=0.4, <0.6"}}"#),
            ("kompoz-camera", "0.3.1", r#"{"kompoz":{"part":"camera","core":"0.3"}}"#),
            ("kompoz-maps", "1.0.0", r#"{"kompoz":{"part":"maps"}}"#),
            ("libc", "0.2.1", "null"),
        ]);
        let r = check(&m);
        assert_eq!(r.cores, [Version::new(0, 3, 2)]);
        assert_eq!(r.problems.len(), 1);
        assert_eq!(r.problems[0].package, "kompoz-media 0.4.0");
        assert!(r.problems[0].fix.contains("newer core"), "{}", r.problems[0].fix);
        assert_eq!(r.undeclared, ["kompoz-maps 1.0.0"]);
        assert_eq!(r.packages.len(), 4);
        let text = to_text(&r);
        assert!(text.contains("core 0.3.2") && text.contains("✗ kompoz-media 0.4.0"), "{text}");
        let json = crate::json::parse(&to_json(&r)).unwrap();
        assert_eq!(json.get("ok").as_bool(), Some(false));
    }

    #[test]
    fn an_old_library_and_two_cores_and_siblings() {
        let m = metadata(&[
            ("kompoz-runtime", "0.5.0", "null"),
            ("kompoz-runtime", "0.4.0", "null"),
            (
                "kompoz-webview",
                "0.3.0",
                r#"{"kompoz":{"part":"webview","core":"<0.4","requires":{"kompoz-video":"0.4"}}}"#,
            ),
            ("kompoz-video", "0.3.0", r#"{"kompoz":{"part":"video","core":">=0.3"}}"#),
            ("kompoz", "0.5.0", r#"{"kompoz":{"tested":{"kompoz-video":"0.5.0"}}}"#),
        ]);
        let r = check(&m);
        assert_eq!(r.cores.len(), 2);
        let what: Vec<&str> = r.problems.iter().map(|p| p.what.as_str()).collect();
        assert!(what[0].starts_with("two or more cores"));
        assert!(what.iter().any(|w| w.starts_with("works with the cores <0.4")));
        assert!(what.iter().any(|w| w.starts_with("wants kompoz-video ^0.4")), "{what:?}");
        assert!(r.problems.iter().any(|p| p.fix.contains("older than the app's core")));
        assert_eq!(r.off_the_set, [("kompoz-video".to_string(), Version::new(0, 3, 0), Version::new(0, 5, 0))]);
    }

    #[test]
    fn a_graph_that_goes_together() {
        let m = metadata(&[
            ("kompoz-runtime", "0.3.0", r#"{"kompoz":{"part":"core"}}"#),
            ("kompoz-media", "0.3.0", r#"{"kompoz":{"part":"media","core":"0.3"}}"#),
        ]);
        let r = check(&m);
        assert!(r.is_ok() && r.undeclared.is_empty());
        assert!(to_text(&r).contains("go together"));
    }
}
