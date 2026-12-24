//! Whether an app's KompozR packages go together: the core every app has, each library's declared range of cores,
//! its sibling libraries' versions, and KompozR's tested set and compatibility matrix — read from the app's resolved
//! graph (`cargo metadata`), the way `kompoz doctor` reports it and `kompoz add` checks a library before keeping it.
//!
//! ## Whose rule this is
//!
//! KompozR's own: the `compat` module of its API index (`kompoz-api-index`) defines the versioning scheme and reads
//! it, and its `compat::graph` is the check itself — the packages of a graph, the problems of them with what to do
//! in words and as data, the report as text and as JSON, the version of a library that goes with a core
//! ([`Tested::version_for`], what `kompoz add` writes). The tool has no rule of its own and no second copy: the
//! language server's warnings on a Cargo.toml's dependency lines are the same module's, so an editor and `kompoz
//! doctor` say the same thing in the same words. What is here is the tool's own JSON ([`crate::json::Json`], which
//! the rest of the tool reads `cargo metadata` into) handed to it.
//!
//! In short (the module's documentation in KompozR has it all): each KompozR package says in its Cargo.toml
//!
//! ```toml
//! [package.metadata.kompoz]
//! part = "library"     # "core" (a crate of the core, released with it), "library" (an add-on), "tool"
//! core = "0.3.0"       # a library's and a tool's: the cores it works with (Cargo's requirement syntax)
//! ```
//!
//! and the umbrella crate (`kompoz`) ships the tested set ([`SET_FILE`]) and the compatibility matrix
//! ([`MATRIX_FILE`]) beside its manifest. The core's version is that of the core's crates in the graph
//! ([`CORE_CRATE`]'s); `kompoz-runtime`'s `links = "kompozr-core"` ([`CORE_LINKS`]) makes Cargo refuse two cores as
//! it resolves, and an older graph with two is the first problem reported.

use crate::json::Json;
pub use kompoz_api_index::compat::graph::{
    CORE_CRATE, Kind, MATRIX_FILE, Package, Problem, Report, Tested, UMBRELLA, declared, to_json, to_text,
};
pub use kompoz_api_index::compat::{CORE_LINKS, Finding, Matrix, Part, SET_FILE, Set, Version, VersionReq};
use kompoz_api_index::{JsonValue, compat::graph};
use std::path::PathBuf;

/// Parses a version (`0.3.0`).
pub fn version(text: &str) -> Result<Version, String> {
    Version::parse(text)
}

/// Parses a version requirement (`>=0.3, <0.5`, `0.3`).
pub fn requirement(text: &str) -> Result<VersionReq, String> {
    VersionReq::parse(text)
}

/// The tool's JSON as KompozR's reader's (what its check reads `cargo metadata` as).
fn value(json: &Json) -> JsonValue {
    match json {
        Json::Null => JsonValue::Null,
        Json::Bool(b) => JsonValue::Bool(*b),
        Json::Number(n) => JsonValue::Number(n.to_string()),
        Json::String(s) => JsonValue::String(s.clone()),
        Json::Array(items) => JsonValue::Array(items.iter().map(value).collect()),
        Json::Object(members) => JsonValue::Object(members.iter().map(|(k, v)| (k.clone(), value(v))).collect()),
    }
}

/// What the check reads of `cargo metadata`'s JSON: its packages (their names, versions, manifests, sources,
/// `[package.metadata]` and dependencies) — not their targets and features, the bulk of it.
fn graph_of(metadata: &Json) -> JsonValue {
    let packages = metadata
        .get("packages")
        .as_array()
        .iter()
        .map(|p| {
            let kept = ["name", "version", "id", "source", "manifest_path", "metadata", "dependencies"];
            JsonValue::Object(kept.iter().map(|k| (k.to_string(), value(p.get(k)))).collect())
        })
        .collect();
    JsonValue::Object([("packages".to_string(), JsonValue::Array(packages))].into_iter().collect())
}

/// The folder with the tested set and the matrix: the graph's umbrella's (the newest), else — an app depending on
/// KompozR's crates directly — the umbrella's folder beside the core's crate where cargo has it.
pub fn tested_dir(metadata: &Json) -> Option<PathBuf> {
    graph::tested_dir(&graph_of(metadata))
}

/// The tested set and the matrix of the folder [`tested_dir`] finds, each where it is there; what couldn't be read
/// said in `notes`.
pub fn tested(metadata: &Json, notes: &mut Vec<String>) -> Tested {
    graph::tested(&graph_of(metadata), notes)
}

/// How the graph's KompozR packages go together (`cargo metadata`'s JSON: an app's whole graph).
pub fn check(metadata: &Json) -> Report {
    graph::check(&graph_of(metadata))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rule is KompozR's (its own tests are there): here, that the tool's JSON reaches it whole — a package's
    /// metadata, its dependencies' requirements, the umbrella's folder — and its words come back.
    #[test]
    fn the_tools_json_is_checked_by_kompozrs_rule() {
        let root = std::env::temp_dir().join(format!("kompoz-compat-{}", std::process::id()));
        let umbrella = root.join("kompoz-0.3.0");
        std::fs::create_dir_all(&umbrella).unwrap();
        std::fs::write(
            umbrella.join(SET_FILE),
            "kompoz-set 1\nset\t0.3.0\ncore\t0.3.0\ncrate\tkompoz-runtime\t0.3.0\tcore\t-\t-\n\
             crate\tkompoz-camera\t0.3.0\tlibrary\tcamera\t0.3.0\n",
        )
        .unwrap();
        std::fs::write(
            umbrella.join(MATRIX_FILE),
            "kompoz-compat-matrix 1\ntested\tkompoz-camera\t0.3.0\t0.3.0\ntested\tkompoz-camera\t0.3.1\t0.3.0\n\
             tested\tkompoz-camera\t0.4.0\t0.4.0\n",
        )
        .unwrap();
        let r = root.to_string_lossy().replace('\\', "/");
        let package = |name: &str, version: &str, metadata: &str, deps: &str| {
            format!(
                r#"{{"name":"{name}","version":"{version}","manifest_path":"{r}/{name}-{version}/Cargo.toml","metadata":{metadata},"dependencies":[{deps}],"targets":[{{"name":"{name}","kind":["lib"]}}]}}"#
            )
        };
        let core = r#"{"kompoz":{"part":"core"}}"#;
        let metadata = crate::json::parse(&format!(
            r#"{{"packages":[{},{},{},{}],"version":1}}"#,
            package("kompoz", "0.3.0", core, ""),
            package("kompoz-runtime", "0.3.0", core, ""),
            package("kompoz-camera", "0.4.0", r#"{"kompoz":{"part":"library","core":"0.4"}}"#, ""),
            package(
                "kompoz-maps",
                "1.2.0",
                r#"{"kompoz":{"part":"library","core":"0.3"}}"#,
                r#"{"name":"kompoz-camera","req":"^0.4","kind":null}"#
            ),
        ))
        .unwrap();
        assert_eq!(tested_dir(&metadata), Some(umbrella.clone()));
        let report = check(&metadata);
        let _ = std::fs::remove_dir_all(&root);
        assert!(report.notes.is_empty(), "{:?}", report.notes);
        assert_eq!(report.cores, [Version::new(0, 3, 0)]);
        assert!(report.tested.set.is_some() && report.tested.matrix.is_some());
        assert_eq!(report.problems.len(), 1);
        let camera = &report.problems[0];
        assert_eq!(camera.package, "kompoz-camera 0.4.0");
        assert_eq!(camera.what, "works with KompozR's core 0.4, the app's is 0.3.0");
        assert!(
            camera.fix.starts_with("use kompoz-camera 0.3.1, the newest one tested with core 0.3.0"),
            "{}",
            camera.fix
        );
        assert!(matches!(&camera.kind, Kind::OtherCore { newest: Some(v), .. } if *v == Version::new(0, 3, 1)));
        let maps = report.packages.iter().find(|p| p.name == "kompoz-maps").unwrap();
        assert_eq!(maps.wants.len(), 1);
        assert_eq!(maps.library.as_deref(), Some("kompoz-maps"));
        let text = to_text(&report);
        assert!(
            text.contains("core 0.3.0 (KompozR 0.3.0's tested set)") && text.contains("✗ kompoz-camera 0.4.0"),
            "{text}"
        );
        let json = crate::json::parse(&to_json(&report)).unwrap();
        assert_eq!(json.get("ok").as_bool(), Some(false));
        assert_eq!(json.get("matrix").as_bool(), Some(true));
        // (the version `kompoz add` writes for the app's core)
        assert_eq!(report.tested.version_for("kompoz-camera", &Version::new(0, 3, 0)), Some(Version::new(0, 3, 1)));
    }
}
