//! `kompoz package android`: the app's debug APK (Gradle's `assembleDebug`, signed with the debug key as
//! Gradle signs debug builds: installable with `adb install`, no identity of anyone's — Q7), its library for
//! arm64-v8a (phones) and x86_64 (emulators, Chromebooks) or the `--abi`s given, as
//! `<package>-<version>-android.apk`.
//!
//! The Gradle project: the app's own (`android/` beside its manifest: what `kompoz new --android` writes), else one
//! the tool makes for it in its target directory from the same template (android.rs), with the app's id, name and
//! version (`kompozr.label`, `kompozr.versionName`). Gradle runs offline (what it needs in ~/.gradle) unless
//! `--online`.
//!
//! (stage 20) The APK has KompozR's Android modules of the crates the app links, no others: the project's settings
//! find them from the app's Cargo.toml (linked.rs says the rule) and write their list, which `--check` compares with
//! the tool's own, and checks that no permission of a module left out is in the merged manifest.

use super::app::App;
use super::{Options, copy, run_checked};
use std::path::{Path, PathBuf};
use std::process::Command;

const DEFAULT_ABIS: [&str; 2] = ["arm64-v8a", "x86_64"];

pub(crate) fn run(root: &Path, app: &App, o: &Options, out: &Path) -> Result<Vec<PathBuf>, String> {
    let (project, made) = crate::android::project_for(&app.crate_(), &app.name, &app.id)?;
    if made {
        println!("package: {} has no android/ Gradle project: made one in {}", app.package, project.display());
    }
    let abis: Vec<String> = if o.abis.is_empty() { DEFAULT_ABIS.map(String::from).to_vec() } else { o.abis.clone() };
    let gradlew = project.join(if cfg!(windows) { "gradlew.bat" } else { "gradlew" });
    let mut gradle = Command::new(&gradlew);
    gradle.current_dir(&project).arg("--no-daemon");
    if !o.online {
        gradle.arg("--offline");
    }
    gradle.arg("assembleDebug").arg(format!("-Pkompozr.abis={}", abis.join(",")));
    gradle.arg(format!("-Pkompozr.label={}", app.name)).arg(format!("-Pkompozr.versionName={}", app.version));
    if o.build {
        run_checked(&mut gradle)?;
    }
    let built = project.join("app/build/outputs/apk/debug/app-debug.apk");
    let apk = out.join(format!("{}-{}-android.apk", app.package, app.version));
    copy(&built, &apk)?;
    if o.check {
        check(app, &apk, &abis)?;
        check_modules(root, app, &project)?;
    }
    Ok(vec![apk])
}

/// `--check`: the project's modules are the app's (Gradle's list, the tool's, linked.rs), and the merged manifest has
/// no permission that only a module left out asks for.
fn check_modules(root: &Path, app: &App, project: &Path) -> Result<(), String> {
    use crate::linked::{self, AndroidModule};
    let manifest = Some(app.manifest.as_path());
    let modules = linked::linked(root, manifest, &app.package, linked::ANDROID_TARGET)?.android_modules();
    let list = project.join(linked::GRADLE_LIST);
    let gradle: Vec<String> = std::fs::read_to_string(&list)
        .map_err(|e| format!("{}: {e}", list.display()))?
        .lines()
        .map(String::from)
        .collect();
    let mut ours: Vec<String> = modules.iter().map(|m| m.krate.clone()).collect();
    let mut theirs = gradle.clone();
    ours.sort();
    theirs.sort();
    if ours != theirs {
        return Err(format!("{}: Gradle's modules {theirs:?}, the app's crates' {ours:?}", list.display()));
    }
    // (every KompozR module the app's workspace could have, the app's left out)
    let left_out: Vec<AndroidModule> =
        linked::available_android_modules(root, manifest)?.into_iter().filter(|m| !ours.contains(&m.krate)).collect();
    let own = project.join("app/src/main/AndroidManifest.xml");
    let mut kept = linked::module_permissions(&modules)?;
    kept.extend(linked::manifest_permissions(
        &std::fs::read_to_string(&own).map_err(|e| format!("{}: {e}", own.display()))?,
    ));
    let merged =
        project.join("app/build/intermediates/merged_manifest/debug/processDebugMainManifest/AndroidManifest.xml");
    let merged_permissions = linked::manifest_permissions(
        &std::fs::read_to_string(&merged).map_err(|e| format!("{}: {e}", merged.display()))?,
    );
    let theirs = linked::module_permissions(&left_out)?;
    let stray: Vec<&String> = theirs.difference(&kept).filter(|p| merged_permissions.contains(*p)).collect();
    if !stray.is_empty() {
        return Err(format!("{}: permissions of modules the app doesn't link: {stray:?}", merged.display()));
    }
    println!(
        "package: checked: the app's KompozR modules {gradle:?}; its permissions {:?}",
        merged_permissions.iter().collect::<Vec<_>>()
    );
    Ok(())
}

/// `--check`: the APK holds the app's library for each ABI, and its signature verifies (apksigner, the SDK's
/// newest build tools; said where there are none).
fn check(app: &App, apk: &Path, abis: &[String]) -> Result<(), String> {
    let zip = crate::jar::Jar::open(apk)?;
    let libraries = zip.names("lib/", ".so");
    let library = |abi: &str| format!("lib/{abi}/lib{}.so", app.package.replace('-', "_"));
    for abi in abis {
        if !libraries.contains(&library(abi)) {
            return Err(format!("{}: no {} (its libraries: {libraries:?})", apk.display(), library(abi)));
        }
    }
    match crate::android::newest_build_tools(&crate::android::sdk().join("build-tools")) {
        Some(tools) => run_checked(Command::new(tools.join("apksigner")).args(["verify", "--print-certs"]).arg(apk))?,
        None => println!("package: no Android build tools with apksigner: the APK's signature isn't verified"),
    }
    println!("package: checked: {} holds {abis:?}'s libraries, signed", apk.display());
    Ok(())
}
