//! `kompoz dev android`: hot restart on a device or an emulator. The app is its own Android project's — android/
//! beside its manifest, as `kompoz new --android` makes it —, else one the tool makes for it in its target directory
//! (android.rs); its id its `[package.metadata.kompoz]` id (a KompozR checkout's examples': `dev.kompozr.<crate>`);
//! a debug build for the device's ABI. The APK is built as `kompoz package android` builds it
//! (android/gradle_free.rs's `way`): without Gradle or a JDK where the app's own Kotlin is only activities extending
//! KompozActivity and KompozR's prebuilt bridges are there and of its KompozR — the library built by cargo-ndk, the
//! APK by the tool (aapt2, its own dex, zip and signature with the debug key, debuggable) —, else with Gradle
//! (`assembleDebug`, offline); `--gradle` / `--no-gradle` choose. A change of the Rust (or of the Kotlin syntax's
//! `.kr` files, which are its sources) rebuilds the library alone with cargo-ndk, as both builds do, and pushes it
//! into the app's own files (`run-as`: a debuggable app's), where KompozActivity loads it before the APK's; then
//! the app goes through a process death — HOME (its state saved: `onSaveInstanceState`), `am kill`, started again —
//! and comes back with the state it saved, as after any process death. A change of an Android project's own files
//! (the app's Kotlin, its manifest, its resources, or a KompozR module's: a directory named `android` with a Gradle
//! build in it) builds and installs the APK again instead, the way chosen again (a module's sources changed aren't
//! the bridges': Gradle builds them) — an install ends the app: its state starts afresh.

use super::{Options, said, start_watching};
use crate::android::bridges::{self, Bridges};
use crate::android::gradle_free::{self, Way};
use crate::android::keystore::{self, Signer};
use crate::android::{MIN_SDK, NDK, sdk};
use crate::linked::AndroidModule;
use crate::project::AppCrate;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Where a library is pushed before the app copies it into its files.
const PUSHED: &str = "/data/local/tmp/kompozr-dev";

/// The app of `package` as its Android build names it.
#[derive(Debug, PartialEq)]
pub(crate) struct AndroidApp {
    pub package: String,
    pub id: String,
    pub activity: String,
    /// Its label (its `[package.metadata.kompoz]` name, else its package's, capitalized: `kompoz package`'s).
    pub label: String,
    pub version: String,
    /// Its library's file name (`lib<package>.so`, `-` as `_`: as cargo-ndk builds it and the APK holds it).
    pub library: String,
    /// The Android (Gradle) project it is built from.
    pub project: PathBuf,
    /// (stage 20) Its own part of its manifest that its Cargo.toml says (`<queries>`; none: nothing).
    pub android_manifest: Option<String>,
}

impl AndroidApp {
    /// The app crate's: in its own project where it has one, else in one made for it (android.rs); its
    /// `[package.metadata.kompoz]` id the application's, its activity `<id>.MainActivity` as `new` writes it.
    pub fn of_crate(app: &AppCrate) -> Result<AndroidApp, String> {
        let id = match &app.id {
            Some(id) => id.clone(),
            // (a KompozR checkout's examples: their packages' default id)
            None if crate::framework::is_checkout(&app.workspace) => {
                format!("dev.kompozr.{}", app.package.replace('-', "_"))
            }
            None => {
                return Err(format!(
                    "dev: {}'s Cargo.toml has no [package.metadata.kompoz] id (its Android application id)",
                    app.package
                ));
            }
        };
        let label = app.name.clone().unwrap_or_else(|| crate::package::app::capitalized(&app.package));
        let (project, _) = crate::android::project_for(app, &label, &id)?;
        Ok(AndroidApp {
            activity: format!("{id}/{id}.MainActivity"),
            id,
            package: app.package.clone(),
            label,
            version: app.version.clone(),
            library: format!("lib{}.so", app.package.replace('-', "_")),
            project,
            android_manifest: app.android_manifest.clone(),
        })
    }
}

/// What a change needs: the APK built and installed again, or the library alone.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Rebuild {
    Library,
    Install,
}

/// What `paths` changing needs (an Android project's file, the app's or a KompozR module's: the APK; else the
/// library).
pub(crate) fn rebuild_for(paths: &[PathBuf]) -> Rebuild {
    let gradle = |p: &Path| {
        p.ancestors().any(|a| {
            a.file_name().is_some_and(|n| n == "android")
                && (a.join("build.gradle.kts").is_file()
                    || a.join("settings.gradle.kts").is_file()
                    || a.join("src/main/AndroidManifest.xml").is_file())
        })
    };
    if paths.iter().any(|p| gradle(p)) { Rebuild::Install } else { Rebuild::Library }
}

/// The device's ABI and its Rust target.
pub(crate) fn abi_triple(abi: &str) -> Option<&'static str> {
    Some(match abi {
        "arm64-v8a" => "aarch64-linux-android",
        "x86_64" => "x86_64-linux-android",
        "armeabi-v7a" => "armv7-linux-androideabi",
        "x86" => "i686-linux-android",
        _ => return None,
    })
}

struct Adb<'a> {
    serial: Option<&'a str>,
}

impl Adb<'_> {
    fn command(&self) -> Command {
        let mut command = Command::new(sdk().join("platform-tools/adb"));
        if let Some(serial) = self.serial {
            command.args(["-s", serial]);
        }
        command
    }

    fn run(&self, args: &[&str]) -> Result<(), String> {
        let status = self.command().args(args).status().map_err(|e| format!("adb: {e}"))?;
        if status.success() { Ok(()) } else { Err(format!("adb {}: {status}", args.join(" "))) }
    }

    fn output(&self, args: &[&str]) -> Result<String, String> {
        let out = self.command().args(args).stderr(Stdio::inherit()).output().map_err(|e| format!("adb: {e}"))?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).into_owned())
        } else {
            Err(format!("adb {}: {}", args.join(" "), out.status))
        }
    }

    /// `command` run by `sh` as the app (its data directory the current one).
    fn run_as(&self, app: &AndroidApp, command: &str) -> Result<String, String> {
        self.output(&["shell", "run-as", &app.id, "sh", "-c", &format!("'{}'", command.replace('\'', "'\\''"))])
    }
}

/// The APK built for `abi` (built_apk) and installed (`-r`: the app's data kept); the library pushed before
/// removed (the APK's is newer).
fn install(adb: &Adb, app_crate: &AppCrate, app: &AndroidApp, abi: &str, how: &How) -> Result<(), String> {
    let apk = built_apk(app_crate, app, abi, how)?;
    adb.run(&["install", "-r", &apk.to_string_lossy()])?;
    let _ = adb.run_as(app, "rm -rf files/kompoz-dev");
    adb.run(&["shell", "am", "start", "-W", "-n", &app.activity])
}

/// How the APK is built: `--gradle` / `--no-gradle`, the bridges' folder (bridges.rs's `find`), the app's KompozR
/// Android modules.
pub(crate) struct How {
    pub gradle: Option<bool>,
    pub bridges: Option<PathBuf>,
    pub modules: Vec<AndroidModule>,
}

/// The debug APK for `abi`, built the way `kompoz package android` would (gradle_free.rs's `way`, chosen at each
/// build): its path.
pub(crate) fn built_apk(app_crate: &AppCrate, app: &AndroidApp, abi: &str, how: &How) -> Result<PathBuf, String> {
    match gradle_free::way(how.gradle, &app.project, how.bridges.as_deref(), &how.modules, "dev")? {
        Way::Gradle => with_gradle(app, abi),
        Way::WithoutGradle(bridges) => {
            let library = build_library(app_crate, app, abi)?;
            without_gradle(app_crate, app, abi, &library, &how.modules, bridges, keystore::debug_signer()?)
        }
    }
}

/// Gradle's debug APK (`assembleDebug`, offline), the app's label and version given as `kompoz package` gives them.
fn with_gradle(app: &AndroidApp, abi: &str) -> Result<PathBuf, String> {
    let project = &app.project;
    let gradlew = project.join(if cfg!(windows) { "gradlew.bat" } else { "gradlew" });
    println!("dev: building the APK ({abi}) with Gradle in {}…", project.display());
    let mut gradle = Command::new(&gradlew);
    gradle.current_dir(project).args(["--offline", "--no-daemon", "assembleDebug"]);
    gradle.arg(format!("-Pkompozr.abis={abi}"));
    gradle.arg(format!("-Pkompozr.label={}", app.label)).arg(format!("-Pkompozr.versionName={}", app.version));
    let status = gradle.status().map_err(|e| format!("{}: {e}", gradlew.display()))?;
    if !status.success() {
        return Err(format!("gradle: {status}"));
    }
    Ok(project.join("app/build/outputs/apk/debug/app-debug.apk"))
}

/// The debug APK without Gradle (gradle_free.rs: the bridges, aapt2, the tool's dex, zip and signature), `library`
/// its library for `abi`; written as `<target>/kompoz/android-dev/<package>/<package>-debug.apk` (that folder the
/// build's own, apart from `kompoz package`'s).
fn without_gradle(
    app_crate: &AppCrate,
    app: &AndroidApp,
    abi: &str,
    library: &Path,
    modules: &[AndroidModule],
    bridges: Bridges,
    signer: Signer,
) -> Result<PathBuf, String> {
    println!(
        "dev: building the APK ({abi}) without Gradle, KompozR's Android bridges {} ({})…",
        bridges.index.kompozr,
        bridges.dir.display()
    );
    let work = app_crate.target_dir.join("kompoz/android-dev").join(&app.package);
    let input = gradle_free::Input {
        project: app.project.clone(),
        id: app.id.clone(),
        label: app.label.clone(),
        version_name: app.version.clone(),
        library: app.package.replace('-', "_"),
        krate: app.package.clone(),
        modules: modules.iter().map(|m| m.krate.clone()).collect(),
        libraries: vec![(abi.to_string(), library.to_path_buf())],
        bridges,
        work: work.clone(),
        debuggable: true,
        signer,
        signer_name: crate::android::sign::jar_signature_name(keystore::DEBUG_ALIAS),
        bundle: false,
        cargo_manifest: app.android_manifest.clone(),
    };
    let output = gradle_free::build(&input)?;
    let apk = work.join(format!("{}-debug.apk", app.package));
    std::fs::write(&apk, &output.apk).map_err(|e| format!("{}: {e}", apk.display()))?;
    Ok(apk)
}

/// cargo-ndk's build of the library for `abi` (the Gradle build's way: the `android` profile), in the app crate's
/// workspace (its manifest given where it has one).
pub(crate) fn library_command(app_crate: &AppCrate, abi: &str) -> Command {
    let mut command = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    command
        .current_dir(&app_crate.workspace)
        .env("ANDROID_NDK_HOME", sdk().join("ndk").join(NDK))
        .args(["ndk", "-t", abi, "--platform", MIN_SDK, "rustc", "-p", &app_crate.package, "--lib"])
        .args(["--crate-type", "cdylib", "--profile", "android"]);
    if let Some(manifest) = &app_crate.manifest {
        command.arg("--manifest-path").arg(manifest);
    }
    command
}

/// Where cargo-ndk's build of the library for `abi` is (library_command's: in the app crate's target directory).
pub(crate) fn library_file(app_crate: &AppCrate, abi: &str) -> Result<PathBuf, String> {
    let triple = abi_triple(abi).ok_or(format!("no Rust target for the ABI {abi}"))?;
    let library = format!("lib{}.so", app_crate.package.replace('-', "_"));
    Ok(app_crate.target_dir.join(triple).join("android").join(library))
}

/// The library built by cargo-ndk for `abi`; its path (library_file).
fn build_library(app_crate: &AppCrate, app: &AndroidApp, abi: &str) -> Result<PathBuf, String> {
    let file = library_file(app_crate, abi).map_err(|e| format!("dev: {e}"))?;
    println!("dev: building {} ({abi})…", app.library);
    let status = library_command(app_crate, abi).status().map_err(|e| format!("cargo ndk: {e}"))?;
    if !status.success() {
        return Err("the build failed".into());
    }
    Ok(file)
}

/// The library pushed into the app's files and the app brought back through a process death.
fn push_and_restart(adb: &Adb, app: &AndroidApp, library: &Path) -> Result<(), String> {
    let pushed = format!("{PUSHED}-{}", app.library);
    adb.run(&["push", &library.to_string_lossy(), &pushed])?;
    adb.run_as(app, &format!("mkdir -p files/kompoz-dev && cp {pushed} files/kompoz-dev/{}", app.library))?;
    let _ = adb.run(&["shell", "rm", "-f", &pushed]);
    // Its state saved as it stops (HOME), its process killed, started again: restored.
    adb.run(&["shell", "input", "keyevent", "KEYCODE_HOME"])?;
    std::thread::sleep(Duration::from_millis(1500));
    adb.run(&["shell", "am", "kill", &app.id])?;
    let started = Instant::now();
    while !adb.output(&["shell", "pidof", &app.id]).unwrap_or_default().trim().is_empty() {
        if started.elapsed() > Duration::from_secs(10) {
            return Err("am kill: the app's process is still there".into());
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    adb.run(&["shell", "am", "start", "-W", "-n", &app.activity])
}

pub(super) fn session(app_crate: &AppCrate, o: &Options) -> Result<(), String> {
    let app = AndroidApp::of_crate(app_crate)?;
    let adb = Adb { serial: o.serial.as_deref() };
    let abi = adb.output(&["shell", "getprop", "ro.product.cpu.abi"])?.trim().to_string();
    if abi_triple(&abi).is_none() {
        return Err(format!("dev: the device's ABI {abi:?} has no Rust target"));
    }
    // (the Android project, and the Android modules of the KompozR crates the app links: their Kotlin)
    let modules = crate::linked::android_modules(&crate::linked::linked(
        &app_crate.workspace,
        app_crate.manifest.as_deref(),
        &app_crate.package,
        crate::linked::ANDROID_TARGET,
    )?);
    let mut watched = vec![app.project.clone()];
    watched.extend(modules.iter().map(|m| m.dir.clone()));
    let how = How { gradle: o.gradle, bridges: bridges::find(o.bridges.as_deref()), modules };
    let changes = start_watching(app_crate, o, &watched)?;
    let mut installed = false;
    let mut pending = Some(Rebuild::Install);
    loop {
        if let Some(rebuild) = pending.take() {
            let done = match rebuild {
                Rebuild::Install => install(&adb, app_crate, &app, &abi, &how).map(|()| installed = true),
                Rebuild::Library if !installed => install(&adb, app_crate, &app, &abi, &how).map(|()| installed = true),
                Rebuild::Library => {
                    build_library(app_crate, &app, &abi).and_then(|library| push_and_restart(&adb, &app, &library))
                }
            };
            match done {
                Ok(()) => println!(
                    "dev: {} on the device",
                    match rebuild {
                        Rebuild::Install => "installed and started",
                        Rebuild::Library => "restarted, its state kept",
                    }
                ),
                Err(why) => println!("dev: {why}; the app goes on as it was"),
            }
        }
        let paths = loop {
            if let Some(paths) = changes.next(Duration::from_secs(3600)).map_err(|()| "dev: the watcher stopped")? {
                break paths;
            }
        };
        println!("dev: changed: {}", said(&paths, &app_crate.workspace));
        pending = Some(rebuild_for(&paths));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An app `kompoz new --android` made: its own Gradle project, its own id and activity, its library built in
    /// its own workspace; one without an Android project gets one made in its target directory.
    #[test]
    fn an_app_uses_its_own_android_project_or_one_made_for_it() {
        let Some(root) = crate::framework::checkout_for_tests() else { return };
        let place = std::env::temp_dir().join(format!("kompoz-dev-android-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&place);
        let framework = Some(crate::framework::Source::Path(root.clone()));
        let made = |name: &str, android: bool| {
            let o = crate::new::Options {
                path: Some(place.clone()),
                android,
                framework: framework.clone(),
                ..crate::new::Options::new(name)
            };
            crate::new::create(&o).unwrap()
        };
        let dir = made("my-app", true);
        made("no-android", false);
        let app_crate = AppCrate::find(None, Some(Path::new("my-app")), &place).unwrap();
        let app = AndroidApp::of_crate(&app_crate).unwrap();
        assert_eq!(app.project, dir.join("android"));
        assert_eq!(app.id, "com.example.my_app");
        assert_eq!(app.activity, "com.example.my_app/com.example.my_app.MainActivity");
        assert_eq!(app.library, "libmy_app.so");
        // (the activity `new` wrote is the one started)
        let activity = dir.join("android/app/src/main/kotlin/com/example/my_app/MainActivity.kt");
        assert!(std::fs::read_to_string(activity).unwrap().starts_with("package com.example.my_app\n"));
        let ndk = library_command(&app_crate, "x86_64");
        let args: Vec<String> = ndk.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        assert!(args.windows(2).any(|w| w == ["-p", "my-app"]), "{args:?}");
        assert_eq!(
            args[args.len() - 2..],
            ["--manifest-path".to_string(), dir.join("Cargo.toml").to_string_lossy().into_owned()]
        );
        assert_eq!(ndk.get_current_dir(), Some(app_crate.workspace.as_path()));
        let without = AppCrate::find(None, Some(Path::new("no-android")), &place).unwrap();
        let hosted = AndroidApp::of_crate(&without).unwrap();
        assert_eq!(hosted.project, without.target_dir.join("kompoz/android/no-android/android"));
        let settings = std::fs::read_to_string(hosted.project.join("settings.gradle.kts")).unwrap();
        let manifest = without.dir.join("Cargo.toml").to_string_lossy().replace('\\', "/");
        assert!(settings.contains(&format!("File(\"{manifest}\")")), "{settings}");
        assert_eq!(hosted.activity, "com.example.no_android/com.example.no_android.MainActivity");
        std::fs::remove_dir_all(&place).unwrap();
    }

    /// The dev loop's APK without Gradle: an app with no Kotlin of its own (its Android project the one made for
    /// it, its gradlew taken away: Gradle can't run) and KompozR's bridges (KOMPOZ_ANDROID_BRIDGES, else
    /// kompoz-phone/bridges beside the tool's checkout) is built the way package builds it — signed (v2, v3),
    /// aligned, debuggable, its library for the ABI in it. (A stand-in library: the NDK's libc++_shared.so; skipped
    /// where the bridges, the SDK's aapt2 and platform or the NDK aren't here.)
    #[test]
    fn the_dev_apk_is_built_without_gradle() {
        let beside = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../kompoz-phone/bridges");
        let Some(found) = bridges::find(None).or(Some(beside)).filter(|b| b.join(bridges::INDEX).is_file()) else {
            return;
        };
        let (Ok(aapt2), Some(ndk)) = (gradle_free::aapt2(), crate::android::ndk()) else { return };
        let stand_in =
            ndk.join("toolchains/llvm/prebuilt/linux-x86_64/sysroot/usr/lib/x86_64-linux-android/libc++_shared.so");
        if gradle_free::android_jar(36).is_err() || !stand_in.is_file() {
            return;
        }
        let place = std::env::temp_dir().join(format!("kompoz-dev-apk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&place);
        std::fs::create_dir_all(place.join("my-app")).unwrap();
        let app_crate = AppCrate {
            package: "my-app".into(),
            manifest: None,
            dir: place.join("my-app"),
            workspace: place.join("my-app"),
            target_dir: place.join("target"),
            id: Some("com.example.my_app".into()),
            name: Some("My App".into()),
            version: "0.2.0".into(),
            android_manifest: None,
        };
        let app = AndroidApp::of_crate(&app_crate).unwrap();
        assert_eq!(app.project, place.join("target/kompoz/android/my-app/android"));
        std::fs::remove_file(app.project.join("gradlew")).unwrap();
        let read = Bridges::read(&found).unwrap();
        let platform = read.index.module("kompoz-platform").unwrap();
        // (KompozR without its sources in the graph: the bridges' version alone checked)
        let modules = vec![AndroidModule {
            krate: "kompoz-platform".into(),
            project: ":kompoz".into(),
            version: platform.version.clone(),
            dir: place.join("no-sources"),
        }];
        let Way::WithoutGradle(chosen) = gradle_free::way(None, &app.project, Some(&found), &modules, "dev").unwrap()
        else {
            panic!("with Gradle");
        };
        let store = place.join("debug.keystore");
        keystore::make_debug_keystore(&store).unwrap();
        let signer =
            keystore::load(&store, keystore::DEBUG_PASSWORD, Some(keystore::DEBUG_ALIAS), keystore::DEBUG_PASSWORD)
                .unwrap();
        let apk = without_gradle(&app_crate, &app, "x86_64", &stand_in, &modules, chosen, signer).unwrap();
        assert_eq!(apk, place.join("target/kompoz/android-dev/my-app/my-app-debug.apk"));
        let bytes = std::fs::read(&apk).unwrap();
        crate::android::sign::verify_apk(&bytes).unwrap();
        let names = kompoz_archive::zip::ZipReader::open(&apk).unwrap().all_names();
        for name in ["AndroidManifest.xml", "classes.dex", "resources.arsc", "lib/x86_64/libmy_app.so"] {
            assert!(names.iter().any(|n| n == name), "{name}: {names:?}");
        }
        let badging = Command::new(&aapt2).args(["dump", "badging"]).arg(&apk).output().unwrap();
        let badging = String::from_utf8_lossy(&badging.stdout);
        assert!(badging.contains("package: name='com.example.my_app'"), "{badging}");
        assert!(badging.contains("versionName='0.2.0'"), "{badging}");
        assert!(badging.contains("application-label:'My App'"), "{badging}");
        assert!(badging.contains("application-debuggable"), "{badging}");
        if let Some(tools) = crate::android::newest_build_tools(&sdk().join("build-tools")) {
            let aligned = Command::new(tools.join("zipalign")).args(["-c", "-P", "16", "4"]).arg(&apk).status();
            assert!(aligned.unwrap().success(), "zipalign -c");
        }
        std::fs::remove_dir_all(&place).unwrap();
    }

    /// By hand, the dev loop's whole build step on a real app (`KOMPOZ_DEV_ANDROID_APP=<its Cargo.toml>`, the
    /// bridges where `find` finds them; `cargo test -- --ignored a_real_app_s_dev_apk`): its library built by
    /// cargo-ndk for x86_64 and its APK without Gradle (`--no-gradle`: an error where it can't be), nothing
    /// installed.
    #[test]
    #[ignore]
    fn a_real_app_s_dev_apk() {
        let manifest = PathBuf::from(std::env::var_os("KOMPOZ_DEV_ANDROID_APP").expect("KOMPOZ_DEV_ANDROID_APP"));
        let app_crate = AppCrate::find(None, Some(&manifest), Path::new(".")).unwrap();
        let app = AndroidApp::of_crate(&app_crate).unwrap();
        let linked = crate::linked::linked(
            &app_crate.workspace,
            app_crate.manifest.as_deref(),
            &app_crate.package,
            crate::linked::ANDROID_TARGET,
        )
        .unwrap();
        let modules = crate::linked::android_modules(&linked);
        println!("modules: {:?}", modules.iter().map(|m| &m.krate).collect::<Vec<_>>());
        let how = How { gradle: Some(false), bridges: bridges::find(None), modules };
        let apk = built_apk(&app_crate, &app, "x86_64", &how).unwrap();
        crate::android::sign::verify_apk(&std::fs::read(&apk).unwrap()).unwrap();
        println!("{}", apk.display());
    }

    #[test]
    fn a_gradle_project_s_change_reinstalls() {
        let Some(workspace) = crate::framework::checkout_for_tests() else { return };
        let kotlin =
            workspace.join("crates/core/kompoz-platform/android/src/main/kotlin/dev/kompozr/KompozActivity.kt");
        assert_eq!(rebuild_for(&[kotlin]), Rebuild::Install);
        let manifest = workspace.join("examples/showcase/android/app/src/main/AndroidManifest.xml");
        assert_eq!(rebuild_for(&[manifest]), Rebuild::Install);
        // The Kotlin syntax's .kr files are the Rust's sources.
        let rust =
            [workspace.join("examples/showcase/src/main.rs"), workspace.join("examples/counter-kotlin/src/counter.kr")];
        assert_eq!(rebuild_for(&rust), Rebuild::Library);
        // (the platform's Rust for Android isn't a Gradle project's)
        assert_eq!(rebuild_for(&[workspace.join("crates/core/kompoz-platform/src/android/app.rs")]), Rebuild::Library);
    }
}
