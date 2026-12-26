//! `kompoz add <library>… ` and `kompoz remove <library>…`: a KompozR library added to an app, or taken away, in one
//! step — its Cargo.toml, its Android side and its non-Rust parts together:
//!
//! ```text
//! kompoz add <library | feature | crate[@version]>… [-p <package> | --manifest-path <Cargo.toml>] [--target <triple>]…
//!            [--repository <url or dir>] [--no-fetch] [--yes] [--dry-run] [--force] [--json]
//! kompoz remove <library | feature | crate>… [-p <package> | --manifest-path <Cargo.toml>] [--dry-run] [--json]
//! ```
//!
//! - Cargo.toml: a library of KompozR's is the umbrella's feature (`media`, `camera`, a sub-feature such as
//!   `media-codecs-av1` or `icons-outlined`): added to `kompoz`'s `features` (its comments and layout kept), the
//!   umbrella then depending on the library's crates in the versions it was tested with. An app depending on
//!   KompozR's crates without the umbrella gets the library's crates as dependencies, from where its other KompozR
//!   crates come (the same checkout's path, the same Git repository and revision, crates.io's version of its core).
//!   Anything else is a third-party crate, added by `cargo add` (cargo chooses its version), then checked.
//! - Compatibility: the graph cargo resolves after the change is checked (kompoz-api-index's `compat::graph`); a library that doesn't go with
//!   the app's core is taken back out, and what to do is said (the newest version that works with the core, or the
//!   core to update to and which other libraries that affects) — `--force` keeps it anyway.
//! - Android: the library's Gradle module and its permissions come with its crate (the app's Gradle settings take
//!   the modules from the app's graph: linked.rs); what changed is said, and an app's own Android project whose
//!   settings don't follow the graph (made before stage 20) is told to. A permission the app's own manifest declares
//!   that only a removed library needed is pointed out.
//! - Non-Rust parts: the prebuilt packages the library needs on the host and the `--target`s (repository.rs:
//!   GStreamer for `media` on Linux, WPE WebKit for `webview`, libmpv, Windows' software Vulkan) that the system
//!   doesn't have are fetched and installed (said first; asked unless `--yes`; `--no-fetch` leaves them to `kompoz
//!   packages install`). `remove` leaves the store as it is (another app may use them) and says what nothing of the
//!   app needs any longer.
//! - The web's JavaScript and the desktop packages' system dependencies follow the graph by themselves.
//!
//! `--dry-run` says what would change and changes nothing; `--json` says it as JSON (the editors' plugins).

use crate::project::AppCrate;
use kompoz_api_index::compat::Version;
use kompoz_api_index::compat::graph::{self, Tested};
use kompoz_api_index::json::Json;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use toml_edit::{Array, DocumentMut, InlineTable, Item, Value};

const USAGE: &str = "usage: kompoz add <library | feature | crate[@version]>… [-p <package> | --manifest-path \
                     <Cargo.toml>] [--target <triple>]… [--repository <url or dir>] [--no-fetch] [--yes] [--dry-run] \
                     [--force] [--json] | kompoz remove <library | feature | crate>… [-p <package> | --manifest-path \
                     <Cargo.toml>] [--dry-run] [--json]";

/// What `add` or `remove` is asked.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Options {
    pub names: Vec<String>,
    pub package: Option<String>,
    pub manifest: Option<PathBuf>,
    pub targets: Vec<String>,
    pub repository: Option<String>,
    pub fetch: bool,
    pub yes: bool,
    pub dry_run: bool,
    pub force: bool,
    pub json: bool,
}

pub fn parse_options(args: &[&str]) -> Result<Options, String> {
    let mut o = Options { fetch: true, ..Options::default() };
    let mut it = args.iter();
    while let Some(&arg) = it.next() {
        let mut value =
            || it.next().map(|v| v.to_string()).ok_or_else(|| format!("{arg}: a value is missing\n{USAGE}"));
        match arg {
            "-p" | "--package" => o.package = Some(value()?),
            "--manifest-path" => o.manifest = Some(PathBuf::from(value()?)),
            "--target" => o.targets.push(value()?),
            "--repository" => o.repository = Some(value()?),
            "--no-fetch" => o.fetch = false,
            "--yes" | "-y" => o.yes = true,
            "--dry-run" => o.dry_run = true,
            "--force" => o.force = true,
            "--json" => o.json = true,
            a if a.starts_with('-') => return Err(format!("{a}?\n{USAGE}")),
            a => o.names.push(a.to_string()),
        }
    }
    if o.names.is_empty() {
        return Err(USAGE.into());
    }
    Ok(o)
}

/// What a name given to `add`/`remove` is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wanted {
    /// A feature of the umbrella (a library's, or a sub-feature).
    Feature(String),
    /// KompozR crates (a library's, for an app without the umbrella), with the library's name.
    Crates { library: String, crates: Vec<String> },
    /// A third-party crate (`name` or `name@version`).
    ThirdParty { name: String, version: Option<String> },
}

/// What the app's KompozR is: its umbrella's features (each with what it enables), its libraries' table, and how it
/// depends on KompozR.
#[derive(Clone, Debug, Default)]
pub struct Framework {
    pub features: BTreeMap<String, Vec<String>>,
    pub table: crate::libraries::Table,
    /// The app depends on the umbrella (`kompoz`).
    pub umbrella: bool,
    /// The source keys its KompozR crates are written with (the umbrella's, else its core crate's), as a table's.
    pub source: Option<InlineTable>,
    /// The core's version in its graph.
    pub core_version: Option<String>,
    /// KompozR's tested set and compatibility matrix, as far as the app's KompozR has them.
    pub tested: Tested,
}

impl Framework {
    /// The version of KompozR's `krate` that goes with the app's core: the newest the compatibility matrix has
    /// tested with it, else the tested set's where the set is of that core.
    pub fn tested_version(&self, krate: &str) -> Option<Version> {
        self.tested.version_for(krate, &Version::parse(self.core_version.as_deref()?).ok()?)
    }

    /// What `name` is for this app.
    pub fn resolve(&self, name: &str) -> Result<Wanted, String> {
        let (bare, version) = match name.split_once('@') {
            Some((n, v)) => (n, Some(v.to_string())),
            None => (name, None),
        };
        // (a library by its crate's name: the library's feature where the app has the umbrella)
        let library_of_crate = self.table.library_of(bare);
        let library = self.table.by_name(bare).or(library_of_crate);
        if self.umbrella {
            if version.is_none() && self.features.contains_key(bare) && bare != "default" {
                return Ok(Wanted::Feature(bare.to_string()));
            }
            if let Some(feature) = library.and_then(|l| l.feature.clone()) {
                return Ok(Wanted::Feature(feature));
            }
        } else if let Some(l) = library {
            if l.feature.is_none() {
                return Err(format!("{bare}: part of KompozR's core, which every app has"));
            }
            return Ok(Wanted::Crates {
                library: l.name.clone(),
                crates: l.crates.iter().map(|c| c.replace('_', "-")).collect(),
            });
        }
        if bare == "kompoz" || bare == "default" {
            return Err(format!("{bare}: the core, which every app has"));
        }
        if !bare.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            return Err(format!("{bare}: not a library's, a feature's or a crate's name"));
        }
        Ok(Wanted::ThirdParty { name: bare.to_string(), version })
    }

    /// The features that turn `feature` on (itself among them), of the umbrella's.
    pub fn enablers_of(&self, feature: &str) -> BTreeSet<String> {
        self.features.keys().filter(|f| closure(&self.features, f).contains(feature)).cloned().collect()
    }

    /// The library a feature is (or is a sub-feature of: the first library feature it turns on).
    pub fn library_of_feature(&self, feature: &str) -> Option<String> {
        let on = closure(&self.features, feature);
        self.table
            .libraries
            .iter()
            .find(|l| l.feature.as_deref() == Some(feature))
            .or_else(|| {
                self.table.libraries.iter().find(|l| l.feature.as_ref().is_some_and(|f| on.contains(f.as_str())))
            })
            .map(|l| l.name.clone())
    }
}

/// The features `feature` turns on: itself and those it enables (not a dependency's: `dep:…`, `crate/feature`).
fn closure<'a>(map: &'a BTreeMap<String, Vec<String>>, feature: &str) -> BTreeSet<&'a str> {
    let mut out = BTreeSet::new();
    let mut todo = vec![feature.to_string()];
    while let Some(f) = todo.pop() {
        let Some((key, implied)) = map.get_key_value(&f) else { continue };
        if out.insert(key.as_str()) {
            todo.extend(implied.iter().filter(|i| !i.contains(':') && !i.contains('/')).cloned());
        }
    }
    out
}

/// The app's KompozR, from its manifest and `cargo metadata`.
pub fn framework_of(manifest_text: &str, metadata: &Json) -> Result<Framework, String> {
    let doc: DocumentMut = manifest_text.parse().map_err(|e| format!("Cargo.toml: {e}"))?;
    let deps = doc.get("dependencies").and_then(Item::as_table_like);
    let umbrella = deps.is_some_and(|d| d.contains_key("kompoz"));
    let source_of = |name: &str| -> Option<InlineTable> {
        let item = deps?.get(name)?;
        let mut t = InlineTable::new();
        match item {
            Item::Value(Value::String(v)) => {
                t.insert("version", Value::from(v.value().as_str()));
            }
            other => {
                let table = other.as_table_like()?;
                for key in ["path", "git", "tag", "branch", "rev", "version", "registry", "workspace"] {
                    if let Some(v) = table.get(key).and_then(Item::as_value) {
                        t.insert(key, v.clone());
                    }
                }
            }
        }
        Some(t)
    };
    let source = source_of("kompoz").or_else(|| source_of("kompoz-platform")).or_else(|| source_of("kompoz-runtime"));
    let packages = metadata.get("packages").as_array();
    let newest = |name: &str| {
        packages
            .iter()
            .filter(|p| p.get("name").as_str() == Some(name))
            .filter_map(|p| Some((Version::parse(p.get("version").as_str()?).ok()?, p)))
            .max_by(|a, b| a.0.cmp(&b.0))
            .map(|(_, p)| p)
    };
    // (what can't be read of them is `kompoz doctor`'s to say)
    let tested = graph::tested(metadata, &mut Vec::new());
    let features = match newest("kompoz").map(|p| p.get("features")) {
        Some(Json::Object(members)) => members.iter().map(|(k, v)| (k.clone(), v.strings())).collect(),
        _ => BTreeMap::new(),
    };
    Ok(Framework {
        features,
        table: crate::linked::umbrella_table(metadata)?,
        umbrella,
        source,
        core_version: newest(graph::CORE_CRATE).and_then(|p| p.get("version").as_str().map(String::from)),
        tested,
    })
}

/// A change to the manifest: `features` added to (or removed from) the umbrella's, crates added (with their source
/// table) or removed.
#[derive(Clone, Debug, Default)]
pub struct Edit {
    pub add_features: Vec<String>,
    pub remove_features: Vec<String>,
    pub add_crates: Vec<(String, InlineTable)>,
    pub remove_crates: Vec<String>,
}

impl Edit {
    pub fn is_empty(&self) -> bool {
        self.add_features.is_empty()
            && self.remove_features.is_empty()
            && self.add_crates.is_empty()
            && self.remove_crates.is_empty()
    }
}

/// `text` (a Cargo.toml) with `edit` made; its comments and layout kept.
pub fn apply(text: &str, edit: &Edit) -> Result<String, String> {
    let mut doc: DocumentMut = text.parse().map_err(|e| format!("Cargo.toml: {e}"))?;
    let deps = doc
        .entry("dependencies")
        .or_insert_with(toml_edit::table)
        .as_table_like_mut()
        .ok_or("Cargo.toml: [dependencies] isn't a table")?;
    if !edit.add_features.is_empty() || !edit.remove_features.is_empty() {
        let kompoz = deps.get_mut("kompoz").ok_or("Cargo.toml: no `kompoz` dependency")?;
        // (a version alone becomes a table, to hold the features)
        if let Item::Value(Value::String(v)) = kompoz {
            let mut t = InlineTable::new();
            t.insert("version", Value::from(v.value().as_str()));
            *kompoz = Item::Value(Value::InlineTable(t));
        }
        let table = kompoz.as_table_like_mut().ok_or("Cargo.toml: `kompoz` isn't a table")?;
        if table.get("features").is_none() {
            table.insert("features", Item::Value(Value::Array(Array::new())));
        }
        let features = table
            .get_mut("features")
            .and_then(Item::as_array_mut)
            .ok_or("Cargo.toml: kompoz's features isn't a list")?;
        features.retain(|v| !v.as_str().is_some_and(|f| edit.remove_features.iter().any(|r| r == f)));
        for f in &edit.add_features {
            if !features.iter().any(|v| v.as_str() == Some(f.as_str())) {
                features.push(f.as_str());
            }
        }
        if features.is_empty() {
            table.remove("features");
        }
        if let Some(inline) = kompoz.as_inline_table_mut() {
            inline.fmt();
        }
    }
    for name in &edit.remove_crates {
        deps.remove(name);
    }
    for (name, source) in &edit.add_crates {
        if !deps.contains_key(name) {
            deps.insert(name, Item::Value(Value::InlineTable(source.clone())));
        }
    }
    Ok(doc.to_string())
}

/// The source table a library's crate is written with, from the app's other KompozR crates' (`kompoz` → `name`): a
/// path is the same checkout's crate folder (`../kompoz-platform` beside → `../kompoz-media`, found in `crates/libs`
/// or `crates/core`), a Git source the same repository and revision, a version the newest the compatibility matrix
/// has tested with the app's core (else the tested set's, else the app's other KompozR crates' requirement).
pub fn source_for(framework: &Framework, krate: &str, app_dir: &Path) -> Result<InlineTable, String> {
    let base = framework.source.clone().ok_or("the app has no KompozR dependency to take the library's source from")?;
    let mut t = InlineTable::new();
    if let Some(path) = base.get("path").and_then(Value::as_str) {
        let dir = app_dir.join(path);
        let checkout =
            crate::framework::checkout_of(&dir).ok_or_else(|| format!("{path}: not in a KompozR checkout"))?;
        let target = crate::framework::crate_dir(&checkout, krate)
            .ok_or_else(|| format!("{krate}: not in {}", checkout.display()))?;
        let relative = if Path::new(path).is_absolute() {
            target
        } else {
            crate::framework::relative(&target, &crate::project::canonical(app_dir)?)
        };
        t.insert("path", Value::from(relative.to_string_lossy().replace('\\', "/")));
    } else if base.contains_key("git") {
        for key in ["git", "tag", "branch", "rev"] {
            if let Some(v) = base.get(key) {
                t.insert(key, v.clone());
            }
        }
    } else if base.contains_key("workspace") {
        return Err(format!(
            "the app takes KompozR from its workspace's dependencies: add {krate} to [workspace.dependencies] too"
        ));
    } else {
        let version = framework
            .tested_version(krate)
            .map(|v| v.to_string())
            .or_else(|| base.get("version").and_then(Value::as_str).map(String::from))
            .or_else(|| framework.core_version.as_deref().map(crate::framework::minor_requirement))
            .ok_or("no version of KompozR's to give the library")?;
        t.insert("version", Value::from(version));
    }
    Ok(t)
}

/// What `add`/`remove` did (or would do).
#[derive(Clone, Debug, Default)]
pub struct Outcome {
    pub edit: Edit,
    pub third_party: Vec<String>,
    pub android_modules_added: Vec<String>,
    pub android_modules_removed: Vec<String>,
    pub permissions_added: Vec<String>,
    pub permissions_removed: Vec<String>,
    /// The app's own manifest's permissions only a removed library needed.
    pub own_permissions_left: Vec<String>,
    pub web_modules: Vec<String>,
    /// Prebuilt packages installed (name, target), or to install.
    pub packages: Vec<(String, String)>,
    /// Prebuilt packages nothing of the app needs any longer.
    pub packages_unneeded: Vec<(String, String)>,
    pub notes: Vec<String>,
    pub compat: Option<graph::Report>,
    pub applied: bool,
}

impl Outcome {
    pub fn to_text(&self) -> String {
        let mut t = String::new();
        let e = &self.edit;
        let verb = if self.applied { "" } else { "(would be) " };
        for f in &e.add_features {
            t.push_str(&format!("{verb}added: kompoz's feature `{f}`\n"));
        }
        for f in &e.remove_features {
            t.push_str(&format!("{verb}removed: kompoz's feature `{f}`\n"));
        }
        for (c, _) in &e.add_crates {
            t.push_str(&format!("{verb}added: {c}\n"));
        }
        for c in &e.remove_crates {
            t.push_str(&format!("{verb}removed: {c}\n"));
        }
        for c in &self.third_party {
            t.push_str(&format!("{verb}added by cargo add: {c}\n"));
        }
        for m in &self.android_modules_added {
            t.push_str(&format!("Android: module {m} included\n"));
        }
        for m in &self.android_modules_removed {
            t.push_str(&format!("Android: module {m} left out\n"));
        }
        for p in &self.permissions_added {
            t.push_str(&format!("Android: permission {p} (its module's)\n"));
        }
        for p in &self.permissions_removed {
            t.push_str(&format!("Android: permission {p} gone with its module\n"));
        }
        for p in &self.own_permissions_left {
            t.push_str(&format!(
                "Android: the app's own AndroidManifest.xml still asks for {p}, which only the removed library needed\n"
            ));
        }
        for m in &self.web_modules {
            t.push_str(&format!("web: its JavaScript {m} is put beside the page\n"));
        }
        for (p, target) in &self.packages {
            t.push_str(&format!("{verb}prebuilt: {p} for {target}\n"));
        }
        for (p, target) in &self.packages_unneeded {
            t.push_str(&format!("prebuilt: {p} ({target}) isn't needed by this app any longer (`kompoz packages remove {p} --target {target}`)\n"));
        }
        for n in &self.notes {
            t.push_str(&format!("{n}\n"));
        }
        if let Some(c) = &self.compat
            && !c.is_ok()
        {
            t.push_str(&graph::to_text(c));
        }
        t
    }

    pub fn to_json(&self) -> String {
        let q = kompoz_api_index::json::quote;
        let list = |v: &[String]| format!("[{}]", v.iter().map(|s| q(s)).collect::<Vec<_>>().join(","));
        let pairs = |v: &[(String, String)]| {
            format!(
                "[{}]",
                v.iter()
                    .map(|(a, b)| format!("{{\"name\":{},\"target\":{}}}", q(a), q(b)))
                    .collect::<Vec<_>>()
                    .join(",")
            )
        };
        let crates: Vec<String> = self.edit.add_crates.iter().map(|(c, _)| c.clone()).collect();
        format!(
            "{{\"applied\":{},\"addFeatures\":{},\"removeFeatures\":{},\"addCrates\":{},\"removeCrates\":{},\
             \"thirdParty\":{},\"androidModulesAdded\":{},\"androidModulesRemoved\":{},\"permissionsAdded\":{},\
             \"permissionsRemoved\":{},\"ownPermissionsLeft\":{},\"webModules\":{},\"packages\":{},\"packagesUnneeded\":{},\
             \"notes\":{},\"compat\":{}}}",
            self.applied,
            list(&self.edit.add_features),
            list(&self.edit.remove_features),
            list(&crates),
            list(&self.edit.remove_crates),
            list(&self.third_party),
            list(&self.android_modules_added),
            list(&self.android_modules_removed),
            list(&self.permissions_added),
            list(&self.permissions_removed),
            list(&self.own_permissions_left),
            list(&self.web_modules),
            pairs(&self.packages),
            pairs(&self.packages_unneeded),
            list(&self.notes),
            self.compat.as_ref().map_or("null".into(), graph::to_json)
        )
    }
}

fn metadata_of(app: &AppCrate, manifest: &Path) -> Result<Json, String> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = crate::windows_dist::cargo_for(&cargo, &app.workspace, Some(manifest), "metadata")
        .args(["--format-version", "1"])
        .output()
        .map_err(|e| format!("cargo metadata: {e}"))?;
    if !output.status.success() {
        return Err(format!("cargo metadata: {}", String::from_utf8_lossy(&output.stderr).trim()));
    }
    kompoz_api_index::json::parse(&String::from_utf8_lossy(&output.stdout))
}

/// The app's Android modules and their permissions (by project path), and its web modules.
fn platform_parts(
    app: &AppCrate,
    manifest: &Path,
) -> Result<(BTreeSet<String>, BTreeSet<String>, BTreeSet<String>), String> {
    let android = crate::linked::linked(&app.workspace, Some(manifest), &app.package, crate::linked::ANDROID_TARGET)?;
    let modules = crate::linked::android_modules(&android);
    let permissions = crate::linked::module_permissions(&modules)?;
    let web = crate::linked::linked(&app.workspace, Some(manifest), &app.package, crate::linked::WEB_TARGET)?;
    let web_modules = web.crates.iter().filter(|c| c.web_module.is_some()).map(|c| format!("{}.js", c.name)).collect();
    Ok((modules.into_iter().map(|m| m.project).collect(), permissions, web_modules))
}

/// The prebuilt packages the app's crates need on each of `targets` (their manifests' own, prebuilt.rs; libmpv the
/// build the app's manifest chooses: `mpv.decoders_left_out`).
fn prebuilt_of(app: &AppCrate, manifest: &Path, targets: &[String]) -> Result<Vec<BTreeSet<String>>, String> {
    targets
        .iter()
        .map(|target| {
            let (linked, own) = crate::linked::linked_app(&app.workspace, Some(manifest), &app.package, target)?;
            Ok(crate::prebuilt::needed_by_app(&linked, target, &own.mpv_decoders_left_out)?.into_iter().collect())
        })
        .collect()
}

/// The prebuilt packages to install (needed now, not before, not installed: `installed`) and those no longer needed
/// (needed before, not now, installed).
fn prebuilt_change(
    before: &BTreeSet<String>,
    now: &BTreeSet<String>,
    installed: impl Fn(&str) -> Option<PathBuf>,
) -> (Vec<String>, Vec<String>) {
    let wanted = now.difference(before).filter(|n| installed(n).is_none()).cloned().collect();
    let unneeded = before.difference(now).filter(|n| installed(n).is_some()).cloned().collect();
    (wanted, unneeded)
}

/// The targets whose prebuilt packages matter: the host's and those asked.
fn targets_of(o: &Options) -> Vec<String> {
    let mut t = vec![crate::licenses::host_target()];
    for x in &o.targets {
        if !t.contains(x) {
            t.push(x.clone());
        }
    }
    t
}

/// `kompoz add` (`adding`) or `kompoz remove`, run in `cwd`.
pub fn add_or_remove(cwd: &Path, o: &Options, adding: bool) -> Result<Outcome, String> {
    let app = AppCrate::find(o.package.as_deref(), o.manifest.as_deref(), cwd)?;
    let manifest = app.dir.join("Cargo.toml");
    let before_text = std::fs::read_to_string(&manifest).map_err(|e| format!("{}: {e}", manifest.display()))?;
    let metadata = metadata_of(&app, &manifest)?;
    let framework = framework_of(&before_text, &metadata)?;
    let doc: DocumentMut = before_text.parse().map_err(|e| format!("Cargo.toml: {e}"))?;
    let has_dep =
        |name: &str| doc.get("dependencies").and_then(Item::as_table_like).is_some_and(|d| d.contains_key(name));
    let enabled: Vec<String> = doc
        .get("dependencies")
        .and_then(|d| d.get("kompoz"))
        .and_then(|k| k.get("features"))
        .and_then(Item::as_array)
        .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())
        .unwrap_or_default();
    let (modules_before, permissions_before, _) = platform_parts(&app, &manifest)?;
    let targets = targets_of(o);
    let prebuilt_before = prebuilt_of(&app, &manifest, &targets)?;
    let mut outcome = Outcome::default();
    let mut third_party = Vec::new();
    for name in &o.names {
        match framework.resolve(name)? {
            Wanted::Feature(f) if adding => {
                if enabled.contains(&f) {
                    outcome.notes.push(format!("`{f}` is already enabled"));
                } else {
                    outcome.edit.add_features.push(f);
                }
            }
            Wanted::Feature(f) => {
                // (every enabled feature that turns it on goes too, or it stays on)
                let enablers = framework.enablers_of(&f);
                let going: Vec<String> = enabled.iter().filter(|e| enablers.contains(*e)).cloned().collect();
                if going.is_empty() {
                    let library = framework.library_of_feature(&f).unwrap_or(f.clone());
                    outcome.notes.push(format!(
                        "`{f}` isn't enabled in kompoz's features (the app's `{library}` comes another way, if at all)"
                    ));
                }
                for g in going {
                    if g != f {
                        outcome.notes.push(format!("`{g}` turns `{f}` on: removed too"));
                    }
                    outcome.edit.remove_features.push(g);
                }
            }
            Wanted::Crates { library, crates } => {
                for c in crates {
                    match (adding, has_dep(&c)) {
                        (true, false) => {
                            outcome.edit.add_crates.push((c.clone(), source_for(&framework, &c, &app.dir)?))
                        }
                        (false, true) => outcome.edit.remove_crates.push(c),
                        (true, true) => outcome.notes.push(format!("{c} ({library}) is already a dependency")),
                        (false, false) => {}
                    }
                }
            }
            Wanted::ThirdParty { name, version } => {
                if adding {
                    // (a KompozR package the matrix knows: the version of it tested with the app's core)
                    third_party.push(
                        match version.or_else(|| framework.tested_version(&name).map(|v| v.to_string())) {
                            Some(v) => format!("{name}@{v}"),
                            None => name,
                        },
                    );
                } else if has_dep(&name) {
                    outcome.edit.remove_crates.push(name);
                } else {
                    return Err(format!("{name}: not a dependency of {}", app.package));
                }
            }
        }
    }
    outcome.third_party = third_party.clone();
    if o.dry_run {
        return Ok(outcome);
    }
    // The change made, then the graph cargo resolves checked; taken back on a problem it brings.
    let after_text = apply(&before_text, &outcome.edit)?;
    if after_text != before_text {
        std::fs::write(&manifest, &after_text).map_err(|e| format!("{}: {e}", manifest.display()))?;
    }
    for krate in &third_party {
        let status = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
            .current_dir(&app.dir)
            .args(["add", krate, "--manifest-path"])
            .arg(&manifest)
            .status()
            .map_err(|e| format!("cargo add: {e}"))?;
        if !status.success() {
            let _ = std::fs::write(&manifest, &before_text);
            return Err(format!("cargo add {krate}: {status} (Cargo.toml as it was)"));
        }
    }
    let checked = metadata_of(&app, &manifest).map(|m| graph::check(&m));
    let before = graph::check(&metadata);
    match checked {
        Err(why) => {
            std::fs::write(&manifest, &before_text).map_err(|e| format!("{}: {e}", manifest.display()))?;
            return Err(format!("cargo can't resolve the app with it: {why}\n(Cargo.toml as it was)"));
        }
        Ok(report) => {
            let new_problems: Vec<&graph::Problem> =
                report.problems.iter().filter(|p| !before.problems.contains(p)).collect();
            if adding && !new_problems.is_empty() && !o.force {
                std::fs::write(&manifest, &before_text).map_err(|e| format!("{}: {e}", manifest.display()))?;
                let said: Vec<String> =
                    new_problems.iter().map(|p| format!("  {}: {}\n    → {}", p.package, p.what, p.fix)).collect();
                return Err(format!(
                    "it doesn't go with the app's KompozR; Cargo.toml as it was (--force keeps it anyway):\n{}",
                    said.join("\n")
                ));
            }
            outcome.compat = Some(report);
        }
    }
    outcome.applied = true;
    // What came and went with it.
    let (modules, permissions, web_modules) = platform_parts(&app, &manifest)?;
    outcome.android_modules_added = modules.difference(&modules_before).cloned().collect();
    outcome.android_modules_removed = modules_before.difference(&modules).cloned().collect();
    outcome.permissions_added = permissions.difference(&permissions_before).cloned().collect();
    outcome.permissions_removed = permissions_before.difference(&permissions).cloned().collect();
    outcome.web_modules = if adding { web_modules.into_iter().collect() } else { Vec::new() };
    if let Some(project) = app.own_android_project() {
        let settings = std::fs::read_to_string(project.join("settings.gradle.kts")).unwrap_or_default();
        if !settings.contains("kompozrModules") {
            outcome.notes.push(format!(
                "Android: {} doesn't take KompozR's modules from the app's graph (made before KompozR 0.3): its \
                 module list is yours to edit, or make it anew with `kompoz new --android` and copy your changes",
                project.join("settings.gradle.kts").display()
            ));
        }
        let own = std::fs::read_to_string(project.join("app/src/main/AndroidManifest.xml")).unwrap_or_default();
        let own = crate::linked::manifest_permissions(&own);
        outcome.own_permissions_left =
            outcome.permissions_removed.iter().filter(|p| own.contains(*p)).cloned().collect();
    }
    // The prebuilt packages: those the crates added need, those no crate needs any more.
    let prebuilt = prebuilt_of(&app, &manifest, &targets)?;
    for ((target, before), now) in targets.into_iter().zip(&prebuilt_before).zip(&prebuilt) {
        let (wanted, unneeded) = prebuilt_change(before, now, |name| crate::repository::installed_path(name, &target));
        outcome.packages_unneeded.extend(unneeded.into_iter().map(|name| (name, target.clone())));
        if wanted.is_empty() {
            continue;
        }
        outcome.packages.extend(wanted.iter().map(|w| (w.clone(), target.clone())));
        if !o.fetch {
            outcome.notes.push(format!(
                "prebuilt parts not fetched (--no-fetch): `kompoz packages install {} --target {target}`",
                wanted.join(" ")
            ));
            continue;
        }
        let repo = crate::repository::Repository::chosen(o.repository.as_deref());
        let fetched = repo.index().and_then(|index| {
            println!("add: {} for {target} from {}", wanted.join(", "), repo.describe());
            if !o.yes && !crate::doctor::confirm("fetch and install them?")? {
                return Err("not fetched".into());
            }
            crate::repository::install(
                &repo,
                &index,
                &wanted,
                &target,
                &crate::repository::store(),
                &crate::package::cache_dir(),
            )
        });
        if let Err(why) = fetched {
            outcome.notes.push(format!(
                "prebuilt parts for {target} not installed ({why}): the system's own are used where it has them; \
                 `kompoz packages install {} --target {target}` later",
                wanted.join(" ")
            ));
        }
    }
    Ok(outcome)
}

pub fn run(cwd: &Path, args: &[&str], adding: bool) -> Result<(), String> {
    let o = parse_options(args)?;
    let outcome = add_or_remove(cwd, &o, adding)?;
    if o.json {
        println!("{}", outcome.to_json());
    } else {
        print!("{}", outcome.to_text());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_prebuilt_packages_follow_what_the_crates_need() {
        let set = |n: &[&str]| -> BTreeSet<String> { n.iter().map(|s| s.to_string()).collect() };
        let installed = |n: &str| (n == "gstreamer-core" || n == "wpewebkit").then(|| PathBuf::from(n));
        // (media added beside webview: its packages but those installed; webview's taken away: its own, installed)
        let (wanted, unneeded) = prebuilt_change(
            &set(&["wpewebkit"]),
            &set(&["gstreamer-core", "gstreamer-base", "gstreamer-good"]),
            installed,
        );
        assert_eq!(wanted, ["gstreamer-base", "gstreamer-good"]);
        assert_eq!(unneeded, ["wpewebkit"]);
        assert_eq!(prebuilt_change(&set(&["libmpv"]), &set(&["libmpv"]), installed), (vec![], vec![]));
    }

    const MANIFEST: &str = r#"[package]
name = "my-app"
version = "0.1.0"
edition = "2024"

[dependencies]
# KompozR: the core and Material 3.
kompoz = { path = "../KompozR/crates/core/kompoz", features = ["material3"] }  # the umbrella
serde = "1"

[build-dependencies]
kompoz-platform = { path = "../KompozR/crates/core/kompoz-platform", default-features = false }
"#;

    fn framework() -> Framework {
        let mut features = BTreeMap::new();
        for (k, v) in [
            ("default", vec![]),
            ("material3", vec!["dep:kompoz-material3"]),
            ("media", vec!["dep:kompoz-media", "video"]),
            ("video", vec!["dep:kompoz-video"]),
            ("media-codecs-av1", vec!["media", "kompoz-media/av1"]),
            ("camera", vec!["dep:kompoz-camera"]),
            ("full", vec!["material3", "media", "camera"]),
        ] {
            features.insert(k.to_string(), v.into_iter().map(String::from).collect());
        }
        Framework {
            features,
            table: crate::libraries::Table::parse(
                "library core - kompoz kompoz_runtime kompoz_platform\nlibrary material3 material3 kompoz_material3\n\
                 library media media kompoz_media\nlibrary video video kompoz_video\nlibrary camera camera kompoz_camera\n",
                "libraries.txt",
                crate::libraries::Mode::Reader,
            )
            .unwrap(),
            umbrella: true,
            source: None,
            core_version: Some("0.3.0".into()),
            tested: Tested::default(),
        }
    }

    #[test]
    fn names_are_features_crates_or_third_party() {
        let f = framework();
        assert_eq!(f.resolve("media").unwrap(), Wanted::Feature("media".into()));
        assert_eq!(f.resolve("kompoz-camera").unwrap(), Wanted::Feature("camera".into()));
        assert_eq!(f.resolve("media-codecs-av1").unwrap(), Wanted::Feature("media-codecs-av1".into()));
        assert_eq!(
            f.resolve("kompoz-maps@1.2").unwrap(),
            Wanted::ThirdParty { name: "kompoz-maps".into(), version: Some("1.2".into()) }
        );
        assert!(f.resolve("kompoz").is_err() && f.resolve("default").is_err() && f.resolve("a b").is_err());
        let direct = Framework { umbrella: false, ..framework() };
        assert_eq!(
            direct.resolve("media").unwrap(),
            Wanted::Crates { library: "media".into(), crates: vec!["kompoz-media".into()] }
        );
        assert!(direct.resolve("core").is_err());
        assert_eq!(
            f.enablers_of("media"),
            BTreeSet::from(["full".to_string(), "media".into(), "media-codecs-av1".into()])
        );
        assert_eq!(f.library_of_feature("media-codecs-av1").as_deref(), Some("media"));
    }

    #[test]
    fn the_manifest_is_edited_keeping_its_comments() {
        let added =
            apply(MANIFEST, &Edit { add_features: vec!["media".into(), "material3".into()], ..Edit::default() })
                .unwrap();
        assert!(added.contains(r#"features = ["material3", "media"] }  # the umbrella"#), "{added}");
        assert!(added.contains("# KompozR: the core and Material 3.") && added.contains("serde = \"1\""));
        let removed =
            apply(&added, &Edit { remove_features: vec!["material3".into(), "media".into()], ..Edit::default() })
                .unwrap();
        assert!(removed.contains(r#"kompoz = { path = "../KompozR/crates/core/kompoz" }"#), "{removed}");
        // (a version alone becomes a table)
        let plain =
            MANIFEST.replace(r#"{ path = "../KompozR/crates/core/kompoz", features = ["material3"] }"#, "\"0.3\"");
        let featured = apply(&plain, &Edit { add_features: vec!["camera".into()], ..Edit::default() }).unwrap();
        assert!(featured.contains(r#"kompoz = { version = "0.3", features = ["camera"] }"#), "{featured}");
        let mut source = InlineTable::new();
        source.insert("version", Value::from("0.3"));
        let crates = apply(
            MANIFEST,
            &Edit {
                add_crates: vec![("kompoz-media".into(), source)],
                remove_crates: vec!["serde".into()],
                ..Edit::default()
            },
        )
        .unwrap();
        assert!(crates.contains(r#"kompoz-media = { version = "0.3" }"#) && !crates.contains("serde"), "{crates}");
        assert!(apply("[dependencies]\n", &Edit { add_features: vec!["media".into()], ..Edit::default() }).is_err());
    }

    #[test]
    fn a_librarys_source_is_its_siblings() {
        let mut f = framework();
        let mut git = InlineTable::new();
        git.insert("git", Value::from("https://github.com/kasimtmc/KompozR"));
        git.insert("tag", Value::from("v0.3.0"));
        git.insert("features", Value::from("x"));
        f.source = Some(git);
        let t = source_for(&f, "kompoz-media", Path::new("/a")).unwrap();
        assert_eq!(t.to_string(), r#"{ git = "https://github.com/kasimtmc/KompozR", tag = "v0.3.0" }"#);
        f.source = Some(InlineTable::new());
        assert_eq!(source_for(&f, "kompoz-media", Path::new("/a")).unwrap().to_string(), r#"{ version = "0.3" }"#);
        // (the version the matrix tested with the app's core, else the set's of that core)
        f.tested.matrix = Some(
            kompoz_api_index::compat::Matrix::parse(
                "kompoz-compat-matrix 1\ntested\tkompoz-media\t0.3.0\t0.3.0\ntested\tkompoz-media\t0.3.2\t0.3.0\n\
                 tested\tkompoz-media\t0.4.0\t0.4.0\n",
            )
            .unwrap(),
        );
        f.tested.set = Some(
            kompoz_api_index::compat::Set::parse(
                "kompoz-set 1\ncore\t0.3.0\ncrate\tkompoz-camera\t0.3.1\tlibrary\tcamera\t0.3.0\n",
            )
            .unwrap(),
        );
        assert_eq!(source_for(&f, "kompoz-media", Path::new("/a")).unwrap().to_string(), r#"{ version = "0.3.2" }"#);
        assert_eq!(source_for(&f, "kompoz-camera", Path::new("/a")).unwrap().to_string(), r#"{ version = "0.3.1" }"#);
        f.core_version = Some("0.4.0".into());
        assert_eq!(f.tested_version("kompoz-media").map(|v| v.to_string()).as_deref(), Some("0.4.0"));
        assert_eq!(f.tested_version("kompoz-camera"), None);
    }

    #[test]
    fn options_are_read() {
        let o = parse_options(&["media", "camera", "--target", "x86_64-pc-windows-gnu", "--no-fetch", "--dry-run"])
            .unwrap();
        assert_eq!(o.names, ["media", "camera"]);
        assert!(!o.fetch && o.dry_run && !o.yes);
        assert!(parse_options(&[]).is_err() && parse_options(&["--frob"]).is_err());
    }
}
