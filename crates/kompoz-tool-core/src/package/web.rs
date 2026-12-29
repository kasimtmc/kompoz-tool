//! `kompoz package web`: the app as a static page, `<package>-<version>-web.zip` holding one folder:
//! index.html (titled with the app's name), app.js, the glue's JavaScript (kompoz.js, webgpu.js, platform.js; the
//! linked KompozR libraries' modules and libraries.js) and app.wasm — `kompoz web build`'s files, built on the
//! web's nightly (web_gpu_test.rs's toolchain). Put on any static server as it is (its paths are relative; `.wasm`
//! served as application/wasm, which servers do); it needs a browser with WebGPU. With `--threads` the folder has
//! the threaded decoding module too, decoder-threads.wasm (`kompoz web build --threads`'s; none for an app without
//! a media engine): served with `Cross-Origin-Opener-Policy: same-origin` and `Cross-Origin-Embedder-Policy:
//! require-corp` (the hosting's settings), the page is cross-origin isolated and its media decoders run on several
//! threads; served without, it plays as without the module.

use super::Options;
use super::app::App;
use crate::web::WebApp;
use kompoz_archive::write as archive;
use std::path::{Path, PathBuf};

pub(crate) fn run(root: &Path, app: &App, o: &Options, out: &Path) -> Result<Vec<PathBuf>, String> {
    let top = format!("{}-{}-web", app.package, app.version);
    let staging = out.join(format!("{}-web", app.package));
    let dist = staging.join(&top);
    let _ = std::fs::remove_dir_all(&staging);
    let web_app = WebApp {
        name: app.package.clone(),
        package: app.package.clone(),
        binary: app.bin.clone(),
        manifest: Some(app.manifest.clone()),
    };
    let release = o.profile != "dev";
    let wasm = if o.build {
        crate::web::build_wasm(root, &web_app, release)?
    } else {
        let built = app.target_dir.join("wasm32-unknown-unknown").join(if release { "release" } else { "debug" });
        built.join(format!("{}.wasm", app.bin))
    };
    crate::web::put_page(root, &web_app, &wasm, &dist)?;
    if o.build {
        crate::web::put_threads(root, &app.target_dir, &web_app, &dist, release, o.threads)?;
    } else if o.threads {
        // (the module an earlier `kompoz web build --threads` built)
        let built = crate::web::threads_built(&app.target_dir, release);
        std::fs::copy(&built, dist.join("decoder-threads.wasm")).map_err(|e| {
            let how = "--no-build --threads: the threaded module is built by `kompoz web build --threads`";
            format!("{}: {e} ({how})", built.display())
        })?;
    }
    // (the page's title the app's)
    let index = dist.join("index.html");
    let page = std::fs::read_to_string(&index).map_err(|e| format!("{}: {e}", index.display()))?;
    let titled = page.replacen(
        "<title>KompozR</title>",
        &format!("<title>{}</title>", super::desktop::xml_escaped(&app.name)),
        1,
    );
    std::fs::write(&index, titled).map_err(|e| format!("{}: {e}", index.display()))?;
    let zip = out.join(format!("{top}.zip"));
    archive::write_zip(&dist, &top, &zip)?;
    if o.check {
        // (unpacked by the system's unzip, served from there, opened in a headless browser: the script's shot)
        let checks = staging.join("check");
        let unpacked = checks.join("zip");
        super::unzip(&zip, &unpacked)?;
        let run = checks.join("run");
        let _ = std::fs::remove_dir_all(&run);
        crate::web::run_page(
            &unpacked.join(&top),
            &app.package,
            &[("KOMPOZ_SCRIPT", super::CHECK_SCRIPT)],
            &run,
            o.browser,
        )?;
        let shot = run.join("check.png");
        let picture =
            kompoz_api_index::png::decode(&std::fs::read(&shot).map_err(|e| format!("{}: {e}", shot.display()))?)?;
        println!("package: checked: the page ran in the browser, its shot {}×{}", picture.width, picture.height);
    }
    Ok(vec![zip])
}
