//! `kompoz package windows`: windows-dist's folder (the program with its resources checked, the files it reads
//! beside itself, Mesa's lavapipe and the Vulkan loader for computers without a driver, libmpv where it plays with
//! it (the manifest's `mpv` passed on as `--needs-mpv`/`--no-mpv`; without it, `--no-mpv` where the app's build
//! hasn't the mpv library, stage 20's linked.rs; with `mpv.decoders_left_out`, which no Windows libmpv of the
//! repository is built without, only `--no-mpv` or a libmpv given with `--mpv`, whose decoders are its builder's), the
//! licenses: see
//! windows_dist.rs) as `<package>-<version>-windows-<arch>.zip`, the folder at its top. Windows unpacks zips itself
//! (Explorer's "Extract all"), so nothing has to be installed to open it; the program runs from where it lands.

use super::app::App;
use super::{Options, archive};
use std::path::{Path, PathBuf};

pub(crate) fn run(root: &Path, app: &App, o: &Options, out: &Path) -> Result<Vec<PathBuf>, String> {
    let target = o.target.clone().unwrap_or_else(crate::windows_dist::default_target);
    let arch = target.split('-').next().unwrap_or_default();
    let top = format!("{}-{}-windows-{arch}", app.package, app.version);
    let folder = out.join(format!("{}-windows", app.package)).join(&top);
    let manifest = app.manifest.to_string_lossy().into_owned();
    let folder_text = folder.to_string_lossy().into_owned();
    let mut args: Vec<&str> = vec![&app.package, "--manifest-path", &manifest, "--target", &target];
    args.extend(["--profile", &o.profile, "--bin", &app.bin, "--out", &folder_text]);
    for include in &app.includes {
        args.extend(["--include", include]);
    }
    for license in &app.licenses {
        args.extend(["--license", license]);
    }
    if !o.build {
        args.push("--no-build");
    }
    // (the manifest's say, where --no-mpv isn't asked for here)
    let manifest_path = Some(app.manifest.as_path());
    let mpv = crate::linked::linked(root, manifest_path, &app.package, &target)?.has_library("mpv");
    match app.mpv.filter(|_| !o.windows.iter().any(|a| a == "--no-mpv")) {
        Some(true) => args.push("--needs-mpv"),
        Some(false) => args.push("--no-mpv"),
        None if !mpv && !o.windows.iter().any(|a| a == "--no-mpv") => args.push("--no-mpv"),
        None => {}
    }
    args.extend(o.windows.iter().map(String::as_str));
    let ships_mpv = !args.contains(&"--no-mpv") && (args.contains(&"--needs-mpv") || mpv);
    mpv_without_decoders(app, &target, ships_mpv, o.windows.iter().any(|a| a == "--mpv"))?;
    crate::windows_dist::run(root, &args)?;
    let zip = out.join(format!("{top}.zip"));
    archive::write_zip(&folder, &top, &zip)?;
    if o.check {
        check(app, &zip, &top, &out.join(format!("{}-windows", app.package)).join("check"))?;
    }
    Ok(vec![zip])
}

/// An app whose libmpv leaves codecs' decoders out (`mpv.decoders_left_out`) where its folder ships libmpv
/// (`ships`): the repository's Windows libmpv is mpv's own build, with every decoder, so it is refused — but a libmpv
/// the command line gives (`given`: `--mpv`), shipped as given, said.
fn mpv_without_decoders(app: &App, target: &str, ships: bool, given: bool) -> Result<(), String> {
    if app.mpv_decoders_left_out.is_empty() || !ships {
        return Ok(());
    }
    if given {
        println!(
            "package: the libmpv --mpv gives is shipped as given: whether it decodes {} is its build's \
             ([package.metadata.kompoz] mpv.decoders_left_out)",
            app.mpv_decoders_left_out.join(", ")
        );
        return Ok(());
    }
    Err(format!(
        "{}; --mpv <a libmpv-2.dll built without them> ships one, --no-mpv a folder without libmpv",
        crate::prebuilt::no_build_for(target, &app.mpv_decoders_left_out)
    ))
}

/// `--check`: the zip unpacked (Windows' own tar reads zips) and the program run from there headless on the
/// lavapipe it ships (`KOMPOZ_GPU_SOFTWARE=1`); on Windows only.
fn check(app: &App, zip: &Path, top: &str, dir: &Path) -> Result<(), String> {
    if !cfg!(windows) {
        println!("package: the Windows program runs only on Windows: not run here");
        return Ok(());
    }
    let unpacked = dir.join("zip");
    super::unzip(zip, &unpacked)?;
    super::run_headless(&unpacked.join(top).join(format!("{}.exe", app.bin)), &[], &dir.join("run"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::package::desktop::tests::sample_app;

    #[test]
    fn a_libmpv_without_decoders_isnt_windows() {
        let t = "x86_64-pc-windows-msvc";
        let mut app = sample_app();
        assert!(mpv_without_decoders(&app, t, true, false).is_ok());
        app.mpv_decoders_left_out = vec!["hevc".into(), "vvc".into()];
        let e = mpv_without_decoders(&app, t, true, false).unwrap_err();
        assert!(
            e.contains("no libmpv for x86_64-pc-windows-msvc is built without them") && e.contains("--no-mpv"),
            "{e}"
        );
        // (a folder without libmpv, or one the command line gives)
        assert!(mpv_without_decoders(&app, t, false, false).is_ok());
        assert!(mpv_without_decoders(&app, t, true, true).is_ok());
    }
}
