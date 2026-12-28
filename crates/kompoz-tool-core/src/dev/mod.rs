//! `kompoz dev`: hot restart. The app's sources are watched ([`watch`]); each time they change (a burst of
//! changes debounced into one) the app is rebuilt and, if the build succeeds, the running app ends as its user
//! closing it would and the new build starts in its place, with the state it saved (Compose's saved state:
//! `remember_saveable`, `rememberSaveable`, a ViewModel's `SavedStateHandle`, the navigation's back stack) and its
//! window where it was. A failed build's errors are cargo's, in the terminal; the old app goes on running.
//!
//! The app: the current folder's, a package of the workspace here (`-p <package>`), or any app crate by its manifest
//! (`--manifest-path <Cargo.toml>`): [`crate::project`].
//!
//! ```text
//! kompoz dev [desktop] (-p <package> | --manifest-path <Cargo.toml>) [--bin <name>] [--release] [--headless]
//!         [--polling] [-- <app's args>…]
//!     the app on this computer: KOMPOZ_STATE_FILE and KOMPOZ_WINDOW_FILE in <target>/kompoz-dev/<package>/ (fresh at
//!     each `dev`), the restart asked on the app's standard input (KOMPOZ_DEV_CONTROL=stdin: kompoz-platform's
//!     app/dev.rs); on Windows a copy of the program runs (the build can't replace a running one there)
//! kompoz dev web (-p <package> | --manifest-path <Cargo.toml>) [--bin <name>] [--release] [--port <n>]
//!         [--threads] [--polling]
//!     the app built for the web and served (`kompoz web serve`'s page), the page reloading at each build;
//!     each build puts every file of the page again from its source (the module, the framework's JavaScript and
//!     page, the libraries' modules and libraries.js), a change of the JavaScript alone too;
//!     the app's state kept in the tab's sessionStorage across the reload, as the web platform keeps it across any;
//!     with `--threads` (as `web serve --threads`) the threaded decoding module built beside it at each build and
//!     the page cross-origin isolated
//! kompoz dev android (-p <package> | --manifest-path <Cargo.toml>) [--serial <device>] [--gradle | --no-gradle]
//!         [--bridges <dir>] [--polling]
//!     the app's APK (from its own Android project, android/ beside its manifest, as `kompoz new --android` makes it;
//!     else one the tool makes for it in its target directory, android.rs; for the device's ABI; a debug build)
//!     built and installed — without Gradle or a JDK where `kompoz package android` would build it so (KompozR's
//!     prebuilt bridges, aapt2, the tool's own dex, zip and signature), else with Gradle; `--gradle` / `--no-gradle`
//!     choose, as package's do —, then at each change of the Rust its library alone rebuilt (cargo-ndk), pushed into
//!     the debuggable app's files (KompozActivity loads it there first) and the activity restarted through a process
//!     death (HOME, `am kill`, started again: Android's saved state restores it, as after any process death); a
//!     change of the Android project's own files (its Kotlin, manifest, resources) or of a KompozR module's builds
//!     and installs the APK again (the way chosen again: a module's sources changed need Gradle)
//! ```
//!
//! What is watched: the directories of the app's workspace's packages and of every package its graph has from a path
//! (`cargo metadata`: KompozR's crates where the app has KompozR from a path), without their build output; the
//! Gradle project too for Android. `--polling`: the files looked at twice a second instead of the system's events.

pub(crate) mod android;
pub(crate) mod watch;

use crate::project::AppCrate;
use crate::web::{self, DevBuilds, Message, WebApp, artifact};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use watch::{Debounced, watcher};

const USAGE: &str = "usage: kompoz dev [desktop|web|android] [-p <package> | --manifest-path <Cargo.toml>] \
                     [--bin <name>] [--release] [--headless] [--port <n>] [--threads] [--serial <device>] \
                     [--gradle | --no-gradle] [--bridges <dir>] [--polling] [-- <app's args>…]";

/// How long changes must stop coming before a rebuild.
const QUIET: Duration = Duration::from_millis(300);

/// `kompoz dev`'s options.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Options {
    pub target: String,
    pub package: Option<String>,
    /// The app crate's manifest.
    pub manifest: Option<PathBuf>,
    pub bin: Option<String>,
    pub release: bool,
    pub headless: bool,
    pub polling: bool,
    pub port: u16,
    /// (the web's) The threaded decoding module beside the app, the page cross-origin isolated.
    pub threads: bool,
    pub serial: Option<String>,
    /// (Android's) Gradle or not (none: as `kompoz package android` chooses).
    pub gradle: Option<bool>,
    /// (Android's) The prebuilt bridges' folder.
    pub bridges: Option<PathBuf>,
    pub app_args: Vec<String>,
}

impl Options {
    pub fn parse(args: &[&str]) -> Result<Options, String> {
        let mut o = Options { target: "desktop".into(), port: 8765, ..Options::default() };
        let mut it = args.iter().copied();
        let mut first = true;
        while let Some(arg) = it.next() {
            let mut value = || it.next().map(str::to_string).ok_or(format!("dev: {arg} wants a value"));
            match arg {
                "desktop" | "web" | "android" if first => o.target = arg.to_string(),
                "-p" | "--package" => o.package = Some(value()?),
                "--manifest-path" => o.manifest = Some(PathBuf::from(value()?)),
                "--bin" => o.bin = Some(value()?),
                "--release" => o.release = true,
                "--headless" => o.headless = true,
                "--polling" => o.polling = true,
                "--threads" => o.threads = true,
                "--port" => {
                    let v = value()?;
                    o.port = v.parse().map_err(|_| format!("dev: --port {v}: not a port"))?;
                }
                "--serial" => o.serial = Some(value()?),
                "--gradle" if o.target == "android" => o.gradle = Some(true),
                "--no-gradle" if o.target == "android" => o.gradle = Some(false),
                "--bridges" if o.target == "android" => o.bridges = Some(PathBuf::from(value()?)),
                "--" => {
                    o.app_args = it.by_ref().map(str::to_string).collect();
                }
                other => return Err(format!("dev: {other}?\n{USAGE}")),
            }
            first = false;
        }
        Ok(o)
    }

    /// The app crate the options name (`cwd`'s own where they name none).
    pub fn app(&self, cwd: &Path) -> Result<AppCrate, String> {
        AppCrate::find(self.package.as_deref(), self.manifest.as_deref(), cwd).map_err(|e| format!("dev: {e}\n{USAGE}"))
    }
}

/// `kompoz dev …` run in `cwd`.
pub fn run(cwd: &Path, args: &[&str]) -> Result<(), String> {
    let o = Options::parse(args)?;
    let app = o.app(cwd)?;
    match o.target.as_str() {
        "web" => web_session(&app, &o),
        "android" => android::session(&app, &o),
        _ => desktop_session(&app, &o),
    }
}

/// The directories watched: those of the app's workspace's packages and of every package its graph has from a path
/// (their sources, manifests, resources, JavaScript): KompozR's crates where the app has KompozR from a path
/// (`kompoz new --framework path:<dir>`), whose changes rebuild the app and, on the web, its page as well. (Cargo's
/// full `metadata`; where it can't be had offline — a crate of another platform's not fetched —, the workspace's
/// packages alone.)
pub fn watched_dirs(app: &AppCrate) -> Result<Vec<PathBuf>, String> {
    let metadata = |no_deps: bool| -> Result<String, String> {
        let mut metadata = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
        metadata.current_dir(&app.workspace).args(["metadata", "--format-version", "1", "--offline"]);
        if no_deps {
            metadata.arg("--no-deps");
        }
        if let Some(manifest) = &app.manifest {
            metadata.arg("--manifest-path").arg(manifest);
        }
        let out = metadata
            .stderr(if no_deps { Stdio::inherit() } else { Stdio::null() })
            .output()
            .map_err(|e| format!("cargo metadata: {e}"))?;
        if !out.status.success() {
            return Err("cargo metadata failed".into());
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    };
    let mut dirs = match metadata(false) {
        Ok(json) => path_package_dirs(&json)?,
        Err(_) => {
            println!(
                "dev: cargo metadata of the app's whole graph failed offline: its workspace's packages watched alone"
            );
            manifest_dirs(&metadata(true)?)
        }
    };
    dirs.sort();
    // (a package inside another's directory is watched with it)
    let mut kept: Vec<PathBuf> = Vec::new();
    for d in dirs {
        if !kept.iter().any(|k| d.starts_with(k)) {
            kept.push(d);
        }
    }
    Ok(kept)
}

/// The directories of the packages of `cargo metadata`'s JSON that come from a path (no `source`: the workspace's
/// own, and path dependencies), not from a registry or Git.
fn path_package_dirs(json: &str) -> Result<Vec<PathBuf>, String> {
    let metadata = kompoz_api_index::json::parse(json)?;
    Ok(metadata
        .get("packages")
        .as_array()
        .iter()
        .filter(|p| p.get("source").as_str().is_none())
        .filter_map(|p| Path::new(p.get("manifest_path").as_str()?).parent().map(Path::to_path_buf))
        .collect())
}

/// The directories of the packages `cargo metadata`'s JSON lists (their `manifest_path`s').
fn manifest_dirs(json: &str) -> Vec<PathBuf> {
    manifest_paths(json).iter().filter_map(|p| Path::new(p).parent().map(Path::to_path_buf)).collect()
}

/// The `manifest_path`s of `cargo metadata`'s JSON, unescaped.
fn manifest_paths(json: &str) -> Vec<String> {
    let key = "\"manifest_path\":\"";
    let mut dirs = Vec::new();
    let mut rest = json;
    while let Some(at) = rest.find(key) {
        rest = &rest[at + key.len()..];
        let mut path = String::new();
        let mut chars = rest.chars();
        while let Some(c) = chars.next() {
            match c {
                '"' => break,
                '\\' => match chars.next() {
                    Some('n') => path.push('\n'),
                    Some('t') => path.push('\t'),
                    Some(other) => path.push(other),
                    None => break,
                },
                c => path.push(c),
            }
        }
        dirs.push(path);
    }
    dirs
}

/// The changes the session waits on.
fn start_watching(app: &AppCrate, o: &Options, extra: &[PathBuf]) -> Result<Debounced, String> {
    let mut dirs = watched_dirs(app)?;
    dirs.extend(extra.iter().filter(|d| d.is_dir()).cloned());
    let (debounced, backend) = watcher(&dirs, o.polling, QUIET);
    println!(
        "dev: watching {} directories ({})",
        dirs.len(),
        match backend {
            watch::Backend::Events => "the system's file events",
            watch::Backend::Polling => "polling",
        }
    );
    Ok(debounced)
}

/// What changed, said in a line.
fn said(paths: &[PathBuf], workspace: &Path) -> String {
    let names: Vec<String> =
        paths.iter().take(3).map(|p| p.strip_prefix(workspace).unwrap_or(p).display().to_string()).collect();
    let more = if paths.len() > 3 { format!(" and {} more", paths.len() - 3) } else { String::new() };
    format!("{}{more}", names.join(", "))
}

// ---- The desktop ----

/// The app's program built; its path (cargo's diagnostics in the terminal).
fn build_desktop(app: &AppCrate, o: &Options) -> Result<PathBuf, String> {
    let mut cargo = app.cargo("build");
    cargo.arg("--message-format=json-render-diagnostics").stdout(Stdio::piped()).stderr(Stdio::inherit());
    if let Some(bin) = &o.bin {
        cargo.args(["--bin", bin]);
    }
    if o.release {
        cargo.arg("--release");
    }
    artifact(cargo, "the build")
}

/// The app as it runs: its process, and its standard input (the tool's requests).
pub struct Running {
    child: Child,
    stdin: Option<ChildStdin>,
}

impl Running {
    /// `program` started with `args` and `env`, asked to end through its standard input; its output the terminal's.
    pub fn start(program: &Path, args: &[String], env: &[(&str, String)]) -> Result<Running, String> {
        let mut command = Command::new(program);
        command.args(args).stdin(Stdio::piped()).env("KOMPOZ_DEV_CONTROL", "stdin");
        for (name, value) in env {
            command.env(name, value);
        }
        let mut child = command.spawn().map_err(|e| format!("{}: {e}", program.display()))?;
        let stdin = child.stdin.take();
        Ok(Running { child, stdin })
    }

    /// Its end, if it has ended (its user closed it).
    pub fn ended(&mut self) -> Option<ExitStatus> {
        self.child.try_wait().ok().flatten()
    }

    /// Ends it as its user closing it would (`quit`: its state written), waiting `timeout` for it; then killed.
    pub fn stop(mut self, timeout: Duration) -> Option<ExitStatus> {
        if let Some(mut stdin) = self.stdin.take() {
            let _ = stdin.write_all(b"quit\n");
            let _ = stdin.flush();
        }
        let until = Instant::now() + timeout;
        while Instant::now() < until {
            if let Some(status) = self.ended() {
                return Some(status);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        println!("dev: the app didn't end in {timeout:?}: killed (its state not saved)");
        let _ = self.child.kill();
        self.child.wait().ok()
    }
}

/// Where a session keeps the app's state between its builds: <target>/kompoz-dev/<package>/ (the app's target
/// directory's), emptied.
fn session_dir(app: &AppCrate) -> Result<PathBuf, String> {
    let dir = app.target_dir.join("kompoz-dev").join(&app.package);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    Ok(dir)
}

/// The program to run: the build's (Windows: a copy, `n`th, which the next build doesn't need to replace).
fn runnable(built: &Path, dir: &Path, n: u32) -> Result<PathBuf, String> {
    if !cfg!(windows) {
        return Ok(built.to_path_buf());
    }
    let copy = dir.join(format!("run-{n}-{}", built.file_name().map(|f| f.to_string_lossy()).unwrap_or_default()));
    std::fs::copy(built, &copy).map_err(|e| format!("{}: {e}", copy.display()))?;
    // (the one before, no longer running)
    if n > 0
        && let Ok(entries) = std::fs::read_dir(dir)
    {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with("run-") && !name.starts_with(&format!("run-{n}-")) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    Ok(copy)
}

/// On Linux, the environment that has the app load the store's prebuilt packages its KompozR libraries need
/// (crate::prebuilt: GStreamer's, WPE WebKit, libmpv — the build its manifest chooses), GStreamer's registry in the session's folder; the packages
/// that aren't installed said (the app uses the system's). None elsewhere, or where the app's libraries can't be read.
fn prebuilt_env(app: &AppCrate, dir: &Path) -> Vec<(&'static str, String)> {
    if !cfg!(target_os = "linux") {
        return Vec::new();
    }
    // (libmpv the build the app's manifest chooses: `mpv.codecs_left_out`)
    let needed = crate::package::host_target().and_then(|target| {
        let (linked, own) = crate::linked::linked_app(&app.workspace, app.manifest.as_deref(), &app.package, &target)?;
        Ok((crate::prebuilt::needed_by_app(&linked, &target, &own.mpv_codecs_left_out)?, target))
    });
    let (needed, target) = match needed {
        Ok(found) => found,
        Err(e) => {
            println!("dev: the app's KompozR libraries weren't read ({e}): the store's prebuilt packages aren't used");
            return Vec::new();
        }
    };
    let (found, missing) = crate::prebuilt::linux_packages(&needed, &target);
    for name in &missing {
        println!("dev: the prebuilt package {name} isn't installed for {target}: the app uses the system's");
    }
    if !found.is_empty() {
        let names: Vec<&str> = found.iter().map(|(n, _)| n.as_str()).collect();
        println!("dev: the app runs with the store's prebuilt packages: {}", names.join(", "));
    }
    dev_env(&found, dir)
}

/// The session's environment of the prebuilt `packages` (its names as `Running::start` takes them).
pub(crate) fn dev_env(packages: &[(String, PathBuf)], dir: &Path) -> Vec<(&'static str, String)> {
    let inherited = std::env::var("LD_LIBRARY_PATH").ok();
    crate::prebuilt::linux_env(packages, &dir.join("gstreamer-1.0-registry.bin"), inherited.as_deref())
        .into_iter()
        .filter_map(|(name, value)| {
            let name: &'static str = match name.as_str() {
                "LD_LIBRARY_PATH" => "LD_LIBRARY_PATH",
                "GST_PLUGIN_SYSTEM_PATH_1_0" => "GST_PLUGIN_SYSTEM_PATH_1_0",
                "GST_PLUGIN_SCANNER_1_0" => "GST_PLUGIN_SCANNER_1_0",
                "GST_REGISTRY_1_0" => "GST_REGISTRY_1_0",
                _ => return None,
            };
            Some((name, value))
        })
        .collect()
}

/// The app's environment in a session: its saved state's and its windows' files.
pub fn session_env(dir: &Path, headless: bool) -> Vec<(&'static str, String)> {
    let mut env = vec![
        ("KOMPOZ_STATE_FILE", dir.join("state").to_string_lossy().into_owned()),
        ("KOMPOZ_WINDOW_FILE", dir.join("windows").to_string_lossy().into_owned()),
    ];
    if headless {
        env.push(("KOMPOZ_HEADLESS", "1".into()));
    }
    env
}

fn desktop_session(app_crate: &AppCrate, o: &Options) -> Result<(), String> {
    let package = app_crate.package.clone();
    let dir = session_dir(app_crate)?;
    let mut env = session_env(&dir, o.headless);
    env.extend(prebuilt_env(app_crate, &dir));
    let changes = start_watching(app_crate, o, &[])?;
    let mut app: Option<Running> = None;
    let mut starts = 0u32;
    let mut build = true;
    loop {
        if build {
            build = false;
            println!("dev: building {package}…");
            let started = Instant::now();
            match build_desktop(app_crate, o) {
                Ok(built) => {
                    if let Some(old) = app.take() {
                        old.stop(Duration::from_secs(10));
                    }
                    let program = runnable(&built, &dir, starts)?;
                    app = Some(Running::start(&program, &o.app_args, &env)?);
                    starts += 1;
                    println!(
                        "dev: {} ({:.1} s){}",
                        if starts == 1 { "started" } else { "restarted, its state kept" },
                        started.elapsed().as_secs_f32(),
                        if starts == 1 { "; save a source to restart it (Ctrl+C: done)" } else { "" }
                    );
                }
                Err(_) => {
                    println!(
                        "dev: the build failed (cargo's errors above){}",
                        if app.is_some() { "; the app goes on as it was" } else { "" }
                    );
                }
            }
        }
        match changes.next(Duration::from_millis(250)) {
            Ok(Some(paths)) => {
                println!("dev: changed: {}", said(&paths, &app_crate.workspace));
                build = true;
            }
            Ok(None) => {}
            Err(()) => return Err("dev: the watcher stopped".into()),
        }
        if let Some(running) = app.as_mut()
            && let Some(status) = running.ended()
        {
            println!("dev: the app ended ({status}); the next change starts it again (Ctrl+C: done)");
            app = None;
        }
    }
}

// ---- The web ----

/// The web's app of an app crate (its binary `--bin`'s, else the package's own).
fn web_app(app: &AppCrate, o: &Options) -> WebApp {
    WebApp {
        name: app.package.clone(),
        package: app.package.clone(),
        binary: o.bin.clone().unwrap_or_else(|| app.package.clone()),
        manifest: app.manifest.clone(),
    }
}

fn web_session(app_crate: &AppCrate, o: &Options) -> Result<(), String> {
    let listener =
        std::net::TcpListener::bind(("127.0.0.1", o.port)).map_err(|e| format!("dev: port {}: {e}", o.port))?;
    let (workspace, release) = (app_crate.workspace.clone(), o.release);
    web_serve(app_crate, o, listener, move |app| web::build_wasm(&workspace, app, release))
}

/// The page's every file put into `dist` from where it comes from: the module `build` made of the app, the
/// framework's JavaScript and page, the libraries' modules and libraries.js ([`web::put_page`]), the threaded
/// decoding module where asked ([`web::put_threads`]) — at each build, so a change of any of them (a framework's
/// kompoz.js or web.js edited, merged, checked out) is what the page reloads with.
fn web_build(
    app_crate: &AppCrate,
    o: &Options,
    app: &WebApp,
    build: &impl Fn(&WebApp) -> Result<PathBuf, String>,
) -> Result<PathBuf, String> {
    let (workspace, target_dir) = (app_crate.workspace.as_path(), app_crate.target_dir.as_path());
    let wasm = build(app)?;
    let dist = web::dist_of(target_dir, app);
    web::put_page(workspace, app, &wasm, &dist)?;
    web::put_threads(workspace, target_dir, app, &dist, o.release, o.threads)?;
    Ok(dist)
}

/// The web session on `listener`: the app's module made by `build` (the web build; a test's stand-in), the page
/// assembled ([`web_build`]) and served, and at each change of what is watched — the app's sources, the framework's
/// where it comes from a path, its JavaScript alone too — assembled again and the page reloaded.
fn web_serve(
    app_crate: &AppCrate,
    o: &Options,
    listener: std::net::TcpListener,
    build: impl Fn(&WebApp) -> Result<PathBuf, String>,
) -> Result<(), String> {
    let app = web_app(app_crate, o);
    let changes = start_watching(app_crate, o, &[])?;
    let dist = loop {
        match web_build(app_crate, o, &app, &build) {
            Ok(dist) => break dist,
            Err(why) => {
                println!("dev: the build failed ({why}; cargo's errors above); the next change builds it again");
                while changes.next(Duration::from_secs(3600)).map_err(|()| "dev: the watcher stopped")?.is_none() {}
            }
        }
    };
    let builds = Arc::new(DevBuilds::default());
    let (sender, messages) = std::sync::mpsc::channel();
    {
        let (dist, builds, isolated) = (dist.clone(), builds.clone(), o.threads);
        std::thread::spawn(move || web::serve_isolated(listener, dist.clone(), dist, sender, Some(builds), isolated));
    }
    std::thread::spawn(move || {
        for message in messages {
            if let Message::Line(line) = message {
                println!("{line}");
            }
        }
    });
    println!("dev: http://127.0.0.1:{}/ — reloaded at each build, its state kept (Ctrl+C: done)", o.port);
    loop {
        let Some(paths) = changes.next(Duration::from_secs(3600)).map_err(|()| "dev: the watcher stopped")? else {
            continue;
        };
        println!("dev: changed: {}", said(&paths, &app_crate.workspace));
        match web_build(app_crate, o, &app, &build) {
            Ok(_) => {
                builds.failed.store(false, Ordering::SeqCst);
                let n = builds.build.fetch_add(1, Ordering::SeqCst) + 1;
                println!("dev: build {n}: the page reloads");
            }
            Err(why) => {
                builds.failed.store(true, Ordering::SeqCst);
                println!("dev: the build failed ({why}; cargo's errors above); the page goes on as it was");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_as_written() {
        let o = Options::parse(&["web", "-p", "counter", "--port", "9000", "--polling", "--threads"]).unwrap();
        assert!(o.threads);
        assert_eq!((o.target.as_str(), o.package.as_deref(), o.port, o.polling), ("web", Some("counter"), 9000, true));
        let o = Options::parse(&["-p", "showcase", "--bin", "showcase", "--", "kompoz://places", "--x"]).unwrap();
        assert_eq!(o.target, "desktop");
        assert_eq!(o.app_args, ["kompoz://places", "--x"]);
        assert!(Options::parse(&["-p"]).is_err());
        assert!(Options::parse(&["-p", "a", "web"]).is_err());
        let o = Options::parse(&["android", "--manifest-path", "../my-app/Cargo.toml", "--serial", "emulator-5554"]);
        let o = o.unwrap();
        assert_eq!(o.manifest, Some(PathBuf::from("../my-app/Cargo.toml")));
        assert_eq!((o.target.as_str(), o.package, o.serial.as_deref()), ("android", None, Some("emulator-5554")));
        // (Android's way: as package chooses unless asked)
        assert_eq!((o.gradle, o.bridges), (None, None));
        let o = Options::parse(&["android", "-p", "showcase", "--no-gradle", "--bridges", "/b"]).unwrap();
        assert_eq!((o.gradle, o.bridges.as_deref()), (Some(false), Some(Path::new("/b"))));
        assert_eq!(Options::parse(&["android", "--gradle"]).unwrap().gradle, Some(true));
        assert!(Options::parse(&["web", "--gradle"]).is_err());
        assert!(Options::parse(&["--manifest-path"]).is_err());
    }

    /// An app crate outside KompozR's workspace: built in its own workspace, its session's files in its own target
    /// directory, its web build of its own manifest.
    #[test]
    fn an_app_elsewhere_builds_in_its_own_workspace() {
        let app = AppCrate {
            package: "my-app".into(),
            manifest: Some(PathBuf::from("/a/my-app/Cargo.toml")),
            dir: PathBuf::from("/a/my-app"),
            workspace: PathBuf::from("/a/my-app"),
            target_dir: PathBuf::from("/a/my-app/target"),
            id: Some("com.example.my_app".into()),
            name: None,
            version: "0.1.0".into(),
            android_manifest: None,
        };
        let o = Options::parse(&["web", "--manifest-path", "/a/my-app/Cargo.toml"]).unwrap();
        let web = web_app(&app, &o);
        assert_eq!((web.package.as_str(), web.binary.as_str()), ("my-app", "my-app"));
        assert_eq!(web.manifest, app.manifest);
        let o = Options::parse(&["web", "--manifest-path", "/a/my-app/Cargo.toml", "--bin", "other"]).unwrap();
        assert_eq!(web_app(&app, &o).binary, "other");
        let build = app.cargo("build");
        assert_eq!(build.get_current_dir(), Some(Path::new("/a/my-app")));
    }

    #[test]
    fn packages_from_cargo_metadata() {
        let json = r#"{"packages":[{"name":"a","manifest_path":"/w/crates/a/Cargo.toml"},{"name":"b","manifest_path":"C:\\w\\b\\Cargo.toml"}]}"#;
        assert_eq!(manifest_dirs(json)[0], PathBuf::from("/w/crates/a"));
        assert_eq!(manifest_paths(json)[1], "C:\\w\\b\\Cargo.toml");
    }

    /// A GET of `path` from the server at `port`: its body.
    fn get(port: u16, path: &str) -> String {
        use std::io::Read;
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(stream, "GET {path} HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        answer.split_once("\r\n\r\n").map(|(_, body)| body.to_string()).unwrap_or_default()
    }

    /// The web session's server: its page asks for the next build and reloads at it.
    #[test]
    fn the_page_waits_for_the_next_build() {
        let dist = std::env::temp_dir().join(format!("kompoz-web-dev-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dist);
        std::fs::create_dir_all(&dist).unwrap();
        std::fs::write(dist.join("index.html"), "<html><body><canvas></canvas></body></html>").unwrap();
        let builds = Arc::new(DevBuilds::default());
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (sender, _messages) = std::sync::mpsc::channel();
        {
            let (dist, builds) = (dist.clone(), builds.clone());
            std::thread::spawn(move || web::serve_with(listener, dist.clone(), dist, sender, Some(builds)));
        }
        let page = get(port, "/");
        assert!(page.contains("/kompoz-dev/build?since=") && page.ends_with("</body></html>"), "{page}");
        assert_eq!(get(port, "/kompoz-dev/build?since=-1"), r#"{"build":0,"failed":false}"#);
        // The page's ask waits until the next build.
        let later = builds.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            later.failed.store(true, Ordering::SeqCst);
            later.build.fetch_add(1, Ordering::SeqCst);
        });
        let started = Instant::now();
        assert_eq!(get(port, "/kompoz-dev/build?since=0"), r#"{"build":1,"failed":true}"#);
        assert!(started.elapsed() >= Duration::from_millis(300));
        std::fs::remove_dir_all(&dist).unwrap();
    }

    /// An app outside the framework's workspace with the framework from a path (`kompoz new --framework
    /// path:<dir>`), a stand-in for it: the core's three crates with their JavaScript and page, and a library with a
    /// module of its own. The app's own Cargo.lock already there (as an app's is).
    fn app_on_a_framework_path(root: &Path) -> AppCrate {
        let write = |path: &str, text: &str| {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        let krate = |name: &str, extra: &str| {
            write(
                &format!("framework/{name}/Cargo.toml"),
                &format!("[package]\nname = \"{name}\"\nversion = \"0.3.0\"\nedition = \"2024\"\n{extra}"),
            );
            write(&format!("framework/{name}/src/lib.rs"), "");
        };
        krate("kompoz-platform", "");
        write("framework/kompoz-platform/src/web/page/index.html", "<html><body>page</body></html>");
        write("framework/kompoz-platform/src/web/page/app.js", "// app.js 1");
        write("framework/kompoz-platform/src/web/web.js", "// web.js 1");
        krate("kompoz-web", "");
        write("framework/kompoz-web/js/kompoz.js", "// kompoz.js 1");
        krate("kompoz-gpu", "");
        write("framework/kompoz-gpu/src/device/webgpu/webgpu.js", "// webgpu.js 1");
        krate("kompoz-lib", "\n[package.metadata.kompoz.web]\nmodule = \"web/lib.js\"\n");
        write("framework/kompoz-lib/web/lib.js", "// lib.js 1");
        let deps: String = ["kompoz-platform", "kompoz-web", "kompoz-gpu", "kompoz-lib"]
            .iter()
            .map(|c| format!("{c} = {{ path = \"../framework/{c}\" }}\n"))
            .collect();
        write(
            "app/Cargo.toml",
            &format!(
                "[package]\nname = \"devapp\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\n{deps}\n\
                 [workspace]\n"
            ),
        );
        write("app/src/main.rs", "fn main() {}");
        let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
        let status = Command::new(cargo)
            .current_dir(root.join("app"))
            .args(["generate-lockfile", "--offline"])
            .status()
            .unwrap();
        assert!(status.success());
        AppCrate::find(None, None, &root.join("app")).unwrap()
    }

    /// (the bug: the framework's JavaScript served as the session found it, whatever changed after) A web session
    /// of an app with the framework from a path: a change of the framework's JavaScript alone — the glue's kompoz.js,
    /// the platform's web.js, a library's module — is watched, the page assembled again from it and reloaded, and
    /// the new JavaScript is what the server sends. (The web build a stand-in: a module written as it is asked for.)
    #[test]
    fn a_change_of_the_frameworks_javascript_is_served_after_the_rebuild() {
        let root = std::env::temp_dir().join(format!("kompoz-dev-web-js-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let app = app_on_a_framework_path(&root);
        // The framework's crates are watched, not the app's alone.
        let watched = watched_dirs(&app).unwrap();
        for c in ["kompoz-platform", "kompoz-web", "kompoz-gpu", "kompoz-lib"] {
            let dir = root.join("framework").join(c);
            assert!(watched.iter().any(|w| w.canonicalize().ok().as_ref() == Some(&dir)), "{c}: {watched:?}");
        }
        assert!(watched.iter().any(|w| w.canonicalize().ok() == Some(root.join("app"))), "{watched:?}");
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let module = root.join("built/app.wasm");
        std::fs::create_dir_all(module.parent().unwrap()).unwrap();
        {
            let o = Options { target: "web".into(), port, ..Options::default() };
            let module = module.clone();
            std::thread::spawn(move || {
                let built = |_: &WebApp| {
                    std::fs::write(&module, b"\0asm").map_err(|e| e.to_string())?;
                    Ok(module.clone())
                };
                let _ = web_serve(&app, &o, listener, built);
            });
        }
        // (served once the first build is)
        let up = Instant::now() + Duration::from_secs(60);
        while get(port, "/kompoz.js") != "// kompoz.js 1" {
            assert!(Instant::now() < up, "the session's server didn't start");
            std::thread::sleep(Duration::from_millis(100));
        }
        let served = |n: u32| {
            [
                ("/kompoz.js", "kompoz.js"),
                ("/platform.js", "web.js"),
                ("/app.js", "app.js"),
                ("/webgpu.js", "webgpu.js"),
                ("/kompoz-lib.js", "lib.js"),
            ]
            .iter()
            .all(|(path, name)| get(port, path) == format!("// {name} {n}"))
        };
        assert!(served(1));
        assert!(get(port, "/libraries.js").contains("from \"./kompoz-lib.js\""));
        assert_eq!(get(port, "/kompoz-dev/build?since=-1"), r#"{"build":0,"failed":false}"#);
        // The framework's JavaScript changed (a merge), no Rust.
        let framework = root.join("framework");
        std::fs::write(framework.join("kompoz-web/js/kompoz.js"), "// kompoz.js 2").unwrap();
        std::fs::write(framework.join("kompoz-platform/src/web/web.js"), "// web.js 2").unwrap();
        std::fs::write(framework.join("kompoz-platform/src/web/page/app.js"), "// app.js 2").unwrap();
        std::fs::write(framework.join("kompoz-gpu/src/device/webgpu/webgpu.js"), "// webgpu.js 2").unwrap();
        std::fs::write(framework.join("kompoz-lib/web/lib.js"), "// lib.js 2").unwrap();
        // A build (the page told to reload: its ask answered with another build), and then the new files.
        let until = Instant::now() + Duration::from_secs(60);
        let mut since = 0u64;
        loop {
            let answer = get(port, &format!("/kompoz-dev/build?since={since}"));
            let build: u64 = answer
                .split_once("\"build\":")
                .and_then(|(_, rest)| rest.split(',').next()?.parse().ok())
                .unwrap_or(since);
            assert!(!answer.contains("\"failed\":true"), "{answer}");
            if build != since {
                since = build;
                if served(2) {
                    break;
                }
            }
            assert!(Instant::now() < until, "the new JavaScript wasn't served after the rebuild (build {since})");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The store's prebuilt packages in a session's environment: the app started with it sees their libraries,
    /// GStreamer's plugins and scanner, and a registry in the session's folder.
    #[cfg(unix)]
    #[test]
    fn the_app_runs_with_the_prebuilt_packages_environment() {
        let dir = std::env::temp_dir().join(format!("kompoz-dev-prebuilt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let core = dir.join("store/gstreamer-core");
        std::fs::create_dir_all(core.join("lib/gstreamer-1.0")).unwrap();
        std::fs::create_dir_all(core.join("libexec/gstreamer-1.0")).unwrap();
        std::fs::write(core.join("libexec/gstreamer-1.0/gst-plugin-scanner"), "").unwrap();
        let mut env = session_env(&dir, true);
        env.extend(dev_env(&[("gstreamer-core".to_string(), core.clone())], &dir));
        let script = "read line; echo \"$LD_LIBRARY_PATH|$GST_PLUGIN_SYSTEM_PATH_1_0|$GST_PLUGIN_SCANNER_1_0|\
                      $GST_REGISTRY_1_0\" > \"$KOMPOZ_STATE_FILE\"";
        let app = Running::start(Path::new("/bin/sh"), &["-c".to_string(), script.to_string()], &env).unwrap();
        assert!(app.stop(Duration::from_secs(10)).unwrap().success());
        let seen = std::fs::read_to_string(dir.join("state")).unwrap();
        let parts: Vec<&str> = seen.trim().split('|').collect();
        let c = core.to_string_lossy();
        assert!(parts[0] == format!("{c}/lib") || parts[0].starts_with(&format!("{c}/lib:")), "{seen}");
        assert_eq!(parts[1], format!("{c}/lib/gstreamer-1.0"));
        assert_eq!(parts[2], format!("{c}/libexec/gstreamer-1.0/gst-plugin-scanner"));
        assert_eq!(parts[3], dir.join("gstreamer-1.0-registry.bin").to_string_lossy());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The app's side of a restart, with a stand-in for an app (a shell that saves what it was told at `quit`): ended
    /// through its input, its "state" there for the next one.
    #[cfg(unix)]
    #[test]
    fn a_restart_asks_the_app_to_end_and_its_state_is_there_for_the_next() {
        let dir = std::env::temp_dir().join(format!("kompoz-restart-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let env = session_env(&dir, true);
        let script = "read line; if [ \"$line\" = quit ] && [ \"$KOMPOZ_DEV_CONTROL\" = stdin ]; then \
                      echo \"$(cat \"$KOMPOZ_STATE_FILE\" 2>/dev/null)+1\" > \"$KOMPOZ_STATE_FILE\"; fi";
        let args = vec!["-c".to_string(), script.to_string()];
        for _ in 0..3 {
            let app = Running::start(Path::new("/bin/sh"), &args, &env).unwrap();
            let status = app.stop(Duration::from_secs(10)).unwrap();
            assert!(status.success());
        }
        assert_eq!(std::fs::read_to_string(dir.join("state")).unwrap().trim(), "+1+1+1");
        // One that doesn't end is killed.
        let stubborn =
            Running::start(Path::new("/bin/sh"), &["-c".into(), "trap '' TERM; sleep 30".into()], &env).unwrap();
        let started = Instant::now();
        let status = stubborn.stop(Duration::from_millis(300)).unwrap();
        assert!(!status.success() && started.elapsed() < Duration::from_secs(10));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
