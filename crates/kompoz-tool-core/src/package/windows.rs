//! `kompoz package windows`: windows-dist's folder (the program with its resources checked, the files it reads
//! beside itself, Mesa's lavapipe and the Vulkan loader for computers without a driver, libmpv where it plays with
//! it (the manifest's `mpv` passed on as `--needs-mpv`/`--no-mpv`; without it, `--no-mpv` where the app's build
//! hasn't the mpv library, stage 20's linked.rs), the licenses: see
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
    crate::windows_dist::run(root, &args)?;
    let zip = out.join(format!("{top}.zip"));
    archive::write_zip(&folder, &top, &zip)?;
    if o.check {
        check(app, &zip, &top, &out.join(format!("{}-windows", app.package)).join("check"))?;
    }
    Ok(vec![zip])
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
