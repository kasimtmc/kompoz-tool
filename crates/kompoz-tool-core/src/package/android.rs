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
//!   are there (`--bridges`, `KOMPOZ_ANDROID_BRIDGES`, the package store's), or with `--no-gradle`. The bridges
//!   must be of the KompozR the app links: each module's version, and where the app's graph has a module's sources
//!   (KompozR by path or Git), their hash.
//! - with Gradle (`--gradle`, or where the above can't): `assembleDebug` / `assembleRelease` (and `bundle…`), offline
//!   unless `--online`; a release build's APK and bundle signed by the tool.
//!
//! (stage 20) The APK has KompozR's Android modules of the crates the app links, no others (linked.rs says the
//! rule): `--check` compares Gradle's list with the tool's, and checks that no permission of a module left out is in
//! the merged manifest — Gradle's or the tool's.

use super::app::App;
use super::{Options, copy, run_checked};
use crate::android::bridges::{self, Bridges};
use crate::android::gradle_free;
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
    let found = bridges::find(o.bridges.as_deref());
    let gradle = match o.gradle {
        Some(gradle) => gradle,
        None => match (gradle_free::app_activities(&project.join("app")), &found) {
            (Ok(_), Some(_)) => false,
            (Err(why), _) => {
                println!("package: with Gradle: {why}");
                true
            }
            (Ok(_), None) => {
                println!(
                    "package: with Gradle: KompozR's prebuilt Android bridges aren't here (`kompoz packages install {} \
                     --target android`, KOMPOZ_ANDROID_BRIDGES or --bridges <dir>)",
                    bridges::PACKAGE
                );
                true
            }
        },
    };
    let modules =
        linked::linked(root, Some(app.manifest.as_path()), &app.package, linked::ANDROID_TARGET)?.android_modules();
    let apk = out.join(format!("{}-{}-android.apk", app.package, app.version));
    let aab = out.join(format!("{}-{}-android.aab", app.package, app.version));
    let mut made_files = vec![apk.clone()];
    if o.bundle {
        made_files.push(aab.clone());
    }
    let permissions = if gradle {
        with_gradle(app, o, &project, &abis, &apk, &aab)?;
        None
    } else {
        let bridges_dir = found.ok_or(format!(
            "--no-gradle: KompozR's prebuilt Android bridges aren't here (`kompoz packages install {} --target \
             android`, KOMPOZ_ANDROID_BRIDGES or --bridges <dir>)",
            bridges::PACKAGE
        ))?;
        let places = Places { project: &project, bridges: &bridges_dir, apk: &apk, aab: &aab };
        Some(without_gradle(app, o, &abis, &modules, &places)?)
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
    bridges: &'a Path,
    apk: &'a Path,
    aab: &'a Path,
}

fn without_gradle(
    app: &App,
    o: &Options,
    abis: &[String],
    modules: &[AndroidModule],
    places: &Places,
) -> Result<Vec<String>, String> {
    let bridges = Bridges::read(places.bridges)?;
    println!("package: without Gradle, KompozR's Android bridges {} ({})", bridges.kompozr, places.bridges.display());
    for m in modules {
        let b = bridges.modules.iter().find(|b| b.krate == m.krate).ok_or(format!(
            "the bridges in {} have no module {}",
            places.bridges.display(),
            m.krate
        ))?;
        if b.version != m.version {
            return Err(format!(
                "the bridges' {} is {}, the app links {} (KompozR {}'s bridges are needed)",
                m.krate, b.version, m.version, m.version
            ));
        }
        if m.dir.is_dir() && bridges::sources_hash(&m.dir)? != b.hash {
            return Err(format!(
                "{}'s Android sources ({}) aren't the bridges' (changed since they were built): build them again \
                 (`cargo xtask android bridges` in KompozR) or build with Gradle (--gradle)",
                m.krate,
                m.dir.display()
            ));
        }
    }
    let crate_ = app.crate_();
    let mut libraries = Vec::new();
    for abi in abis {
        let triple = crate::dev::android::abi_triple(abi).ok_or(format!("no Rust target for the ABI {abi}"))?;
        if o.build {
            run_checked(&mut crate::dev::android::library_command(&crate_, abi))?;
        }
        let library = format!("lib{}.so", app.package.replace('-', "_"));
        libraries.push((abi.clone(), crate_.target_dir.join(triple).join("android").join(library)));
    }
    let (signer, signer_name) = signer(o)?;
    let input = gradle_free::Input {
        project: places.project.to_path_buf(),
        id: app.id.clone(),
        label: app.name.clone(),
        version_name: app.version.clone(),
        library: app.package.replace('-', "_"),
        modules: modules.iter().map(|m| m.krate.clone()).collect(),
        libraries,
        bridges,
        work: app.target_dir.join("kompoz/android-build").join(&app.package),
        debuggable: !o.release,
        signer,
        signer_name,
        bundle: o.bundle,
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
    let jar = crate::jar::Jar::open(path)?;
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
            let (variant, task) = if release { ("release", "Release") } else { ("debug", "Debug") };
            let merged = project.join(format!(
                "app/build/intermediates/merged_manifest/{variant}/process{task}MainManifest/AndroidManifest.xml"
            ));
            linked::manifest_permissions(
                &std::fs::read_to_string(&merged).map_err(|e| format!("{}: {e}", merged.display()))?,
            )
        }
    };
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

/// `--check`: the APK holds the app's library for each ABI, and its signature verifies (the tool's own v2/v3 check
/// of what it signed; apksigner too, the SDK's newest build tools', where it is).
fn check(app: &App, apk: &Path, abis: &[String], ours: bool) -> Result<(), String> {
    let zip = crate::jar::Jar::open(apk)?;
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
