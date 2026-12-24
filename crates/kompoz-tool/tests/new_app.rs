//! `kompoz new` for real (KOMPOZ_NEW_APP_TEST=1; it builds KompozR twice over, so not in every test run): an app in
//! Kotlin's syntax and one in Rust's, KompozR taken from the checkout `KOMPOZR_SOURCE` names, each built (offline:
//! KompozR's Cargo.lock copied in) and run headless by a script that clicks its button and takes shots — the click
//! must change the picture — and the Kotlin one packaged for this platform by `kompoz package` in its folder. The apps
//! share one target directory, so KompozR's crates build once.

use std::path::{Path, PathBuf};
use std::process::Command;

fn workspace() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn lavapipe() -> Option<PathBuf> {
    let dir = Path::new("/usr/share/vulkan/icd.d");
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("lvp_icd")))
}

fn run(command: &mut Command) {
    let status = command.status().unwrap_or_else(|e| panic!("{command:?}: {e}"));
    assert!(status.success(), "{command:?}: {status}");
}

/// The app's program run headless: a shot, a click on its button, a shot; the two must differ.
fn run_headless(program: &Path, dir: &Path) {
    std::fs::create_dir_all(dir).unwrap();
    let mut command = Command::new(program);
    if cfg!(target_os = "linux")
        && std::env::var_os("VK_DRIVER_FILES").is_none()
        && let Some(icd) = lavapipe()
    {
        command.env("VK_DRIVER_FILES", icd);
    }
    if cfg!(windows) {
        command.env("KOMPOZ_GPU_SOFTWARE", "1");
    }
    // (the window 480 × 640 dp at scale 1: the button is in the middle, below the texts)
    let output = command
        .current_dir(dir)
        .env("KOMPOZ_HEADLESS", "1")
        .env("KOMPOZ_SCALE", "1")
        .env("KOMPOZ_SCRIPT", "wait 30;shot before.png;click 240 360;wait 30;shot after.png;quit")
        .output()
        .unwrap_or_else(|e| panic!("{}: {e}", program.display()));
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{}: {}\n{log}", program.display(), output.status);
    assert!(!log.contains("GPU validation"), "{log}");
    let before = std::fs::read(dir.join("before.png")).expect("the first shot");
    let after = std::fs::read(dir.join("after.png")).expect("the second shot");
    assert_ne!(before, after, "{}: the click changed nothing", program.display());
}

#[test]
fn new_apps_build_run_and_package() {
    if std::env::var_os("KOMPOZ_NEW_APP_TEST").is_none() {
        eprintln!("KOMPOZ_NEW_APP_TEST isn't set: not run (it builds KompozR)");
        return;
    }
    let Some(checkout) = std::env::var_os("KOMPOZR_SOURCE").map(PathBuf::from) else {
        panic!("KOMPOZ_NEW_APP_TEST needs KOMPOZR_SOURCE: the KompozR checkout the apps are made with");
    };
    let root = workspace();
    let target = std::env::var_os("CARGO_TARGET_DIR").map(PathBuf::from).unwrap_or_else(|| root.join("target"));
    let target = if target.is_absolute() { target } else { root.join(target) };
    let place = target.join("tmp/new-app");
    let _ = std::fs::remove_dir_all(&place);
    let kompoz = env!("CARGO_BIN_EXE_kompoz");
    let framework = format!("path:{}", checkout.display());
    for (name, syntax) in [("hello-kotlin", "--kotlin"), ("hello-rust", "--rust")] {
        run(Command::new(kompoz).args(["new", name, syntax, "--framework", &framework, "--path"]).arg(&place));
        let dir = place.join(name);
        for file in ["Cargo.toml", "Cargo.lock", "build.rs", "src/main.rs", "src/lib.rs", "icons/icon-256.png"] {
            assert!(dir.join(file).is_file(), "{name}: no {file}");
        }
        assert_eq!(dir.join("src/app.kr").is_file(), syntax == "--kotlin");
        run(Command::new(env!("CARGO"))
            .current_dir(&dir)
            .env("CARGO_TARGET_DIR", &target)
            .args(["build", "--offline", "--manifest-path"])
            .arg(dir.join("Cargo.toml")));
        let exe = if cfg!(windows) { format!("{name}.exe") } else { name.to_string() };
        run_headless(&target.join("debug").join(&exe), &place.join(format!("{name}-run")));
    }
    // (the Kotlin one packaged as its platform ships it, from its debug build: the archive alone, then checked)
    let platform = if cfg!(target_os = "linux") {
        Some(vec!["linux", "--no-appimage", "--no-flatpak"])
    } else if cfg!(target_os = "macos") {
        Some(vec!["macos", "--no-dmg"])
    } else {
        None
    };
    if let Some(args) = platform {
        run(Command::new(kompoz)
            .current_dir(place.join("hello-kotlin"))
            .env("CARGO_TARGET_DIR", &target)
            .arg("package")
            .args(args)
            .args(["--profile", "dev", "--check", "--out"])
            .arg(place.join("packages")));
    }
    let _ = std::fs::remove_dir_all(&place);
}
