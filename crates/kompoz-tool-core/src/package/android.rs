//! `kompoz package android`: the app's APK (and with `--bundle` its app bundle), its library for arm64-v8a (phones)
//! and x86_64 (emulators, Chromebooks) or the `--abi`s given, as `<package>-<version>-android.apk` (`.aab`); debug
//! (debuggable, signed with the debug key as Gradle signs debug builds: installable with `adb install`, no identity
//! of anyone's — Q7) unless `--release`; `--keystore` signs with the store's key (its passwords from
//! `KOMPOZ_KEYSTORE_PASSWORD` and `KOMPOZ_KEY_PASSWORD`, never on the command line).
//!
//! Two ways, from the same project (the app's own `android/` beside its manifest, what `kompoz new --android`
//! writes, else one the tool makes for it in its target directory from the same template, android/mod.rs):
//!
//! - without Gradle (stage 20; android/gradle_free.rs): KompozR's prebuilt Android bridges, aapt2, and the tool's own
//!   dex, zip and APK signature — what the app needs is Rust, cargo-ndk and the Android SDK. Chosen where the app
//!   has no Kotlin/Java of its own (but activities extending KompozActivity with nothing in them) and the bridges
//!   are there (`--bridges`, `KOMPOZ_ANDROID_BRIDGES`, the package store's) and of the KompozR the app links (each
//!   module's version, and where the app's graph has a module's sources — KompozR by path or Git —, their hash),
//!   else with Gradle, saying why; with `--no-gradle` the bridges must be so. `kompoz dev android` chooses the same
//!   way (gradle_free.rs's `way`).
//! - with Gradle (`--gradle`, or where the above can't): `assembleDebug` / `assembleRelease` (and `bundle…`), offline
//!   unless `--online`; a release build's APK and bundle signed by the tool.
//!
//! (stage 20) The APK has KompozR's Android modules of the crates the app links, no others (linked.rs says the
//! rule): `--check` compares Gradle's list with the tool's, and checks that no permission of a module left out is in
//! the merged manifest — Gradle's or the tool's —, and that it has the `<queries>` the app's
//! `[package.metadata.kompoz.android.queries]` names: its packages, (stage 21) its intents and its providers (a
//! project whose Gradle settings predate a key has none of it: `kompoz new --android`'s settings write them).

use super::app::App;
use super::{Options, copy, run_checked};
use crate::android::bridges::{self, Bridges};
use crate::android::gradle_free::{self, Way};
use crate::android::keystore::{self, Signer};
use crate::linked::{self, AndroidModule};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

const DEFAULT_ABIS: [&str; 2] = ["arm64-v8a", "x86_64"];

pub(crate) fn run(root: &Path, app: &App, o: &Options, out: &Path) -> Result<Vec<PathBuf>, String> {
    let (project, made) = crate::android::project_for(&app.crate_(), &app.name, &app.id)?;
    if made {
        println!("package: {} has no android/ project: made one in {}", app.package, project.display());
    }
    let abis: Vec<String> = if o.abis.is_empty() { DEFAULT_ABIS.map(String::from).to_vec() } else { o.abis.clone() };
    let modules = linked::android_modules(&linked::linked(
        root,
        Some(app.manifest.as_path()),
        &app.package,
        linked::ANDROID_TARGET,
    )?);
    let way =
        gradle_free::way(o.gradle, &project, bridges::find(o.bridges.as_deref()).as_deref(), &modules, "package")?;
    let gradle = matches!(way, Way::Gradle);
    let apk = out.join(format!("{}-{}-android.apk", app.package, app.version));
    let aab = out.join(format!("{}-{}-android.aab", app.package, app.version));
    let mut made_files = vec![apk.clone()];
    if o.bundle {
        made_files.push(aab.clone());
    }
    let permissions = match way {
        Way::Gradle => {
            with_gradle(app, o, &project, &abis, &apk, &aab)?;
            None
        }
        Way::WithoutGradle(bridges) => {
            let places = Places { project: &project, apk: &apk, aab: &aab };
            Some(without_gradle(app, o, &abis, &modules, bridges, &places)?)
        }
    };
    if o.check {
        // (signed by the tool: built without Gradle, or a release build)
        check(app, &apk, &abis, !gradle || o.release)?;
        check_modules(root, app, &project, &modules, permissions.as_ref(), o.release)?;
    }
    Ok(made_files)
}

/// The signer: `--keystore`'s key, else the debug key; with its JAR signature's name.
fn signer(o: &Options) -> Result<(Signer, String), String> {
    match &o.keystore {
        Some(store) => {
            let password = std::env::var("KOMPOZ_KEYSTORE_PASSWORD")
                .map_err(|_| "--keystore: its password in KOMPOZ_KEYSTORE_PASSWORD".to_string())?;
            let key_password = std::env::var("KOMPOZ_KEY_PASSWORD").unwrap_or_else(|_| password.clone());
            let signer = keystore::load(store, &password, o.key_alias.as_deref(), &key_password)?;
            let name = crate::android::sign::jar_signature_name(o.key_alias.as_deref().unwrap_or("CERT"));
            Ok((signer, name))
        }
        None => {
            if o.release {
                println!("package: --release without --keystore: signed with the debug key (not for a store)");
            }
            Ok((keystore::debug_signer()?, crate::android::sign::jar_signature_name(keystore::DEBUG_ALIAS)))
        }
    }
}

struct Places<'a> {
    project: &'a Path,
    apk: &'a Path,
    aab: &'a Path,
}

fn without_gradle(
    app: &App,
    o: &Options,
    abis: &[String],
    modules: &[AndroidModule],
    bridges: Bridges,
    places: &Places,
) -> Result<Vec<String>, String> {
    println!(
        "package: without Gradle, KompozR's Android bridges {} ({})",
        bridges.index.kompozr,
        bridges.dir.display()
    );
    let crate_ = app.crate_();
    let mut libraries = Vec::new();
    for abi in abis {
        if o.build {
            run_checked(&mut crate::dev::android::library_command(&crate_, abi))?;
        }
        libraries.push((abi.clone(), crate::dev::android::library_file(&crate_, abi)?));
    }
    let (signer, signer_name) = signer(o)?;
    let input = gradle_free::Input {
        project: places.project.to_path_buf(),
        id: app.id.clone(),
        label: app.name.clone(),
        version_name: app.version.clone(),
        library: app.package.replace('-', "_"),
        krate: app.package.clone(),
        modules: modules.iter().map(|m| m.krate.clone()).collect(),
        libraries,
        bridges,
        work: app.target_dir.join("kompoz/android-build").join(&app.package),
        debuggable: !o.release,
        signer,
        signer_name,
        bundle: o.bundle,
        cargo_manifest: app.android_manifest.clone(),
    };
    let output = gradle_free::build(&input)?;
    write(places.apk, &output.apk)?;
    if let Some(bundle) = &output.bundle {
        write(places.aab, bundle)?;
    }
    Ok(output.permissions)
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn with_gradle(app: &App, o: &Options, project: &Path, abis: &[String], apk: &Path, aab: &Path) -> Result<(), String> {
    if o.keystore.is_some() && !o.release {
        return Err("--keystore with Gradle: a --release build (Gradle signs debug builds with the debug key)".into());
    }
    let (variant, task) = if o.release { ("release", "Release") } else { ("debug", "Debug") };
    let gradlew = project.join(if cfg!(windows) { "gradlew.bat" } else { "gradlew" });
    let mut gradle = Command::new(&gradlew);
    gradle.current_dir(project).arg("--no-daemon");
    if !o.online {
        gradle.arg("--offline");
    }
    gradle.arg(format!("assemble{task}"));
    if o.bundle {
        gradle.arg(format!("bundle{task}"));
    }
    gradle.arg(format!("-Pkompozr.abis={}", abis.join(",")));
    gradle.arg(format!("-Pkompozr.label={}", app.name)).arg(format!("-Pkompozr.versionName={}", app.version));
    if o.build {
        run_checked(&mut gradle)?;
    }
    let outputs = project.join("app/build/outputs");
    if o.release {
        let (signer, name) = signer(o)?;
        let unsigned = read(&outputs.join("apk/release/app-release-unsigned.apk"))?;
        let min_sdk = crate::android::MIN_SDK.parse().unwrap_or(29);
        write(apk, &crate::android::sign::sign_apk(&unsigned, &signer, min_sdk)?)?;
        if o.bundle {
            write(aab, &sign_bundle(&outputs.join("bundle/release/app-release.aab"), &signer, &name)?)?;
        }
    } else {
        copy(&outputs.join(format!("apk/{variant}/app-{variant}.apk")), apk)?;
        if o.bundle {
            copy(&outputs.join(format!("bundle/{variant}/app-{variant}.aab")), aab)?;
        }
    }
    Ok(())
}

/// An unsigned bundle with a JAR signature (its entries written again, the signature's first).
fn sign_bundle(path: &Path, signer: &Signer, name: &str) -> Result<Vec<u8>, String> {
    use crate::android::zip::Entry;
    let jar = kompoz_archive::zip::ZipReader::open(path)?;
    let mut files = Vec::new();
    for n in jar.all_names().into_iter().filter(|n| !n.ends_with('/') && !n.starts_with("META-INF/")) {
        let bytes = jar.bytes(&n)?;
        files.push((n, bytes));
    }
    let signature = crate::android::sign::jar_signature(&files, signer, name)?;
    let entries: Vec<Entry> = signature.into_iter().chain(files).map(|(n, b)| Entry::deflated(n, b)).collect();
    crate::android::zip::write(&entries)
}

/// `--check`: the app's KompozR modules are the build's (Gradle's list; the tool's own without Gradle), and the
/// merged manifest has no permission that only a module left out asks for.
fn check_modules(
    root: &Path,
    app: &App,
    project: &Path,
    modules: &[AndroidModule],
    without_gradle: Option<&Vec<String>>,
    release: bool,
) -> Result<(), String> {
    let manifest = Some(app.manifest.as_path());
    let ours: Vec<String> = modules.iter().map(|m| m.krate.clone()).collect();
    let merged_permissions: BTreeSet<String> = match without_gradle {
        Some(permissions) => permissions.iter().cloned().collect(),
        None => {
            let list = project.join(linked::GRADLE_LIST);
            let mut theirs: Vec<String> = std::fs::read_to_string(&list)
                .map_err(|e| format!("{}: {e}", list.display()))?
                .lines()
                .map(String::from)
                .collect();
            let mut sorted = ours.clone();
            sorted.sort();
            theirs.sort();
            if sorted != theirs {
                return Err(format!("{}: Gradle's modules {theirs:?}, the app's crates' {sorted:?}", list.display()));
            }
            linked::manifest_permissions(&merged_manifest(app, project, true, release)?)
        }
    };
    check_queries(app, &merged_manifest(app, project, without_gradle.is_none(), release)?)?;
    // (every KompozR module the app's workspace could have, the app's left out)
    let left_out: Vec<AndroidModule> =
        linked::available_android_modules(root, manifest)?.into_iter().filter(|m| !ours.contains(&m.krate)).collect();
    let own = project.join("app/src/main/AndroidManifest.xml");
    let mut kept = linked::module_permissions(modules)?;
    kept.extend(linked::manifest_permissions(
        &std::fs::read_to_string(&own).map_err(|e| format!("{}: {e}", own.display()))?,
    ));
    let theirs = linked::module_permissions(&left_out)?;
    let stray: Vec<&String> = theirs.difference(&kept).filter(|p| merged_permissions.contains(*p)).collect();
    if !stray.is_empty() {
        return Err(format!("the merged manifest has permissions of modules the app doesn't link: {stray:?}"));
    }
    println!(
        "package: checked: the app's KompozR modules {ours:?}; its permissions {:?}",
        merged_permissions.iter().collect::<Vec<_>>()
    );
    Ok(())
}

/// The merged manifest's text: Gradle's (its intermediates'), or the tool's own build's.
fn merged_manifest(app: &App, project: &Path, gradle: bool, release: bool) -> Result<String, String> {
    let merged = if gradle {
        let (variant, task) = if release { ("release", "Release") } else { ("debug", "Debug") };
        project.join(format!(
            "app/build/intermediates/merged_manifest/{variant}/process{task}MainManifest/AndroidManifest.xml"
        ))
    } else {
        app.target_dir.join("kompoz/android-build").join(&app.package).join("AndroidManifest.xml")
    };
    std::fs::read_to_string(&merged).map_err(|e| format!("{}: {e}", merged.display()))
}

/// What a manifest's `<queries>` name, every `<queries>` of it: each `<package>` (`package com.example.gallery`),
/// (stage 21) `<intent>` (`intent android.intent.action.VIEW scheme=geo`: its action, its categories, its
/// `<data>`'s attributes) and `<provider>` (`provider com.example.notes.provider`).
fn queried(manifest: &str) -> Result<Vec<String>, String> {
    let root = kompoz_api_index::xml::parse(manifest)?;
    let mut found = Vec::new();
    for e in root.elements_named("queries").flat_map(|q| q.elements()) {
        match e.name.as_str() {
            "package" => found.extend(e.attribute("android:name").map(|n| format!("package {n}"))),
            "provider" => found.extend(e.attribute("android:authorities").map(|a| format!("provider {a}"))),
            "intent" => {
                let mut said = String::from("intent");
                for action in e.elements_named("action").filter_map(|a| a.attribute("android:name")) {
                    said.push_str(&format!(" {action}"));
                }
                let mut categories: Vec<&str> =
                    e.elements_named("category").filter_map(|c| c.attribute("android:name")).collect();
                categories.sort();
                for c in categories {
                    said.push_str(&format!(" category={c}"));
                }
                for data in e.elements_named("data") {
                    for (name, value) in &data.attributes {
                        said.push_str(&format!(" {}={value}", name.trim_start_matches("android:")));
                    }
                }
                found.push(said);
            }
            _ => {}
        }
    }
    Ok(found)
}

/// `--check`: the merged manifest has each of the app's table's `<queries>` (Android 11+'s package visibility:
/// `open_app` finds no app it doesn't name, `resolve_activity` and `query_intent_activities` none of an intent it
/// doesn't ask about).
fn check_queries(app: &App, merged: &str) -> Result<(), String> {
    let wanted = match &app.android_manifest {
        Some(own) => queried(own)?,
        None => return Ok(()),
    };
    let found = queried(merged)?;
    let missing: Vec<&String> = wanted.iter().filter(|p| !found.contains(p)).collect();
    if !missing.is_empty() {
        return Err(format!(
            "the merged manifest's <queries> lacks {missing:?}, which [package.metadata.kompoz.android.queries] names: \
             an android/ project made before the key has no part for it (its settings.gradle.kts and \
             app/build.gradle.kts: take the blocks `kompoz new --android` writes, or add <queries> to \
             app/src/main/AndroidManifest.xml)"
        ));
    }
    println!("package: checked: <queries> names {wanted:?}");
    Ok(())
}

/// `--check`: the APK holds the app's library for each ABI, and its signature verifies (the tool's own v2/v3 check
/// of what it signed; apksigner too, the SDK's newest build tools', where it is).
fn check(app: &App, apk: &Path, abis: &[String], ours: bool) -> Result<(), String> {
    let zip = kompoz_archive::zip::ZipReader::open(apk)?;
    let libraries = zip.names("lib/", ".so");
    let library = |abi: &str| format!("lib/{abi}/lib{}.so", app.package.replace('-', "_"));
    for abi in abis {
        if !libraries.contains(&library(abi)) {
            return Err(format!("{}: no {} (its libraries: {libraries:?})", apk.display(), library(abi)));
        }
    }
    match crate::android::sign::verify_apk(&read(apk)?) {
        Ok(certificates) => println!("package: checked: v2 and v3 signatures, certificate SHA-256 {}", certificates[0]),
        Err(e) if ours => return Err(format!("{}: {e}", apk.display())),
        // (Gradle's debug APK: signed by AGP, perhaps without v3)
        Err(e) => println!("package: the tool's own signature check: {e}"),
    }
    match crate::android::newest_build_tools(&crate::android::sdk().join("build-tools")) {
        Some(tools) => run_checked(Command::new(tools.join("apksigner")).args(["verify", "--print-certs"]).arg(apk))?,
        None => println!("package: no Android build tools with apksigner: the signature checked by the tool alone"),
    }
    println!("package: checked: {} holds {abis:?}'s libraries, signed", apk.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::android::manifest::{self, Library};
    use kompoz_api_index::xml::parse;

    /// The app's table's part as KompozR's manifest standard makes it (`App::android_manifest`).
    fn own_part(packages: &str) -> Option<String> {
        own_queries(&format!(r#"{{"packages":{packages}}}"#))
    }

    /// The same of a whole `android.queries` table (JSON).
    fn own_queries(queries: &str) -> Option<String> {
        let table = kompoz_api_index::json::parse(&format!(r#"{{"android":{{"queries":{queries}}}}}"#)).unwrap();
        kompoz_api_index::manifest::App::read("raf", &table).unwrap().android_manifest()
    }

    #[test]
    fn the_merged_manifest_has_the_tables_queries() {
        let mut app = crate::package::desktop::tests::sample_app();
        app.android_manifest = own_part(r#"["com.plyg.sergi","com.android.settings"]"#);
        // The tool's build merges the part after the project's own manifest (which may have <queries> of its own).
        let project = parse(
            r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android"><queries><package android:name="com.example.own" /></queries><application android:label="${kompozrLabel}" /></manifest>"#,
        )
        .unwrap();
        let part = parse(app.android_manifest.as_deref().unwrap()).unwrap();
        let merged = manifest::merge(
            &project,
            &[Library { package: app.id.clone(), manifest: part }],
            &[("applicationId", "dev.kompozr.showcase"), ("kompozrLabel", "Raf")],
        )
        .unwrap();
        let merged = manifest::to_xml(&merged);
        assert_eq!(
            queried(&merged).unwrap(),
            ["package com.example.own", "package com.plyg.sergi", "package com.android.settings"]
        );
        check_queries(&app, &merged).unwrap();
        // A Gradle build whose settings predate the key: told what to do.
        let e = check_queries(&app, &manifest::to_xml(&project)).unwrap_err();
        assert!(
            e.contains("lacks [\"package com.plyg.sergi\", \"package com.android.settings\"]")
                && e.contains("kompoz new --android"),
            "{e}"
        );
        // An app whose table names none: nothing to check.
        app.android_manifest = None;
        check_queries(&app, "<manifest/>").unwrap();
    }

    /// (stage 21) The queries' intents and providers (App::android_manifest's) are in the merged manifest, and
    /// `--check` says where one isn't.
    #[test]
    fn the_merged_manifest_has_the_tables_intents_and_providers() {
        let mut app = crate::package::desktop::tests::sample_app();
        app.android_manifest = own_queries(
            r#"{"intents":[{"action":"android.intent.action.VIEW","scheme":"geo"},
                {"action":"android.intent.action.VIEW","scheme":"https","host":"*.example.com",
                 "categories":["android.intent.category.BROWSABLE"]},
                {"action":"android.intent.action.SEND","mime_type":"text/plain"}],
                "providers":["com.example.notes.provider"]}"#,
        );
        let own = app.android_manifest.clone().unwrap();
        assert_eq!(
            queried(&own).unwrap(),
            [
                "intent android.intent.action.VIEW scheme=geo",
                "intent android.intent.action.VIEW category=android.intent.category.BROWSABLE scheme=https \
                 host=*.example.com",
                "intent android.intent.action.SEND mimeType=text/plain",
                "provider com.example.notes.provider",
            ]
        );
        let project =
            parse(r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android"><application /></manifest>"#)
                .unwrap();
        let merged = manifest::merge(
            &project,
            &[Library { package: app.id.clone(), manifest: parse(&own).unwrap() }],
            &[("applicationId", "dev.kompozr.showcase")],
        )
        .unwrap();
        check_queries(&app, &manifest::to_xml(&merged)).unwrap();
        // (a Gradle project of before stage 21: its settings wrote the packages alone)
        let older = r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android"><queries><intent><action android:name="android.intent.action.VIEW" /><data android:scheme="geo" /></intent></queries></manifest>"#;
        let e = check_queries(&app, older).unwrap_err();
        assert!(
            e.contains(
                "\"intent android.intent.action.SEND mimeType=text/plain\", \"provider com.example.notes.provider\""
            ),
            "{e}"
        );
        assert!(!e.contains("scheme=geo"), "{e}");
    }
}
