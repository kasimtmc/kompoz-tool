//! `kompoz web build|serve`: an app on the web.
//!
//! - `build [--release] [--threads]`: the app built for the web (wasm32-unknown-unknown on the web's pinned nightly,
//!   std rebuilt with unwinding, as `cargo check-web`) and put with its page into `<target dir>/web/<app>/`:
//!   index.html and app.js (kompoz-platform's web/page), the glue's JavaScript (kompoz-web's kompoz.js, kompoz-gpu's
//!   webgpu.js, kompoz-platform's web.js as platform.js), app.wasm, and the JavaScript of the KompozR libraries the
//!   app links (each library's module, `<crate>.js`, listed in libraries.js, which app.js loads:
//!   [`web_libraries_of`]). The core's files come from where the app's graph has the crates (a path, a git checkout,
//!   the registry), never from a checkout of KompozR's.
//!   With `--threads` also the threaded decoding module, decoder-threads.wasm (kompoz-web-decoder built with shared
//!   memory, in `<target dir>/wasm-threads`, with the codec libraries the app links): where the page is cross-origin
//!   isolated KompozR's decoding worker loads it and decodes AV1 and VP9 on several threads. An app without a media
//!   engine (no kompoz-media) gets none: it has nothing to decode. `kompoz package web --threads` puts it in the
//!   static page's archive.
//! - `serve [--release] [--port <n>] [--threads]`: built, then served from 127.0.0.1 (8765 unless told) until
//!   stopped: open the address it prints (the page's query is the app's environment: `?KOMPOZ_SCRIPT=…&LANG=tr_TR`).
//!   With `--threads` the page is cross-origin isolated (`Cross-Origin-Opener-Policy: same-origin`,
//!   `Cross-Origin-Embedder-Policy: require-corp` on every answer), as an app's own hosting makes it. The modules
//!   are sent gzipped to a browser that takes it (`Content-Encoding: gzip`, compressed once as the server starts).
//!   A release module has no functions' names (`strip = "symbols"`).
//!
//! The app: `-p <package>[:<binary>]` of the workspace here, or `--manifest-path <Cargo.toml>`, else the current
//! folder's. The environment: browser.rs's.

use crate::browser::{Browser, json_string, percent_decoded, percent_encoded, web_toolchain, web_toolchain_ready};
use crate::project::AppCrate;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// An app of the workspace: its package and its binary.
pub(crate) struct WebApp {
    pub name: String,
    pub package: String,
    pub binary: String,
    /// Its manifest, where it was named by one (`kompoz package web --manifest-path`).
    pub manifest: Option<PathBuf>,
}

const USAGE: &str = "usage: kompoz web build|serve [-p <package>[:<binary>] | --manifest-path <Cargo.toml>] [--release] \
                     [--threads] [--port <n>]";

/// `kompoz web build|serve …` run in `cwd`.
pub fn run(cwd: &Path, args: &[&str]) -> Result<(), String> {
    let release = args.contains(&"--release");
    let threads = args.contains(&"--threads");
    let mut package: Option<&str> = None;
    let mut manifest: Option<&Path> = None;
    let mut port = 8765u16;
    let mut verb = None;
    let mut it = args.iter();
    while let Some(&arg) = it.next() {
        match arg {
            "-p" | "--package" => package = Some(it.next().ok_or("-p: a package is missing")?),
            "--manifest-path" => manifest = Some(Path::new(it.next().ok_or("--manifest-path: a path is missing")?)),
            "--port" => {
                port = it.next().and_then(|p| p.parse().ok()).ok_or("--port: a port number is missing")?;
            }
            "--release" | "--threads" => {}
            "build" | "serve" if verb.is_none() => verb = Some(arg),
            other => return Err(format!("{other}?\n{USAGE}")),
        }
    }
    let (package, binary) = match package.map(|p| p.split_once(':').unwrap_or((p, p))) {
        Some((p, b)) => (Some(p), Some(b)),
        None => (None, None),
    };
    let found = AppCrate::find(package, manifest, cwd)?;
    let app = WebApp {
        name: found.package.clone(),
        binary: binary.map(String::from).unwrap_or_else(|| found.package.clone()),
        package: found.package.clone(),
        manifest: found.manifest.clone(),
    };
    let workspace = found.workspace.clone();
    let dist = build_dist(&workspace, &found.target_dir, &app, release)?;
    put_threads(&workspace, &found.target_dir, &app, &dist, release, threads)?;
    match verb {
        Some("build") => {
            println!("web: {}", dist.display());
            Ok(())
        }
        Some("serve") => {
            let listener = TcpListener::bind(("127.0.0.1", port)).map_err(|e| format!("port {port}: {e}"))?;
            // (the modules served gzipped to a browser that takes it: compressed now, before the page asks)
            GZIP_MODULES.store(true, std::sync::atomic::Ordering::Relaxed);
            let modules = dist.clone();
            std::thread::spawn(move || {
                for name in ["app.wasm", "decoder-threads.wasm"] {
                    let _ = gzipped(&modules.join(name));
                }
            });
            println!(
                "web: http://127.0.0.1:{port}/ (stop with Ctrl+C){}",
                if threads { " — cross-origin isolated, the decoders on threads" } else { "" }
            );
            let (sender, messages) = mpsc::channel();
            let out = dist.clone();
            std::thread::spawn(move || serve_isolated(listener, dist, out, sender, None, threads));
            for message in messages {
                if let Message::Line(line) = message {
                    println!("{line}");
                }
            }
            Ok(())
        }
        _ => Err(USAGE.into()),
    }
}

/// The app built for the web; its module's path.
pub(crate) fn build_wasm(workspace: &Path, app: &WebApp, release: bool) -> Result<PathBuf, String> {
    let toolchain = web_toolchain();
    web_toolchain_ready(&toolchain)?;
    let mut cargo = Command::new("cargo");
    cargo
        .current_dir(app.manifest.as_deref().and_then(Path::parent).unwrap_or(workspace))
        .env_remove("RUSTUP_TOOLCHAIN")
        .env_remove("CARGO")
        // (No debug info: a module's size is limited, the showcase's with it is over a gigabyte.)
        .env("CARGO_PROFILE_DEV_DEBUG", "false")
        .env("CARGO_PROFILE_RELEASE_DEBUG", "false")
        // (A release module without its functions' names either — the `name` section, a quarter of the showcase's
        // module, which only a stack trace reads: `wasm-function[…]` there instead —; a debug build's keeps them.)
        .env("CARGO_PROFILE_RELEASE_STRIP", "symbols")
        .arg(format!("+{toolchain}"))
        .args(["build", "-p", &app.package, "--bin", &app.binary, "--message-format=json-render-diagnostics"])
        .args(["--target", "wasm32-unknown-unknown", "-Zbuild-std=std,panic_unwind", "--config"])
        .arg("target.wasm32-unknown-unknown.rustflags = ['-Cpanic=unwind', '-Cllvm-args=-wasm-use-legacy-eh=false']")
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit());
    if release {
        cargo.arg("--release");
    }
    if let Some(manifest) = &app.manifest {
        cargo.arg("--manifest-path").arg(manifest);
    }
    println!("web: building {} for the web ({toolchain})", app.name);
    artifact(cargo, "web: the web build")
}

/// What cargo built (its JSON's last executable).
pub(crate) fn artifact(mut cargo: Command, what: &str) -> Result<PathBuf, String> {
    let mut child = cargo.spawn().map_err(|e| format!("cargo: {e}"))?;
    let stdout = child.stdout.take().ok_or("cargo's output")?;
    let mut built = None;
    for line in BufReader::new(stdout).lines().map_while(Result::ok) {
        if line.contains("\"reason\":\"compiler-artifact\"")
            && let Some(path) = json_string(&line, "executable")
        {
            built = Some(PathBuf::from(path));
        }
    }
    let status = child.wait().map_err(|e| format!("cargo: {e}"))?;
    if !status.success() {
        return Err(format!("{what} failed"));
    }
    built.ok_or_else(|| format!("{what}: cargo named no program"))
}

/// The page's files, with the module: `<target dir>/web/<app>/`.
pub(crate) fn build_dist(workspace: &Path, target_dir: &Path, app: &WebApp, release: bool) -> Result<PathBuf, String> {
    let wasm = build_wasm(workspace, app, release)?;
    let dist = dist_of(target_dir, app);
    put_page(workspace, app, &wasm, &dist)?;
    Ok(dist)
}

/// Where the page of `app` is put: `<target dir>/web/<app>/`.
pub(crate) fn dist_of(target_dir: &Path, app: &WebApp) -> PathBuf {
    target_dir.join("web").join(&app.name)
}

/// (stage 18) How the threaded decoding module is built: wasm32 with shared memory (`atomics`, `bulk-memory`; the
/// memory imported, shared, at most 2 GiB) — std rebuilt with it —, and what each thread's Worker sets exported (its
/// stack pointer, its thread-locals' initialization and their size and alignment).
const THREADS_RUSTFLAGS: [&str; 10] = [
    "-Cpanic=unwind",
    "-Cllvm-args=-wasm-use-legacy-eh=false",
    "-Ctarget-feature=+atomics,+bulk-memory,+mutable-globals",
    "-Clink-arg=--shared-memory",
    "-Clink-arg=--import-memory",
    "-Clink-arg=--max-memory=2147483648",
    "-Clink-arg=--export=__stack_pointer",
    "-Clink-arg=--export=__wasm_init_tls",
    "-Clink-arg=--export=__tls_size",
    "-Clink-arg=--export=__tls_align",
];

/// The flags the threaded module is built with: those of `RUSTFLAGS` (a CI's `-D warnings`), then its own. (Given
/// as `CARGO_ENCODED_RUSTFLAGS`: a `RUSTFLAGS` set replaces a configuration's `target.….rustflags` altogether — the
/// module was then built without shared memory.)
fn threads_rustflags(rustflags: Option<&str>) -> String {
    let mut flags: Vec<&str> = rustflags.map(|f| f.split_whitespace().collect()).unwrap_or_default();
    flags.extend(THREADS_RUSTFLAGS);
    flags.join("\x1f")
}

/// (stage 18) With `threads`, the threaded decoding module (kompoz-web-decoder, built with shared memory in
/// `<target dir>/wasm-threads`: its own std) put into `dist` as decoder-threads.wasm, which a cross-origin isolated
/// page's decoding worker loads; without, one an earlier build put there taken away. The module is built of what the
/// app links ([`threads_module`]): kompoz-web-decoder from the KompozR the app's graph has kompoz-media from, with
/// the codec libraries the app links (its features of their names: the worker decodes what the app's own module
/// decodes); an app without a media engine gets none (it has nothing to decode on threads).
pub(crate) fn put_threads(
    workspace: &Path,
    target_dir: &Path,
    app: &WebApp,
    dist: &Path,
    release: bool,
    threads: bool,
) -> Result<(), String> {
    let to = dist.join("decoder-threads.wasm");
    let _ = std::fs::remove_file(&to);
    if !threads {
        return Ok(());
    }
    let linked = crate::linked::linked(workspace, app.manifest.as_deref(), &app.package, crate::linked::WEB_TARGET)?;
    let Some(module) = threads_module(&linked)? else {
        println!("web: --threads: {} links no media engine (kompoz-media): no threaded decoding module", app.name);
        return Ok(());
    };
    for codec in &module.left_out {
        println!(
            "web: --threads: this KompozR's threaded decoding module has no {codec}: the page decodes it on one thread"
        );
    }
    let toolchain = web_toolchain();
    web_toolchain_ready(&toolchain)?;
    let mut cargo = Command::new("cargo");
    cargo
        .current_dir(workspace)
        .env_remove("RUSTUP_TOOLCHAIN")
        .env_remove("CARGO")
        .env("CARGO_PROFILE_DEV_DEBUG", "false")
        .env("CARGO_PROFILE_RELEASE_DEBUG", "false")
        .env_remove("RUSTFLAGS")
        .env("CARGO_ENCODED_RUSTFLAGS", threads_rustflags(std::env::var("RUSTFLAGS").ok().as_deref()))
        .arg(format!("+{toolchain}"))
        .args(["build", "--lib", "--target", "wasm32-unknown-unknown", "-Zbuild-std=std,panic_unwind"])
        // (its own manifest, in the KompozR checkout the app's graph has: it is no dependency of the app's)
        .arg("--manifest-path")
        .arg(&module.manifest)
        .arg("--target-dir")
        .arg(target_dir.join("wasm-threads"));
    if !module.codecs.is_empty() {
        cargo.args(["--features", &module.codecs.join(",")]);
    }
    if release {
        cargo.arg("--release");
    }
    println!("web: building the threaded decoding module ({toolchain}; codecs: {})", module.codecs.join(", "));
    let status = cargo.status().map_err(|e| format!("cargo: {e}"))?;
    if !status.success() {
        return Err("web: the threaded decoding module's build failed".into());
    }
    let built = threads_built(target_dir, release);
    std::fs::copy(&built, &to).map_err(|e| format!("{}: {e}", built.display()))?;
    Ok(())
}

/// Where [`put_threads`] builds the threaded decoding module (`kompoz package web --threads --no-build` takes it
/// from there).
pub(crate) fn threads_built(target_dir: &Path, release: bool) -> PathBuf {
    target_dir
        .join("wasm-threads/wasm32-unknown-unknown")
        .join(if release { "release" } else { "debug" })
        .join("kompoz_web_decoder.wasm")
}

/// What an app's threaded decoding module is built of.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ThreadsModule {
    /// kompoz-web-decoder's manifest.
    pub manifest: PathBuf,
    /// The codec libraries the app links that the module has (its features).
    pub codecs: Vec<String>,
    /// Those it links that this KompozR's module has no feature of.
    pub left_out: Vec<String>,
}

/// The threaded decoding module of an app whose crates are `linked`: kompoz-web-decoder beside its kompoz-media (the
/// same KompozR checkout: a path's or a Git dependency's), with the codec libraries it links
/// (`kompoz-media-codec-<family>`, not the codecs' contract) that the module names. None: the app links no
/// kompoz-media. An error where kompoz-web-decoder isn't beside it.
pub(crate) fn threads_module(linked: &crate::linked::Linked) -> Result<Option<ThreadsModule>, String> {
    let Some(media) = linked.crates.iter().find(|c| c.name == "kompoz-media") else { return Ok(None) };
    let manifest = media.dir.parent().unwrap_or(&media.dir).join("kompoz-web-decoder/Cargo.toml");
    let text = std::fs::read_to_string(&manifest).map_err(|_| {
        format!(
            "web: --threads: no kompoz-web-decoder beside kompoz-media ({}): the threaded decoding module is built \
             from the KompozR checkout the app takes kompoz-media from (a path or a Git dependency)",
            media.dir.display()
        )
    })?;
    let mut codecs: Vec<String> = linked
        .crates
        .iter()
        .map(|c| c.name.replace('_', "-"))
        .filter(|n| n.starts_with("kompoz-media-codec-"))
        .collect();
    codecs.sort();
    codecs.dedup();
    // (a feature of the module: its optional dependency of that name)
    let named = |codec: &str| text.lines().any(|l| l.split('=').next().is_some_and(|k| k.trim() == codec));
    let (codecs, left_out) = codecs.into_iter().partition(|c| named(c));
    Ok(Some(ThreadsModule { manifest, codecs, left_out }))
}

/// The page's files and the module `wasm` of `app` put into `dist`: everything the page is, served from one folder —
/// the core's (index.html, app.js, the glue, platform.js) and the JavaScript of the KompozR libraries the app links
/// (stage 20: [`web_libraries_of`]), listed in libraries.js, which app.js loads.
pub(crate) fn put_page(workspace: &Path, app: &WebApp, wasm: &Path, dist: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dist).map_err(|e| format!("{}: {e}", dist.display()))?;
    let linked = crate::linked::linked(workspace, app.manifest.as_deref(), &app.package, crate::linked::WEB_TARGET)?;
    // (the core's files: where the app's graph has its crates)
    let dir_of = |name: &str| {
        linked.crates.iter().find(|c| c.name == name).map(|c| c.dir.clone()).ok_or_else(|| {
            format!(
                "{}: {name} isn't in its graph for the web (an app of KompozR's has it through kompoz)",
                app.package
            )
        })
    };
    let (platform, web, gpu) = (dir_of("kompoz-platform")?, dir_of("kompoz-web")?, dir_of("kompoz-gpu")?);
    let page = platform.join("src/web/page");
    for (from, to) in [
        (page.join("index.html"), "index.html"),
        (page.join("app.js"), "app.js"),
        (web.join("js/kompoz.js"), "kompoz.js"),
        (gpu.join("src/device/webgpu/webgpu.js"), "webgpu.js"),
        (platform.join("src/web/web.js"), "platform.js"),
        (wasm.to_path_buf(), "app.wasm"),
    ] {
        std::fs::copy(&from, dist.join(to)).map_err(|e| format!("{}: {e}", from.display()))?;
    }
    let libraries = web_libraries_of(&linked);
    for library in &libraries {
        for (from, to) in std::iter::once((&library.module, library.module_name())).chain(
            library
                .files
                .iter()
                .map(|f| (f, f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())),
        ) {
            std::fs::copy(from, dist.join(&to)).map_err(|e| format!("{}: {e}", from.display()))?;
        }
    }
    let list = libraries_js(&libraries);
    std::fs::write(dist.join("libraries.js"), list).map_err(|e| format!("{}: {e}", dist.display()))?;
    Ok(())
}

/// A KompozR library's JavaScript on the web (its manifest's `[package.metadata.kompoz.web]`): its module (`module`,
/// a part of the page's glue: its `imports(glue)` the module's imports of its own) and the files served beside it
/// (`files`: a worker's script, …).
#[derive(Debug, PartialEq)]
pub(crate) struct WebLibrary {
    pub crate_name: String,
    pub module: PathBuf,
    pub files: Vec<PathBuf>,
}

impl WebLibrary {
    /// The name its module is served by: `<crate>.js`.
    fn module_name(&self) -> String {
        format!("{}.js", self.crate_name)
    }
}

/// The KompozR libraries with JavaScript of their own among an app's crates for wasm32-unknown-unknown (linked.rs:
/// its own graph, its features as its manifest enables them), each whose manifest names a web module, in the order
/// the graph meets them (a library before those it links).
pub(crate) fn web_libraries_of(linked: &crate::linked::Linked) -> Vec<WebLibrary> {
    linked
        .crates
        .iter()
        .filter_map(|c| {
            Some(WebLibrary { crate_name: c.name.clone(), module: c.web_module.clone()?, files: c.web_files.clone() })
        })
        .collect()
}

/// libraries.js: the page's list of the libraries' modules (app.js adds each one's `imports` to the glue's parts).
pub(crate) fn libraries_js(libraries: &[WebLibrary]) -> String {
    let mut out = String::from(
        "// The KompozR libraries' JavaScript the app links (written by `kompoz web`: each library's module, a part\n\
         // of the page's glue).\n",
    );
    for (i, l) in libraries.iter().enumerate() {
        out.push_str(&format!("import * as library{i} from \"./{}\";\n", l.module_name()));
    }
    let names: Vec<String> = (0..libraries.len()).map(|i| format!("library{i}")).collect();
    out.push_str(&format!("export const libraries = [{}];\n", names.join(", ")));
    out
}

/// What the page sends.
pub(crate) enum Message {
    Line(String),
    Done(i64),
}

/// Serves `dist`'s files and takes what the page sends (its log, its files into `out`, its end).
fn serve(listener: TcpListener, dist: PathBuf, out: PathBuf, messages: mpsc::Sender<Message>) {
    serve_with(listener, dist, out, messages, None)
}

/// (stage 16 T1) `cargo xtask dev web`'s server: the page's files, and the builds it reloads at
/// (`/kompoz-dev/build`, which the page served with [`DEV_RELOAD`] asks for).
pub(crate) fn serve_with(
    listener: TcpListener,
    dist: PathBuf,
    out: PathBuf,
    messages: mpsc::Sender<Message>,
    dev: Option<std::sync::Arc<DevBuilds>>,
) {
    serve_isolated(listener, dist, out, messages, dev, false)
}

/// [`serve_with`], the page cross-origin isolated where `isolated` (stage 18: COOP and COEP on every answer, as
/// `crossOriginIsolated` needs: the decoding worker's threaded module then loads).
pub(crate) fn serve_isolated(
    listener: TcpListener,
    dist: PathBuf,
    out: PathBuf,
    messages: mpsc::Sender<Message>,
    dev: Option<std::sync::Arc<DevBuilds>>,
    isolated: bool,
) {
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        // (with `dev`, a request each on its own thread: the page's ask waits for the next build)
        let (dist, out, messages, dev) = (dist.clone(), out.clone(), messages.clone(), dev.clone());
        let threaded = dev.is_some() || isolated;
        let run = move || {
            let end = stream.try_clone().ok();
            if let Err(why) = answer(stream, &dist, &out, &messages, dev.as_deref(), isolated)
                && !matches!(why.kind(), std::io::ErrorKind::BrokenPipe | std::io::ErrorKind::ConnectionReset)
            {
                let _ = messages.send(Message::Line(format!("web: a request failed: {why}")));
            }
            if let Some(end) = end {
                end_connection(&end);
            }
        };
        if threaded {
            std::thread::spawn(run);
        } else {
            run();
        }
    }
}

/// A connection answered, ended the way a peer expects: the answer's end said (`shutdown(Write)`: a FIN) and what the
/// peer still sends read away (for a second at most) before the socket closes.
///
/// (Windows: std's `accept` gives an inheritable socket, so a process another thread starts meanwhile, a parallel
/// test's command, holds it too; closing ours then sent nothing, and that process' exit closed it abortively: a reset
/// instead of the answer's end, `os error 10054`. Unread bytes at close reset it as well. The shutdown ends the
/// connection whoever else holds the socket.)
pub(crate) fn end_connection(stream: &TcpStream) {
    let mut stream = stream;
    let _ = stream.flush();
    let _ = stream.shutdown(std::net::Shutdown::Write);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
    let _ = std::io::copy(&mut stream.take(1 << 20), &mut std::io::sink());
}

/// (stage 16 T1) What `cargo xtask dev web` has built: the page reloads when the number changes (the app's state
/// kept in the tab's sessionStorage across it, as a reload keeps it); a failed build is told to its console.
#[derive(Default)]
pub(crate) struct DevBuilds {
    pub build: std::sync::atomic::AtomicU64,
    pub failed: std::sync::atomic::AtomicBool,
}

/// (stage 16 T1) What the dev server adds to the page: it asks for the build it was loaded at, then waits for
/// another (each answer at most 20 s later), and reloads then.
pub(crate) const DEV_RELOAD: &str = r#"<script>
(() => {
    let loaded = null;
    let told = false;
    const ask = async () => {
        try {
            const r = await fetch(`/kompoz-dev/build?since=${loaded ?? -1}`, { cache: "no-store" });
            const { build, failed } = await r.json();
            if (loaded === null) loaded = build;
            else if (build !== loaded) { location.reload(); return; }
            if (failed && !told) console.warn("kompoz dev: the last build failed (its errors are in the terminal)");
            told = failed;
        } catch {
            await new Promise((resolve) => setTimeout(resolve, 1000));
        }
        ask();
    };
    ask();
})();
</script>"#;

fn content_type(path: &str) -> &'static str {
    match path.rsplit('.').next() {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript",
        Some("wasm") => "application/wasm",
        Some("png") => "image/png",
        Some("json") => "application/json",
        _ => "application/octet-stream",
    }
}

fn answer(
    mut stream: TcpStream,
    dist: &Path,
    out: &Path,
    messages: &mpsc::Sender<Message>,
    dev: Option<&DevBuilds>,
    isolated: bool,
) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request = String::new();
    reader.read_line(&mut request)?;
    let mut length = 0usize;
    let mut takes_gzip = false;
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header)? == 0 || header.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':') {
            if name.eq_ignore_ascii_case("content-length") {
                length = value.trim().parse().unwrap_or(0);
            } else if name.eq_ignore_ascii_case("accept-encoding") {
                takes_gzip = value.split(',').any(|c| c.split(';').next().is_some_and(|c| c.trim() == "gzip"));
            }
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    let mut parts = request.split_whitespace();
    let (method, target) = (parts.next().unwrap_or(""), parts.next().unwrap_or("/"));
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    // (stage 18) A cross-origin isolated page's: its own answers and its workers' scripts, every one
    let isolation = if isolated {
        "Cross-Origin-Opener-Policy: same-origin\r\nCross-Origin-Embedder-Policy: require-corp\r\n"
    } else {
        ""
    };
    let respond = |stream: &mut TcpStream, status: &str, kind: &str, content: &[u8]| -> std::io::Result<()> {
        write!(
            stream,
            "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\n\
             {isolation}Connection: close\r\n\r\n",
            content.len()
        )?;
        stream.write_all(content)
    };
    match method {
        "GET" if path == "/kompoz-dev/build" && dev.is_some() => {
            use std::sync::atomic::Ordering;
            let dev = dev.expect("the dev server's builds");
            let since: i64 =
                query.split('&').find_map(|p| p.strip_prefix("since=")).and_then(|v| v.parse().ok()).unwrap_or(-1);
            // (an answer at once for the page's first ask; else once the build changes, or after 20 s)
            let until = Instant::now() + Duration::from_secs(20);
            while since >= 0 && dev.build.load(Ordering::SeqCst) as i64 == since && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(100));
            }
            let body = format!(
                "{{\"build\":{},\"failed\":{}}}",
                dev.build.load(Ordering::SeqCst),
                dev.failed.load(Ordering::SeqCst)
            );
            respond(&mut stream, "200 OK", "application/json", body.as_bytes())
        }
        // (a probe of a URL's: the media player's, telling a server that answers from one that doesn't)
        "HEAD" => respond(&mut stream, "200 OK", "text/plain", b""),
        "GET" => {
            let name = if path == "/" { "index.html" } else { path.trim_start_matches('/') };
            // (Only the page's own files, by name.)
            if name.contains('/') || name.contains("..") {
                return respond(&mut stream, "404 Not Found", "text/plain", b"not here");
            }
            match std::fs::read(dist.join(name)) {
                // (the dev server's page: reloaded at each build)
                Ok(content) if dev.is_some() && name == "index.html" => {
                    let page = String::from_utf8_lossy(&content);
                    let page = match page.rfind("</body>") {
                        Some(at) => format!("{}{DEV_RELOAD}\n{}", &page[..at], &page[at..]),
                        None => format!("{page}{DEV_RELOAD}\n"),
                    };
                    respond(&mut stream, "200 OK", content_type(name), page.as_bytes())
                }
                // (`web serve`'s modules gzipped where the browser takes it: a fifth of the bytes to send)
                Ok(_)
                    if takes_gzip
                        && name.ends_with(".wasm")
                        && GZIP_MODULES.load(std::sync::atomic::Ordering::Relaxed)
                        && let Some(packed) = gzipped(&dist.join(name)) =>
                {
                    write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Type: {}\r\nContent-Encoding: gzip\r\nVary: Accept-Encoding\r\n\
                         Content-Length: {}\r\nCache-Control: no-store\r\n{isolation}Connection: close\r\n\r\n",
                        content_type(name),
                        packed.len()
                    )?;
                    stream.write_all(&packed)
                }
                Ok(content) => respond(&mut stream, "200 OK", content_type(name), &content),
                Err(_) => respond(&mut stream, "404 Not Found", "text/plain", b"not here"),
            }
        }
        "POST" => {
            match path {
                "/log" => {
                    let _ = messages.send(Message::Line(String::from_utf8_lossy(&body).into_owned()));
                }
                "/file" => {
                    // (Saved by its name alone, in the output directory.)
                    let named = query.split('&').find_map(|p| p.strip_prefix("path=")).map(percent_decoded);
                    if let Some(name) = named.as_deref().and_then(|p| Path::new(p).file_name()) {
                        std::fs::write(out.join(name), &body)?;
                    }
                }
                "/done" => {
                    let text = String::from_utf8_lossy(&body);
                    let code = text
                        .split_once("\"code\":")
                        .and_then(|(_, rest)| {
                            rest.trim()
                                .chars()
                                .take_while(|c| c.is_ascii_digit() || *c == '-')
                                .collect::<String>()
                                .parse()
                                .ok()
                        })
                        .unwrap_or(1);
                    respond(&mut stream, "204 No Content", "text/plain", b"")?;
                    let _ = messages.send(Message::Done(code));
                    return Ok(());
                }
                _ => return respond(&mut stream, "404 Not Found", "text/plain", b"not here"),
            }
            respond(&mut stream, "204 No Content", "text/plain", b"")
        }
        _ => respond(&mut stream, "405 Method Not Allowed", "text/plain", b""),
    }
}

/// Whether the server gzips the modules it serves (`web serve`'s: a page loaded over a network; the tests' and the dev
/// server's, on this machine, send them as they are).
static GZIP_MODULES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The file at `path` gzipped (RFC 1952: miniz_oxide's deflate, level 6), kept while it stays as it was (its size and
/// time); none where it can't be read. One at a time: a request waits for the compression under way.
fn gzipped(path: &Path) -> Option<std::sync::Arc<Vec<u8>>> {
    type Packed = (PathBuf, u64, std::time::SystemTime, std::sync::Arc<Vec<u8>>);
    static PACKED: std::sync::Mutex<Vec<Packed>> = std::sync::Mutex::new(Vec::new());
    let mut packed = PACKED.lock().unwrap_or_else(|e| e.into_inner());
    let meta = std::fs::metadata(path).ok()?;
    let (len, time) = (meta.len(), meta.modified().ok()?);
    if let Some((_, _, _, bytes)) = packed.iter().find(|(p, l, t, _)| p == path && *l == len && *t == time) {
        return Some(bytes.clone());
    }
    let content = std::fs::read(path).ok()?;
    let bytes = std::sync::Arc::new(gzip(&content));
    packed.retain(|(p, ..)| p != path);
    packed.push((path.to_path_buf(), len, time, bytes.clone()));
    Some(bytes)
}

/// `data` as a gzip member (RFC 1952): its header (no name, no time), the deflated data, its CRC-32 and its size.
fn gzip(data: &[u8]) -> Vec<u8> {
    let mut out = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 0xff];
    out.extend_from_slice(&miniz_oxide::deflate::compress_to_vec(data, 6));
    out.extend_from_slice(&kompoz_api_index::png::crc32(data).to_le_bytes());
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out
}

/// The page `dist` (its own files at the top, as a static server serves them) opened in a headless browser with
/// `env` as its query and reporting (`KOMPOZ_WEB_REPORT=1`): its log followed until the app ends (well: `Ok`), the
/// files it writes (its script's shots) landing in `dir`. The browser stopped at the end, whatever it was.
pub(crate) fn run_page(
    dist: &Path,
    name: &str,
    env: &[(&str, &str)],
    dir: &Path,
    engine: Browser,
) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| format!("the server: {e}"))?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let (sender, messages) = mpsc::channel();
    let (dist, out) = (dist.to_path_buf(), dir.to_path_buf());
    std::thread::spawn(move || serve(listener, dist, out, sender));
    let mut query: Vec<String> = env.iter().map(|(n, v)| format!("{n}={}", percent_encoded(v))).collect();
    query.push("KOMPOZ_WEB_REPORT=1".into());
    let url = format!("http://127.0.0.1:{port}/?{}", query.join("&"));
    watch_page(name, &url, messages, dir, engine, false)
}

/// A page's log read for a browser without WebGPU (WebKit on Linux; Safari before 26): the app can't start there,
/// and its page must say why (app.js's `stopped`, sent as a `page: ` line).
#[derive(Default)]
struct NoWebGpu {
    seen: bool,
    said: bool,
}

impl NoWebGpu {
    fn see(&mut self, line: &str) {
        self.seen |= line.starts_with("kompoz: no WebGPU: ");
        self.said |= line.starts_with("page: This browser can't show this app: it has no WebGPU");
    }

    /// Why the app didn't run, where it was this.
    fn why(&self, engine: Browser) -> Option<String> {
        self.seen.then(|| {
            let said = if self.said { "the page says why" } else { "and the page doesn't say why" };
            format!("{} has no WebGPU here: the app can't start ({said})", engine.name())
        })
    }
}

fn watch_page(
    name: &str,
    url: &str,
    messages: mpsc::Receiver<Message>,
    dir: &Path,
    engine: Browser,
    gpu: bool,
) -> Result<(), String> {
    let mut browser = engine.open(dir, url, gpu)?;
    println!("web: {name} in {}: {url}", engine.name());
    let timeout = std::env::var("KOMPOZ_WEB_TIMEOUT").ok().and_then(|s| s.parse().ok()).unwrap_or(900u64);
    let deadline = Instant::now() + Duration::from_secs(timeout);
    let mut validation = false;
    let mut no_webgpu = NoWebGpu::default();
    let result = loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break Err(format!("web test: {name} didn't end in {timeout} s"));
        }
        match messages.recv_timeout(left.min(Duration::from_secs(1))) {
            Ok(Message::Line(line)) => {
                no_webgpu.see(&line);
                validation |= line.contains("GPU validation") || line.contains("WebGPU:");
                println!("  {line}");
            }
            Ok(Message::Done(0)) => break Ok(()),
            Ok(Message::Done(code)) => {
                break Err(match no_webgpu.why(engine) {
                    Some(why) => format!("web test: {name}: {why}"),
                    None => format!("web test: {name} ended with {code}"),
                });
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if let Ok(Some(status)) = browser.try_wait() {
                    break Err(format!(
                        "web test: the browser exited ({status}) (its output: {})",
                        dir.join("browser.log").display()
                    ));
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break Err("web test: the server stopped".into()),
        }
    };
    let _ = browser.kill();
    let _ = browser.wait();
    result?;
    if validation {
        return Err(format!("web test: {name}: WebGPU reported errors (above)"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_page_loads_the_linked_libraries_javascript() {
        // (the app's graph as `cargo tree` lists it: a dev-dependency's crate, kompoz-test, isn't there)
        let metadata = r#"{"packages":[
                {"id":"app 0.1","name":"app","version":"0.1.0","manifest_path":"/w/app/Cargo.toml","metadata":null},
                {"id":"media 0.1","name":"kompoz-media","version":"0.1.0","manifest_path":"/w/media/Cargo.toml",
                 "metadata":{"kompoz":{"web":{"module":"src/web/media.js","files":["src/web/decoder-worker.js"]}}}},
                {"id":"session 0.1","name":"kompoz-media-session","version":"0.1.0",
                 "manifest_path":"/w/session/Cargo.toml","metadata":{"kompoz":{"web":{"module":"src/web/session.js"}}}},
                {"id":"test 0.1","name":"kompoz-test","version":"0.1.0","manifest_path":"/w/test/Cargo.toml",
                 "metadata":{"kompoz":{"web":{"module":"t.js"}}}},
                {"id":"core 0.1","name":"kompoz-platform","version":"0.1.0","manifest_path":"/w/core/Cargo.toml",
                 "metadata":null}]}"#;
        let tree = "app v0.1.0 (/w/app)\nkompoz-media v0.1.0 (/w/media)\nkompoz-media-session v0.1.0 (/w/session)\n\
                    kompoz-platform v0.1.0 (/w/core)\nkompoz-platform v0.1.0 (/w/core) (*)\n";
        let linked = crate::linked::linked_of(metadata, tree, &crate::libraries::Table::default()).unwrap();
        let found = super::web_libraries_of(&linked);
        // (linked through another library too; a dev-dependency's not)
        assert_eq!(
            found,
            [
                super::WebLibrary {
                    crate_name: "kompoz-media".into(),
                    module: "/w/media/src/web/media.js".into(),
                    files: vec!["/w/media/src/web/decoder-worker.js".into()],
                },
                super::WebLibrary {
                    crate_name: "kompoz-media-session".into(),
                    module: "/w/session/src/web/session.js".into(),
                    files: vec![],
                },
            ]
        );
        assert_eq!(
            super::libraries_js(&found).lines().skip(2).collect::<Vec<_>>(),
            [
                r#"import * as library0 from "./kompoz-media.js";"#,
                r#"import * as library1 from "./kompoz-media-session.js";"#,
                "export const libraries = [library0, library1];",
            ]
        );
        assert!(super::web_libraries_of(&crate::linked::Linked::default()).is_empty());
    }

    use super::*;

    #[test]
    fn the_threaded_module_keeps_its_shared_memory_under_a_ci_s_rustflags() {
        // (a CI's RUSTFLAGS kept, the module's own after them: a RUSTFLAGS would replace a configuration's)
        let flags = threads_rustflags(Some("-D warnings"));
        let flags: Vec<&str> = flags.split('\x1f').collect();
        assert_eq!(&flags[..2], ["-D", "warnings"]);
        assert!(flags.contains(&"-Clink-arg=--shared-memory") && flags.contains(&"-Clink-arg=--import-memory"));
        assert_eq!(threads_rustflags(None).split('\x1f').count(), THREADS_RUSTFLAGS.len());
        assert_eq!(threads_rustflags(Some("  ")).split('\x1f').count(), THREADS_RUSTFLAGS.len());
    }

    /// The threaded decoding module of an app: kompoz-web-decoder beside its kompoz-media, with the codec libraries
    /// it links that the module has a feature of (the contract, kompoz-media-codec, is none); none without
    /// kompoz-media; an error where the checkout has no kompoz-web-decoder.
    #[test]
    fn the_threaded_module_is_built_of_the_apps_media_and_codecs() {
        use kompoz_api_index::linked::LinkedCrate;
        let root = std::env::temp_dir().join(format!("kompoz-threads-module-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let libs = root.join("crates/libs");
        std::fs::create_dir_all(libs.join("kompoz-web-decoder")).unwrap();
        std::fs::write(
            libs.join("kompoz-web-decoder/Cargo.toml"),
            "[package]\nname = \"kompoz-web-decoder\"\n\n[dependencies]\nkompoz-media = { path = \"../kompoz-media\" }\n\
             kompoz-media-codec-av1 = { path = \"../kompoz-media-codec-av1\", optional = true }\n\
             kompoz-media-codec-vpx = { path = \"../kompoz-media-codec-vpx\", optional = true }\n",
        )
        .unwrap();
        let krate = |name: &str| LinkedCrate {
            name: name.into(),
            version: "0.5.0".into(),
            dir: libs.join(name),
            library: None,
            web_module: None,
            web_files: Vec::new(),
            android: None,
            prebuilt: Vec::new(),
            system: Vec::new(),
        };
        let linked = |names: &[&str]| crate::linked::Linked { crates: names.iter().map(|n| krate(n)).collect() };
        let app = linked(&[
            "app",
            "kompoz-media",
            "kompoz-media-codec",
            "kompoz-media-codec-vpx",
            "kompoz-media-codec-av1",
            "kompoz-media-codec-mp4ish",
        ]);
        assert_eq!(
            threads_module(&app).unwrap(),
            Some(ThreadsModule {
                manifest: libs.join("kompoz-web-decoder/Cargo.toml"),
                codecs: vec!["kompoz-media-codec-av1".into(), "kompoz-media-codec-vpx".into()],
                left_out: vec!["kompoz-media-codec-mp4ish".into()],
            })
        );
        assert_eq!(threads_module(&linked(&["app", "kompoz-platform"])).unwrap(), None);
        std::fs::remove_dir_all(libs.join("kompoz-web-decoder")).unwrap();
        let error = threads_module(&linked(&["app", "kompoz-media"])).unwrap_err();
        assert!(error.contains("no kompoz-web-decoder beside kompoz-media"), "{error}");
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(
            threads_built(Path::new("/t"), true),
            Path::new("/t/wasm-threads/wasm32-unknown-unknown/release/kompoz_web_decoder.wasm")
        );
    }

    #[test]
    fn a_module_gzipped_inflates_back_with_its_crc_and_size() {
        let data: Vec<u8> = (0..100_000u32).map(|i| (i * 7 % 251) as u8).collect();
        let packed = gzip(&data);
        assert_eq!(&packed[..4], &[0x1f, 0x8b, 8, 0]);
        let n = packed.len();
        let body = &packed[10..n - 8];
        assert_eq!(miniz_oxide::inflate::decompress_to_vec(body).unwrap(), data);
        assert_eq!(packed[n - 8..n - 4], kompoz_api_index::png::crc32(&data).to_le_bytes());
        assert_eq!(packed[n - 4..], (data.len() as u32).to_le_bytes());
        assert!(n < data.len() / 4);
    }

    #[test]
    fn a_browser_is_chosen_by_its_flag() {
        assert_eq!(Browser::of(&["test"]), Ok(Browser::Chrome));
        assert_eq!(Browser::of(&["test", "--firefox"]), Ok(Browser::Firefox));
        assert_eq!(Browser::of(&["--webkit", "counter"]), Ok(Browser::WebKit));
        assert!(Browser::of(&["--webkit", "--firefox"]).is_err());
    }

    #[test]
    fn no_webgpu_is_told_with_whether_the_page_said_why() {
        let mut log = NoWebGpu::default();
        log.see("kompoz: the app started");
        assert_eq!(log.why(Browser::WebKit), None);
        log.see("kompoz: no WebGPU: this browser has no WebGPU (navigator.gpu)");
        assert_eq!(
            log.why(Browser::WebKit).as_deref(),
            Some("WebKit has no WebGPU here: the app can't start (and the page doesn't say why)")
        );
        log.see("page: This browser can't show this app: it has no WebGPU, which the app draws with (…).");
        assert_eq!(
            log.why(Browser::WebKit).as_deref(),
            Some("WebKit has no WebGPU here: the app can't start (the page says why)")
        );
    }
}
