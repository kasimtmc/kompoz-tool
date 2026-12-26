//! `kompoz doctor [-p <package> | --manifest-path <Cargo.toml>] [--json] [--sysinfo [--run]] [--install <part>…]
//! [--update] [--yes]`: what the machine has of what KompozR apps are built, run, checked and packaged with — the
//! Rust toolchain and its targets, each platform's tools (Android's SDK, NDK and cargo-ndk; the web's nightly and
//! browsers; Windows' cross linker and software Vulkan; Linux's packaging tools and system libraries; macOS'
//! command-line tools), the editors' language server, the prebuilt packages installed — and, in an app's folder,
//! whether its KompozR packages go together (kompoz-api-index's `compat::graph`) and what its libraries still lack.
//!
//! Each thing missing says what installs it, as a part `--install` takes (`kompoz doctor --install android`), as
//! Android Studio's sdkmanager does for its SDK: the commands it runs are shown, and run only when the user says yes
//! (or `--yes`). `--update` updates what is installed (rustup's toolchains, the SDK's packages, cargo's installed
//! tools, the prebuilt packages). Parts a system package manager installs (a C cross linker) are said, not run: the
//! tool doesn't run `sudo`.
//!
//! `--sysinfo` prints the block an issue report wants: the system, its CPU, memory, each GPU with its driver and
//! Vulkan version, the display, the media engines the system has (Linux: GStreamer, libmpv), the toolchain's and
//! KompozR's versions, KompozR's environment variables; in an app's folder also the app's version, its KompozR and
//! the KompozR libraries it links; with `--run` the app's own start-up report too (`KOMPOZ_INFO=1`, run headless: its
//! GPU backend and adapter, window system, loaded libraries, media engine, registered libraries — where its KompozR
//! prints it). `--json` gives the same as JSON.

use crate::project::AppCrate;
use std::io::{BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

const USAGE: &str = "usage: kompoz doctor [-p <package> | --manifest-path <Cargo.toml>] [--json] [--sysinfo [--run]] \
                     [--install <part>…] [--update] [--yes]
parts: rust-target:<triple> | web | android | cargo-ndk | kompoz-lsp | windows | package:<name> | <check's part>";

/// What a check found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Ok,
    /// Missing: what needs it can't work.
    Missing,
    /// Works, with something to know.
    Warning,
    /// Not for this machine (macOS' tools elsewhere).
    NotHere,
}

impl State {
    fn mark(self) -> &'static str {
        match self {
            State::Ok => "✓",
            State::Missing => "✗",
            State::Warning => "!",
            State::NotHere => "-",
        }
    }

    fn name(self) -> &'static str {
        match self {
            State::Ok => "ok",
            State::Missing => "missing",
            State::Warning => "warning",
            State::NotHere => "not-here",
        }
    }
}

/// One thing checked.
#[derive(Clone, Debug, PartialEq)]
pub struct Check {
    /// Its area: `rust`, `linux`, `windows`, `android`, `web`, `macos`, `editors`, `packages`, `app`.
    pub area: String,
    pub name: String,
    pub state: State,
    pub detail: String,
    /// The part `--install` takes to install it, where the tool can.
    pub part: Option<String>,
}

fn check(area: &str, name: &str, state: State, detail: impl Into<String>, part: Option<&str>) -> Check {
    Check { area: area.into(), name: name.into(), state, detail: detail.into(), part: part.map(String::from) }
}

/// The report.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub checks: Vec<Check>,
    /// The app's compatibility report, in an app's folder.
    pub compat: Option<kompoz_api_index::compat::graph::Report>,
}

/// A command's first line of output (its version), where it runs.
fn version_of(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program).args(args).output().ok()?;
    let text = if out.stdout.is_empty() { out.stderr } else { out.stdout };
    let line = String::from_utf8_lossy(&text).lines().next()?.trim().to_string();
    (out.status.success() || !line.is_empty()).then_some(line)
}

fn on_path(name: &str) -> Option<PathBuf> {
    crate::lsp::find_program(name)
}

/// The installed rustup targets of a toolchain (`None`: the default one).
fn rust_targets(toolchain: Option<&str>) -> Vec<String> {
    let mut c = Command::new("rustup");
    if let Some(t) = toolchain {
        c.arg(format!("+{t}"));
    }
    c.args(["target", "list", "--installed"]);
    c.output()
        .map(|o| String::from_utf8_lossy(&o.stdout).lines().map(|l| l.trim().to_string()).collect())
        .unwrap_or_default()
}

fn toolchains() -> Vec<String> {
    Command::new("rustup")
        .args(["toolchain", "list"])
        .output()
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .filter_map(|l| l.split_whitespace().next().map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

fn components(toolchain: &str) -> Vec<String> {
    Command::new("rustup")
        .args([&format!("+{toolchain}"), "component", "list", "--installed"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).lines().map(|l| l.trim().to_string()).collect())
        .unwrap_or_default()
}

/// The machine's report (and the app's, `app` in its folder).
pub fn report(app: Option<&AppCrate>) -> Report {
    let mut checks = Vec::new();
    let host = crate::licenses::host_target();
    // The Rust toolchain.
    match version_of("rustc", &["-V"]) {
        Some(v) => checks.push(check("rust", "rustc", State::Ok, v, None)),
        None => checks.push(check("rust", "rustc", State::Missing, "no Rust toolchain: https://rustup.rs", None)),
    }
    if let Some(v) = version_of("cargo", &["-V"]) {
        checks.push(check("rust", "cargo", State::Ok, v, None));
    }
    let rustup = version_of("rustup", &["-V"]);
    checks.push(match &rustup {
        Some(v) => check("rust", "rustup", State::Ok, v.clone(), None),
        None => {
            check("rust", "rustup", State::Warning, "no rustup: the targets below can't be added by the tool", None)
        }
    });
    let targets = rust_targets(None);
    let has_target = |t: &str| targets.iter().any(|x| x == t) || host == t;
    // Linux.
    if cfg!(target_os = "linux") {
        let lib = |soname: &str| crate::package::find_system_library(soname);
        for (name, soname, why) in [
            (
                "GStreamer",
                "libgstreamer-1.0.so.0",
                "the media library's engine (or `kompoz packages install gstreamer-core`)",
            ),
            ("WPE WebKit", "libWPEWebKit-2.0.so.1", "the WebView (or `kompoz packages install wpewebkit`)"),
            ("libmpv", "libmpv.so.2", "the mpv library, shipped in the AppImage and Flatpak"),
            ("Vulkan loader", "libvulkan.so.1", "drawing"),
        ] {
            checks.push(match lib(soname) {
                Some(p) => check("linux", name, State::Ok, p.display().to_string(), None),
                None => check("linux", name, State::Warning, format!("no {soname}: {why}"), None),
            });
        }
        checks.push(match crate::package::lavapipe_icd() {
            Some(p) => check("linux", "lavapipe", State::Ok, p.display().to_string(), None),
            None => check(
                "linux",
                "lavapipe",
                State::Warning,
                "no Mesa lavapipe: `--check` runs and headless runs want it (mesa-vulkan-drivers)",
                None,
            ),
        });
        for (tool, what) in [
            ("flatpak-builder", "the Flatpak"),
            ("dpkg-deb", "the .deb"),
            ("rpmbuild", "the .rpm"),
            ("makepkg", "the AUR package"),
            ("desktop-file-validate", "checking the desktop entry"),
            ("appstreamcli", "checking the AppStream metadata"),
        ] {
            checks.push(match on_path(tool) {
                Some(p) => check("linux", tool, State::Ok, p.display().to_string(), None),
                None => {
                    check("linux", tool, State::Warning, format!("not installed: {what} isn't made (or checked)"), None)
                }
            });
        }
    }
    // Windows (natively, or cross from here).
    let win = crate::windows_dist::default_target();
    checks.push(if has_target(&win) {
        check("windows", &format!("rust target {win}"), State::Ok, "installed", None)
    } else {
        check(
            "windows",
            &format!("rust target {win}"),
            State::Missing,
            "Windows' packages can't be built",
            Some(&format!("rust-target:{win}")),
        )
    });
    if !cfg!(windows) {
        checks.push(match on_path("x86_64-w64-mingw32-gcc") {
            Some(p) => check("windows", "MinGW-w64", State::Ok, p.display().to_string(), None),
            None => check(
                "windows",
                "MinGW-w64",
                State::Missing,
                "no x86_64-w64-mingw32-gcc: the system's package (mingw-w64-gcc, gcc-mingw-w64-x86-64) links for Windows",
                None,
            ),
        });
    }
    for (name, env) in
        [("lavapipe", "KOMPOZ_LAVAPIPE"), ("vulkan-loader", "KOMPOZ_VULKAN_LOADER"), ("libmpv", "KOMPOZ_MPV_WINDOWS")]
    {
        let given = std::env::var_os(env).filter(|v| !v.is_empty()).map(PathBuf::from);
        checks.push(match (given, crate::repository::installed_path(name, &win)) {
            (Some(p), _) => check("windows", name, State::Ok, format!("{env}={}", p.display()), None),
            (None, Some(p)) => check("windows", name, State::Ok, p.display().to_string(), None),
            (None, None) => check(
                "windows",
                name,
                State::Warning,
                "not installed: Windows' packages need it given by path, or installed",
                Some(&format!("package:{name}")),
            ),
        });
    }
    // Android.
    let sdk = crate::android::sdk();
    checks.push(if sdk.is_dir() {
        check("android", "SDK", State::Ok, sdk.display().to_string(), None)
    } else {
        check(
            "android",
            "SDK",
            State::Missing,
            format!("{}: no Android SDK (ANDROID_HOME)", sdk.display()),
            Some("android"),
        )
    });
    let adb = sdk.join("platform-tools").join(if cfg!(windows) { "adb.exe" } else { "adb" });
    checks.push(if adb.is_file() {
        check("android", "platform-tools", State::Ok, adb.display().to_string(), None)
    } else {
        check(
            "android",
            "platform-tools",
            State::Missing,
            "no adb: `dev android` can't reach a device",
            Some("android"),
        )
    });
    checks.push(match crate::android::newest_build_tools(&sdk.join("build-tools")) {
        Some(p) => check("android", "build-tools", State::Ok, p.display().to_string(), None),
        None => check("android", "build-tools", State::Missing, "no build tools with apksigner", Some("android")),
    });
    checks.push(match crate::android::ndk() {
        Some(p) => check("android", &format!("NDK {}", crate::android::NDK), State::Ok, p.display().to_string(), None),
        None => {
            check("android", &format!("NDK {}", crate::android::NDK), State::Missing, "not in the SDK", Some("android"))
        }
    });
    checks.push(match version_of("cargo", &["ndk", "--version"]).filter(|v| v.contains("ndk")) {
        Some(v) => check("android", "cargo-ndk", State::Ok, v, None),
        None => check(
            "android",
            "cargo-ndk",
            State::Missing,
            "not installed: the Android library isn't built",
            Some("cargo-ndk"),
        ),
    });
    for t in ["aarch64-linux-android", "x86_64-linux-android"] {
        checks.push(if has_target(t) {
            check("android", &format!("rust target {t}"), State::Ok, "installed", None)
        } else {
            check(
                "android",
                &format!("rust target {t}"),
                State::Missing,
                "not installed",
                Some(&format!("rust-target:{t}")),
            )
        });
    }
    checks.push(match version_of("java", &["-version"]) {
        Some(v) => check("android", "Java", State::Ok, v, None),
        None => check("android", "Java", State::Missing, "no Java: Gradle needs a JDK (17 or later)", None),
    });
    // The web.
    let nightly = crate::browser::WEB_NIGHTLY;
    let chains = toolchains();
    let web_chain =
        chains.iter().find(|c| c.starts_with(nightly)).or_else(|| chains.iter().find(|c| c.starts_with("nightly")));
    match web_chain {
        Some(chain) => {
            let pinned = chain.starts_with(nightly);
            checks.push(check(
                "web",
                "nightly",
                if pinned { State::Ok } else { State::Warning },
                if pinned { chain.clone() } else { format!("{chain} (KompozR pins {nightly})") },
                (!pinned).then_some("web"),
            ));
            let has_src = components(chain).iter().any(|c| c.starts_with("rust-src"));
            checks.push(if has_src {
                check("web", "rust-src", State::Ok, "installed", None)
            } else {
                check("web", "rust-src", State::Missing, "std can't be rebuilt for the web", Some("web"))
            });
            let wasm = rust_targets(Some(chain)).iter().any(|t| t == "wasm32-unknown-unknown");
            checks.push(if wasm {
                check("web", "wasm32-unknown-unknown", State::Ok, "installed", None)
            } else {
                check("web", "wasm32-unknown-unknown", State::Missing, "not installed", Some("web"))
            });
        }
        None => checks.push(check(
            "web",
            "nightly",
            State::Missing,
            format!("no nightly ({nightly}): the web isn't built"),
            Some("web"),
        )),
    }
    let browsers = [
        ("Chrome", "KOMPOZ_CHROME", &["google-chrome-stable", "google-chrome", "chromium", "chromium-browser"][..]),
        ("Firefox", "KOMPOZ_FIREFOX", &["firefox", "firefox-esr"][..]),
    ];
    for (name, env, programs) in browsers {
        let found = std::env::var_os(env).map(PathBuf::from).or_else(|| programs.iter().find_map(|p| on_path(p)));
        checks.push(match found {
            Some(p) => check("web", name, State::Ok, p.display().to_string(), None),
            None => check(
                "web",
                name,
                State::Warning,
                format!("not found ({env} names one): `package web --check` uses it"),
                None,
            ),
        });
    }
    // macOS.
    if cfg!(target_os = "macos") {
        for tool in ["xcrun", "codesign", "hdiutil"] {
            checks.push(match on_path(tool) {
                Some(p) => check("macos", tool, State::Ok, p.display().to_string(), None),
                None => {
                    check("macos", tool, State::Missing, "Xcode's command-line tools: `xcode-select --install`", None)
                }
            });
        }
    } else {
        checks.push(check("macos", "macOS packages", State::NotHere, "made on macOS only", None));
    }
    // The editors.
    let lsp_place = app.map(|a| a.dir.clone()).unwrap_or_else(|| PathBuf::from("."));
    checks.push(match crate::lsp::find(&lsp_place) {
        Ok(lsp) => {
            let mut command = lsp.command();
            let version =
                command.arg("--version").output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
            check(
                "editors",
                "kompoz-lsp",
                State::Ok,
                format!("{} {}", lsp.describe(), version.unwrap_or_default()).trim().to_string(),
                None,
            )
        }
        Err(why) => check("editors", "kompoz-lsp", State::Missing, why, Some("kompoz-lsp")),
    });
    checks.push(match version_of("rust-analyzer", &["--version"]) {
        Some(v) => check("editors", "rust-analyzer", State::Ok, v, None),
        None => check(
            "editors",
            "rust-analyzer",
            State::Warning,
            "not found: `rustup component add rust-analyzer`",
            Some("rust-analyzer"),
        ),
    });
    // The prebuilt packages.
    for target in [host.clone(), win.clone()] {
        for i in crate::repository::installed_for(&target) {
            checks.push(check(
                "packages",
                &format!("{} ({target})", i.name),
                State::Ok,
                format!("{}-{} {}", i.version, i.revision, i.license),
                None,
            ));
        }
    }
    // The app.
    let mut compat = None;
    if let Some(app) = app {
        match app_checks(app, &host) {
            Ok((more, report)) => {
                checks.extend(more);
                compat = Some(report);
            }
            Err(why) => checks.push(check("app", &app.package, State::Missing, why, None)),
        }
    }
    Report { checks, compat }
}

/// The warning of a table of libraries newer than this tool's reader (a newer minor of its format): what was left
/// out, and that updating the tool reads it.
fn newer_table(table: &crate::libraries::Table) -> Option<Check> {
    if table.skipped.is_empty() {
        return None;
    }
    let kinds: std::collections::BTreeSet<&str> = table.skipped.iter().map(|s| s.kind.as_str()).collect();
    Some(check(
        "app",
        "KompozR's table of libraries",
        State::Warning,
        format!(
            "its format is {}, this tool reads {}: {} record(s) it doesn't know were left out (`{}`): update the tool \
             (`cargo install kompoz-tool`)",
            table.format,
            crate::libraries::FORMAT,
            table.skipped.len(),
            kinds.into_iter().collect::<Vec<_>>().join("`, `"),
        ),
        None,
    ))
}

/// The app's own checks: its packages' compatibility, its libraries' Android project and prebuilt packages.
fn app_checks(app: &AppCrate, host: &str) -> Result<(Vec<Check>, kompoz_api_index::compat::graph::Report), String> {
    let manifest = app.manifest.clone().unwrap_or_else(|| app.dir.join("Cargo.toml"));
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = crate::windows_dist::cargo_for(&cargo, &app.workspace, Some(&manifest), "metadata")
        .args(["--format-version", "1"])
        .output()
        .map_err(|e| format!("cargo metadata: {e}"))?;
    if !output.status.success() {
        return Err(format!("cargo metadata: {}", String::from_utf8_lossy(&output.stderr).trim()));
    }
    let metadata = kompoz_api_index::json::parse(&String::from_utf8_lossy(&output.stdout))?;
    let report = kompoz_api_index::compat::graph::check(&metadata);
    let mut checks = Vec::new();
    checks.push(check(
        "app",
        "KompozR versions",
        if report.is_ok() { State::Ok } else { State::Missing },
        if report.is_ok() {
            "its packages go together".to_string()
        } else {
            format!("{} problem(s): below", report.problems.len())
        },
        None,
    ));
    if let Some(core) = report.cores.last()
        && let Ok(supported) = kompoz_api_index::compat::VersionReq::parse(SUPPORTED_FRAMEWORK)
        && !supported.matches(core)
    {
        checks.push(check(
            "app",
            "kompoz tool",
            State::Warning,
            format!("the app's core is {core}; this tool knows KompozR {SUPPORTED_FRAMEWORK}: update the tool (`cargo install kompoz-tool`)"),
            None,
        ));
    }
    // (the app's KompozR's table of libraries is of a newer minor of its format: read, without the records this tool
    // doesn't know)
    let table = crate::linked::umbrella_table(&metadata)?;
    if let Some(check) = newer_table(&table) {
        checks.push(check);
    }
    let linked = crate::linked::linked(&app.workspace, Some(&manifest), &app.package, host)?;
    let os = crate::repository::target_os(host);
    // (libmpv the build the app's manifest chooses, `mpv.decoders_left_out`: the system's libmpv, which may have
    // those decoders, doesn't stand in for it; on a system with no such build, none)
    let left_out = crate::linked::app_table(&metadata, &app.package, Some(&manifest))?.mpv_decoders_left_out;
    let chosen = crate::prebuilt::libmpv_package(&left_out)?;
    for c in &linked.crates {
        let library = c.library.as_deref().unwrap_or(&c.name);
        for name in c.prebuilt.iter().filter(|(o, _)| o == os).flat_map(|(_, n)| n) {
            let own_build = !left_out.is_empty() && name == crate::prebuilt::LIBMPV_PACKAGE;
            if own_build && os != "linux" {
                continue;
            }
            let name = if own_build { &chosen } else { name };
            let system_has =
                !own_build && system_has(c, os, name, |file| crate::package::find_system_library(file).is_some());
            if !system_has && crate::repository::installed_path(name, host).is_none() {
                checks.push(check(
                    "app",
                    &format!("{name} (for {library})"),
                    State::Warning,
                    "neither the system's nor installed",
                    Some(&format!("package:{name}")),
                ));
            }
        }
    }
    checks.push(android_note(app));
    Ok((checks, report))
}

/// Whether the system has what the prebuilt package `name` of crate `c` has on `os`, by the files of the crate's
/// system libraries (`found`): those the package has (their `shipped`), else — a package with none of its own, as
/// GStreamer's plugins' beside its core — all those a package of the crate's has.
fn system_has(c: &crate::linked::LinkedCrate, os: &str, name: &str, found: impl Fn(&str) -> bool) -> bool {
    let on_os: Vec<&crate::linked::SystemLibrary> =
        c.system.iter().filter(|s| s.platforms.iter().any(|p| p == os) && s.shipped.is_some()).collect();
    let own: Vec<_> = on_os.iter().filter(|s| s.shipped.as_deref() == Some(name)).collect();
    let those: Vec<_> = if own.is_empty() { on_os.iter().collect() } else { own };
    !those.is_empty() && those.iter().all(|s| s.files.iter().any(|f| found(f)))
}

/// The KompozR versions this tool knows (it reads their metadata and templates).
pub const SUPPORTED_FRAMEWORK: &str = ">=0.3, <0.5";

/// Whether the app has its Android project (else one is made for it).
fn android_note(app: &AppCrate) -> Check {
    match app.own_android_project() {
        Some(p) => check("app", "Android project", State::Ok, p.display().to_string(), None),
        None => check(
            "app",
            "Android project",
            State::Ok,
            "none of its own: `package android` and `dev android` make one in its target directory (`kompoz new \
                 --android` writes one to keep)",
            None,
        ),
    }
}

/// The report as text.
pub fn to_text(r: &Report) -> String {
    let mut t = format!(
        "kompoz {} (KompozR {} for new apps; knows KompozR {SUPPORTED_FRAMEWORK})\n",
        env!("CARGO_PKG_VERSION"),
        crate::framework::FRAMEWORK_VERSION
    );
    let mut area = "";
    for c in &r.checks {
        if c.area != area {
            area = &c.area;
            t.push_str(&format!("\n{area}:\n"));
        }
        let part = c
            .part
            .as_deref()
            .filter(|_| c.state != State::Ok)
            .map(|p| format!("  [--install {p}]"))
            .unwrap_or_default();
        t.push_str(&format!("  {} {}: {}{part}\n", c.state.mark(), c.name, c.detail));
    }
    if let Some(compat) = &r.compat {
        t.push_str("\nthe app's KompozR packages:\n");
        t.push_str(&kompoz_api_index::compat::graph::to_text(compat));
    }
    let missing = r.checks.iter().filter(|c| c.state == State::Missing).count();
    t.push_str(&format!("\n{missing} missing; `kompoz doctor --install <part>` installs a part (asking first)\n"));
    t
}

/// The report as JSON (the editors' plugins read it).
pub fn to_json(r: &Report) -> String {
    let q = kompoz_api_index::json::quote;
    let checks: Vec<String> = r
        .checks
        .iter()
        .map(|c| {
            format!(
                "{{\"area\":{},\"name\":{},\"state\":{},\"detail\":{},\"part\":{}}}",
                q(&c.area),
                q(&c.name),
                q(c.state.name()),
                q(&c.detail),
                c.part.as_deref().map_or("null".into(), q)
            )
        })
        .collect();
    format!(
        "{{\"tool\":{},\"kompozr\":{},\"checks\":[{}],\"compat\":{}}}",
        q(env!("CARGO_PKG_VERSION")),
        q(crate::framework::FRAMEWORK_VERSION),
        checks.join(","),
        r.compat.as_ref().map_or("null".into(), kompoz_api_index::compat::graph::to_json)
    )
}

/// The commands a part's install runs (each a program and its arguments), and what the user does instead where the
/// tool doesn't (`Err`).
pub fn install_plan(part: &str, update: bool) -> Result<Vec<Vec<String>>, String> {
    let v = |args: &[&str]| args.iter().map(|s| s.to_string()).collect::<Vec<String>>();
    let sdkmanager = crate::android::sdk().join("cmdline-tools/latest/bin").join(if cfg!(windows) {
        "sdkmanager.bat"
    } else {
        "sdkmanager"
    });
    let sdkmanager = sdkmanager.to_string_lossy().into_owned();
    Ok(match part {
        p if p.starts_with("rust-target:") => vec![v(&["rustup", "target", "add", &p["rust-target:".len()..]])],
        "rust-analyzer" => vec![v(&["rustup", "component", "add", "rust-analyzer"])],
        "web" => {
            let n = crate::browser::WEB_NIGHTLY;
            vec![v(&[
                "rustup",
                "toolchain",
                "install",
                n,
                "--component",
                "rust-src",
                "--target",
                "wasm32-unknown-unknown",
            ])]
        }
        "cargo-ndk" => vec![
            v(&["cargo", "install", "cargo-ndk", "--locked"])
                .into_iter()
                .chain(update.then(|| "--force".to_string()))
                .collect(),
        ],
        "kompoz-lsp" => match crate::lsp::checkout_of_app(Path::new(".")) {
            Some(root) => {
                vec![v(&["cargo", "install", "--locked", "--path", &root.join("editors/kompoz-lsp").to_string_lossy()])]
            }
            None if crate::framework::PUBLISHED => vec![v(&["cargo", "install", "kompoz-lsp", "--locked"])],
            None => vec![v(&[
                "cargo",
                "install",
                "--locked",
                "--git",
                crate::framework::REPOSITORY,
                "--tag",
                &format!("v{}", crate::framework::FRAMEWORK_VERSION),
                "kompoz-lsp",
            ])],
        },
        "android" => {
            if !Path::new(&sdkmanager).is_file() {
                return Err(format!(
                    "no sdkmanager ({sdkmanager}): install Android's command-line tools into the SDK first (Android \
                     Studio's SDK Manager, or https://developer.android.com/studio#command-line-tools-only unpacked \
                     as cmdline-tools/latest in {})",
                    crate::android::sdk().display()
                ));
            }
            let mut plan = vec![v(&[
                &sdkmanager,
                "platform-tools",
                "build-tools;36.1.0",
                "platforms;android-36",
                &format!("ndk;{}", crate::android::NDK),
            ])];
            if update {
                plan.push(v(&[&sdkmanager, "--update"]));
            }
            plan.push(v(&["rustup", "target", "add", "aarch64-linux-android", "x86_64-linux-android"]));
            plan.push(v(&["cargo", "install", "cargo-ndk", "--locked"]));
            plan
        }
        "windows" => {
            let win = crate::windows_dist::default_target();
            vec![
                v(&["rustup", "target", "add", &win]),
                v(&["kompoz", "packages", "install", "lavapipe", "vulkan-loader", "--target", &win, "--yes"]),
            ]
        }
        p if p.starts_with("package:") => {
            let name = &p["package:".len()..];
            let target = if ["lavapipe", "vulkan-loader"].contains(&name) {
                crate::windows_dist::default_target()
            } else {
                crate::licenses::host_target()
            };
            vec![v(&["kompoz", "packages", "install", name, "--target", &target, "--yes"])]
        }
        other => return Err(format!("{other}: no such part\n{USAGE}")),
    })
}

/// Asks the user `question` (y/N) on the terminal; no terminal: no.
pub fn confirm(question: &str) -> Result<bool, String> {
    if !std::io::stdin().is_terminal() {
        println!("{question} (no terminal to ask: --yes says yes)");
        return Ok(false);
    }
    print!("{question} [y/N] ");
    std::io::stdout().flush().map_err(|e| e.to_string())?;
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line).map_err(|e| e.to_string())?;
    Ok(matches!(line.trim(), "y" | "Y" | "yes" | "evet" | "e"))
}

/// The plan's commands run, after the user's yes (`yes` given: without asking).
fn run_plan(plan: &[Vec<String>], yes: bool) -> Result<(), String> {
    println!("kompoz doctor runs:");
    for c in plan {
        println!("  {}", c.join(" "));
    }
    if !yes && !confirm("run these?")? {
        return Err("nothing installed".into());
    }
    for c in plan {
        // (`kompoz …` is this tool itself)
        let program =
            if c[0] == "kompoz" { std::env::current_exe().map_err(|e| e.to_string())? } else { PathBuf::from(&c[0]) };
        let status = Command::new(&program).args(&c[1..]).status().map_err(|e| format!("{}: {e}", c[0]))?;
        if !status.success() {
            return Err(format!("{}: {status}", c.join(" ")));
        }
    }
    Ok(())
}

/// The facts of an issue report (`--sysinfo`): each a name and what it says, in the order they are printed (a name
/// may repeat: a GPU each, an environment variable each).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SysInfo {
    pub facts: Vec<(String, String)>,
    /// The app's own start-up report (`--run`): its `kompoz: info:` lines.
    pub app_info: Option<Vec<String>>,
}

impl SysInfo {
    fn add(&mut self, name: &str, value: impl Into<String>) {
        self.facts.push((name.to_string(), value.into()));
    }

    /// The block as an issue wants it pasted.
    pub fn to_text(&self) -> String {
        let mut t = String::from("kompoz doctor --sysinfo\n");
        for (k, v) in &self.facts {
            t.push_str(&format!("{k:<16}{v}\n"));
        }
        if let Some(lines) = &self.app_info {
            t.push_str("the app's own report (KOMPOZ_INFO=1, run headless):\n");
            if lines.is_empty() {
                t.push_str("  (the app printed no KOMPOZ_INFO block: its KompozR is older than the report)\n");
            }
            for l in lines {
                t.push_str(&format!("  {l}\n"));
            }
        }
        t
    }

    /// The same as JSON (`--sysinfo --json`: the editors' plugins put it in an issue).
    pub fn to_json(&self) -> String {
        let q = kompoz_api_index::json::quote;
        let facts: Vec<String> =
            self.facts.iter().map(|(k, v)| format!("{{\"name\":{},\"value\":{}}}", q(k), q(v))).collect();
        let app = self.app_info.as_ref().map_or("null".to_string(), |lines| {
            format!("[{}]", lines.iter().map(|l| q(l)).collect::<Vec<_>>().join(","))
        });
        format!("{{\"facts\":[{}],\"app_info\":{app}}}", facts.join(","))
    }
}

/// The system's facts for an issue report: the tool, the system and its kernel, the CPU, the memory, each GPU with
/// its driver, the display, the media engines the system has, the toolchain, KOMPOZ_* variables; in an app's folder
/// (`app`) its version, its KompozR and the KompozR libraries it links — the machine's side of `KOMPOZ_INFO=1`'s
/// block, without running the app.
pub fn sysinfo(app: Option<&AppCrate>) -> SysInfo {
    let mut s = SysInfo::default();
    s.add("tool", format!("kompoz {} (KompozR {})", env!("CARGO_PKG_VERSION"), crate::framework::FRAMEWORK_VERSION));
    let os = if cfg!(target_os = "linux") {
        std::fs::read_to_string("/etc/os-release")
            .ok()
            .and_then(|t| {
                t.lines().find_map(|l| l.strip_prefix("PRETTY_NAME=").map(|v| v.trim_matches('"').to_string()))
            })
            .unwrap_or_else(|| "Linux".into())
    } else if cfg!(target_os = "macos") {
        version_of("sw_vers", &["-productVersion"]).map(|v| format!("macOS {v}")).unwrap_or_else(|| "macOS".into())
    } else if cfg!(windows) {
        version_of("cmd", &["/c", "ver"]).unwrap_or_else(|| "Windows".into())
    } else {
        std::env::consts::OS.into()
    };
    s.add("system", format!("{os} ({})", std::env::consts::ARCH));
    if let Some(kernel) = version_of("uname", &["-sr"]).filter(|_| !cfg!(windows)) {
        s.add("kernel", kernel);
    }
    let threads = std::thread::available_parallelism().map_or(0, |n| n.get());
    if let Some(cpu) = cpu_name() {
        s.add("cpu", format!("{cpu} ({threads} threads)"));
    }
    if let Some((total, available)) = memory_gib() {
        s.add(
            "memory",
            match available {
                Some(a) => format!("{total:.1} GiB, {a:.1} GiB available"),
                None => format!("{total:.1} GiB"),
            },
        );
    }
    let gpus = vulkan_devices().or_else(other_gpus);
    match gpus {
        Some(gpus) => gpus.into_iter().for_each(|g| s.add("gpu", g)),
        None => s.add("gpu", "(vulkaninfo and the system's tools said nothing)"),
    }
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let display = [
        env("XDG_SESSION_TYPE").map(|v| format!("session {v}")),
        env("WAYLAND_DISPLAY").map(|v| format!("Wayland {v}")),
        env("DISPLAY").map(|v| format!("X11 {v}")),
        env("XDG_CURRENT_DESKTOP").map(|v| format!("desktop {v}")),
    ];
    let display: Vec<String> = display.into_iter().flatten().collect();
    if !cfg!(windows) && !cfg!(target_os = "macos") {
        s.add("display", if display.is_empty() { "(none said)".to_string() } else { display.join(", ") });
    }
    if cfg!(target_os = "linux") {
        // (the media library's engines: GStreamer, else none; the mpv library's libmpv)
        let gstreamer = crate::package::find_system_library("libgstreamer-1.0.so.0").map(|_| {
            version_of("gst-inspect-1.0", &["--version"])
                .and_then(|v| v.rsplit(' ').next().map(|v| format!("GStreamer {v}")))
                .unwrap_or_else(|| "GStreamer".into())
        });
        let mpv = crate::package::find_system_library("libmpv.so.2").map(|_| "libmpv 2".to_string());
        let media: Vec<String> = [gstreamer, mpv].into_iter().flatten().collect();
        s.add("media", if media.is_empty() { "(no GStreamer, no libmpv)".to_string() } else { media.join(", ") });
    }
    s.add("rustc", version_of("rustc", &["-V"]).unwrap_or_default());
    s.add("cargo", version_of("cargo", &["-V"]).unwrap_or_default());
    if let Some(app) = app {
        s.add("app", format!("{} {}", app.package, app.version));
        match app_kompozr(app) {
            Ok((cores, libraries)) => {
                s.add("app's KompozR", if cores.is_empty() { "(none in its graph)".to_string() } else { cores });
                s.add("app's libraries", libraries);
            }
            Err(e) => s.add("app's KompozR", format!("(cargo said: {e})")),
        }
    }
    let mut vars: Vec<(String, String)> = std::env::vars().filter(|(k, _)| k.starts_with("KOMPOZ")).collect();
    vars.sort();
    for (k, v) in vars {
        s.add("env", format!("{k}={v}"));
    }
    s
}

/// The CPU's model: /proc/cpuinfo's (lscpu's on ARM, whose cpuinfo names none), sysctl's on macOS, the registry's on
/// Windows.
fn cpu_name() -> Option<String> {
    let model = |text: &str, key: &str| {
        text.lines().find_map(|l| {
            l.trim_start().strip_prefix(key).and_then(|r| r.split_once(':')).map(|(_, v)| v.trim().to_string())
        })
    };
    if let Ok(cpu) = std::fs::read_to_string("/proc/cpuinfo") {
        return model(&cpu, "model name").or_else(|| {
            let o = Command::new("lscpu").output().ok()?;
            model(&String::from_utf8_lossy(&o.stdout), "Model name")
        });
    }
    if cfg!(target_os = "macos") {
        return version_of("sysctl", &["-n", "machdep.cpu.brand_string"]);
    }
    if cfg!(windows) {
        let key = r"HKLM\HARDWARE\DESCRIPTION\System\CentralProcessor\0";
        let o = Command::new("reg").args(["query", key, "/v", "ProcessorNameString"]).output().ok()?;
        return String::from_utf8_lossy(&o.stdout)
            .lines()
            .find_map(|l| l.split_once("REG_SZ").map(|(_, v)| v.trim().to_string()));
    }
    None
}

/// The memory, GiB: all and (where the system says) available.
fn memory_gib() -> Option<(f64, Option<f64>)> {
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    if let Ok(mem) = std::fs::read_to_string("/proc/meminfo") {
        let kb = |key: &str| {
            mem.lines().find_map(|l| l.strip_prefix(key)?.split_whitespace().next()?.parse::<u64>().ok()).unwrap_or(0)
        };
        return Some((kb("MemTotal:") as f64 * 1024.0 / GIB, Some(kb("MemAvailable:") as f64 * 1024.0 / GIB)));
    }
    if cfg!(target_os = "macos") {
        let bytes: f64 = version_of("sysctl", &["-n", "hw.memsize"])?.parse().ok()?;
        return Some((bytes / GIB, None));
    }
    if cfg!(windows) {
        let o = Command::new("powershell")
            .args(["-NoProfile", "-Command", "(Get-CimInstance Win32_OperatingSystem | ForEach-Object { \"$($_.TotalVisibleMemorySize) $($_.FreePhysicalMemory)\" })"])
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&o.stdout);
        let mut kb = text.split_whitespace().filter_map(|v| v.parse::<f64>().ok());
        let total = kb.next()?;
        return Some((total * 1024.0 / GIB, kb.next().map(|free| free * 1024.0 / GIB)));
    }
    None
}

/// Each Vulkan device with its driver, as `vulkaninfo --summary` says them: `name (driver info; Vulkan version;
/// kind)`.
fn vulkan_devices() -> Option<Vec<String>> {
    let o = Command::new("vulkaninfo").arg("--summary").output().ok()?;
    let devices = vulkan_summary_devices(&String::from_utf8_lossy(&o.stdout));
    (!devices.is_empty()).then_some(devices)
}

/// [`vulkan_devices`]' reading of the summary's `GPU<n>:` blocks.
fn vulkan_summary_devices(summary: &str) -> Vec<String> {
    let mut devices = Vec::new();
    let mut fields: Vec<(String, String)> = Vec::new();
    let mut flush = |fields: &mut Vec<(String, String)>| {
        let get = |k: &str| fields.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        if let Some(name) = get("deviceName") {
            let driver = get("driverInfo").filter(|v| !v.is_empty()).or(get("driverName")).unwrap_or("?");
            let kind = match get("deviceType").unwrap_or("") {
                "PHYSICAL_DEVICE_TYPE_INTEGRATED_GPU" => "integrated",
                "PHYSICAL_DEVICE_TYPE_DISCRETE_GPU" => "discrete",
                "PHYSICAL_DEVICE_TYPE_VIRTUAL_GPU" => "virtual",
                "PHYSICAL_DEVICE_TYPE_CPU" => "software",
                _ => "other",
            };
            let driver = match get("driverName").filter(|n| !driver.contains(n)) {
                Some(n) if !n.is_empty() => format!("{n} {driver}"),
                _ => driver.to_string(),
            };
            devices.push(format!("{name} ({driver}; Vulkan {}; {kind})", get("apiVersion").unwrap_or("?")));
        }
        fields.clear();
    };
    let mut in_devices = false;
    for line in summary.lines() {
        let t = line.trim();
        if t.starts_with("Devices:") {
            in_devices = true;
        } else if in_devices && t.starts_with("GPU") && t.ends_with(':') {
            flush(&mut fields);
        } else if in_devices && let Some((k, v)) = t.split_once('=') {
            fields.push((k.trim().to_string(), v.trim().to_string()));
        }
    }
    flush(&mut fields);
    devices
}

/// The GPUs the system names where there is no vulkaninfo: lspci's display controllers, system_profiler's on macOS,
/// Windows' video controllers.
fn other_gpus() -> Option<Vec<String>> {
    let found: Vec<String> = if cfg!(target_os = "macos") {
        let o = Command::new("system_profiler").arg("SPDisplaysDataType").output().ok()?;
        String::from_utf8_lossy(&o.stdout)
            .lines()
            .filter_map(|l| l.trim().strip_prefix("Chipset Model:").map(|v| v.trim().to_string()))
            .collect()
    } else if cfg!(windows) {
        let o = Command::new("powershell")
            .args(["-NoProfile", "-Command", "Get-CimInstance Win32_VideoController | ForEach-Object { \"$($_.Name) (driver $($_.DriverVersion))\" }"])
            .output()
            .ok()?;
        String::from_utf8_lossy(&o.stdout).lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect()
    } else {
        let o = Command::new("lspci").output().ok()?;
        String::from_utf8_lossy(&o.stdout)
            .lines()
            .filter(|l| l.contains("VGA") || l.contains("3D controller") || l.contains("Display controller"))
            .map(|l| l.split_once(": ").map_or(l, |(_, v)| v).to_string())
            .collect()
    };
    (!found.is_empty()).then_some(found)
}

/// The app's KompozR (its core's version: kompoz-platform's in its graph, `+` where they differ) and the KompozR
/// libraries it links for this machine.
fn app_kompozr(app: &AppCrate) -> Result<(String, String), String> {
    let manifest = app.manifest.clone().unwrap_or_else(|| app.dir.join("Cargo.toml"));
    let host = crate::licenses::host_target();
    let linked = crate::linked::linked(&app.workspace, Some(&manifest), &app.package, &host)?;
    let mut cores: Vec<String> = linked
        .crates
        .iter()
        .filter(|c| c.name == "kompoz-platform" || c.name == "kompoz-runtime")
        .map(|c| c.version.clone())
        .collect();
    cores.sort();
    cores.dedup();
    let libraries: Vec<&str> = linked.libraries().into_iter().filter(|l| *l != "core").collect();
    let libraries = if libraries.is_empty() { "(none: the core only)".to_string() } else { libraries.join(", ") };
    Ok((cores.join(" + "), libraries))
}

/// The app's own start-up report: its program run headless with `KOMPOZ_INFO=1` and a script that quits; its
/// `kompoz: info:` lines.
fn app_info(app: &AppCrate) -> Result<Vec<String>, String> {
    let mut build = app.cargo("build");
    build.arg("--message-format=json-render-diagnostics").stdout(std::process::Stdio::piped());
    let program = crate::web::artifact(build, "doctor: the app's build")?;
    let out = Command::new(&program)
        .current_dir(&app.dir)
        .env("KOMPOZ_INFO", "1")
        .env("KOMPOZ_HEADLESS", "1")
        .env("KOMPOZ_SCRIPT", "wait 5;quit")
        .output()
        .map_err(|e| format!("{}: {e}", program.display()))?;
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    Ok(info_lines(&text))
}

/// The `KOMPOZ_INFO` block's lines in an app's output (its other log lines left out).
fn info_lines(text: &str) -> Vec<String> {
    text.lines().filter_map(|l| l.strip_prefix("kompoz: info: ")).map(String::from).collect()
}

pub fn run(cwd: &Path, args: &[&str]) -> Result<(), String> {
    let (mut package, mut manifest, mut as_json, mut sys, mut run_app, mut update, mut yes) =
        (None, None, false, false, false, false, false);
    let mut parts: Vec<String> = Vec::new();
    let mut it = args.iter();
    while let Some(&arg) = it.next() {
        match arg {
            "-p" | "--package" => package = Some(*it.next().ok_or("-p: a package")?),
            "--manifest-path" => manifest = Some(PathBuf::from(it.next().ok_or("--manifest-path: a path")?)),
            "--json" => as_json = true,
            "--sysinfo" => sys = true,
            "--run" => run_app = true,
            "--update" => update = true,
            "--yes" | "-y" => yes = true,
            "--install" => parts.push(it.next().ok_or("--install: a part")?.to_string()),
            "--help" | "-h" => {
                println!("{USAGE}");
                return Ok(());
            }
            other => return Err(format!("{other}?\n{USAGE}")),
        }
    }
    let app = if package.is_some() || manifest.is_some() || cwd.join("Cargo.toml").is_file() {
        AppCrate::find(package, manifest.as_deref(), cwd).ok()
    } else {
        None
    };
    if !parts.is_empty() || update {
        let mut plan = Vec::new();
        if update {
            plan.push(vec!["rustup".to_string(), "update".to_string()]);
            plan.push(vec!["kompoz".into(), "packages".into(), "update".into(), "--yes".into()]);
            for p in &parts {
                plan.extend(install_plan(p, true)?);
            }
        } else {
            for p in &parts {
                plan.extend(install_plan(p, false)?);
            }
        }
        return run_plan(&plan, yes);
    }
    if sys {
        let mut info = sysinfo(app.as_ref());
        if run_app {
            let app = app.as_ref().ok_or("--run: in an app's folder, or with -p / --manifest-path")?;
            info.app_info = Some(app_info(app)?);
        }
        if as_json {
            println!("{}", info.to_json());
        } else {
            print!("{}", info.to_text());
        }
        return Ok(());
    }
    let r = report(app.as_ref());
    if as_json {
        println!("{}", to_json(&r));
    } else {
        print!("{}", to_text(&r));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_prebuilt_package_is_missing_where_the_system_hasnt_what_it_has() {
        let metadata = r#"{"packages":[{"name":"app","version":"0.1.0","manifest_path":"/a/Cargo.toml"},
            {"name":"kompoz-gpu","version":"0.4.0","manifest_path":"/k/gpu/Cargo.toml","metadata":{"kompoz":{
             "prebuilt":{"windows":["lavapipe","vulkan-loader"]},"system":[
              {"name":"Vulkan loader","platforms":["windows"],"files":["vulkan-1.dll"],"shipped":"vulkan-loader"},
              {"name":"lavapipe","platforms":["windows"],"files":["vulkan_lvp.dll"],"shipped":"lavapipe"}]}}},
            {"name":"kompoz-media","version":"0.4.0","manifest_path":"/k/media/Cargo.toml","metadata":{"kompoz":{
             "prebuilt":{"linux":["gstreamer-core","gstreamer-good"]},"system":[
              {"name":"GStreamer","platforms":["linux"],"files":["libgstreamer-1.0.so.0"],"shipped":"gstreamer-core"},
              {"name":"CUDA","platforms":["linux"],"files":["libcuda.so.1"]}]}}}]}"#;
        let tree = "app v0.1.0 (/a)\nkompoz-gpu v0.4.0 (/k/gpu)\nkompoz-media v0.4.0 (/k/media)\n";
        let linked = crate::linked::linked_of(metadata, tree, &crate::libraries::Table::default()).unwrap();
        let of = |name: &str| linked.crates.iter().find(|c| c.name == name).unwrap();
        let (gpu, media) = (of("kompoz-gpu"), of("kompoz-media"));
        let only = |files: &'static [&'static str]| move |f: &str| files.contains(&f);
        // (each package by its own library's files)
        assert!(super::system_has(gpu, "windows", "vulkan-loader", only(&["vulkan-1.dll"])));
        assert!(!super::system_has(gpu, "windows", "lavapipe", only(&["vulkan-1.dll"])));
        // (GStreamer's plugins with its core; CUDA, which no package has, isn't what it looks for)
        assert!(super::system_has(media, "linux", "gstreamer-good", only(&["libgstreamer-1.0.so.0"])));
        assert!(!super::system_has(media, "linux", "gstreamer-good", only(&["libcuda.so.1"])));
        assert!(!super::system_has(media, "windows", "gstreamer-core", only(&["libgstreamer-1.0.so.0"])));
    }

    use super::*;

    #[test]
    fn a_newer_tables_left_out_records_are_a_warning() {
        use crate::libraries::{Mode, Table};
        let table = |text: &str| Table::parse(text, "libraries.txt", Mode::Reader).unwrap();
        assert!(newer_table(&table("format 1.1\nlibrary core - kompoz_ui\n")).is_none());
        assert!(newer_table(&table("library core - kompoz_ui\n")).is_none(), "KompozR 0.4.0's table");
        let newer = table("format 1.9\nlibrary core - kompoz_ui\nalias A B\nalias C D\nrenamed E\n");
        let check = newer_table(&newer).unwrap();
        assert!(matches!(check.state, State::Warning));
        assert!(check.detail.starts_with("its format is 1.9, this tool reads "), "{}", check.detail);
        assert!(
            check.detail.contains("3 record(s)") && check.detail.contains("(`alias`, `renamed`)"),
            "{}",
            check.detail
        );
    }

    #[test]
    fn parts_install_by_their_commands() {
        assert_eq!(
            install_plan("rust-target:x86_64-pc-windows-gnu", false).unwrap(),
            [vec!["rustup", "target", "add", "x86_64-pc-windows-gnu"]]
        );
        let web = install_plan("web", false).unwrap();
        assert!(web[0].contains(&crate::browser::WEB_NIGHTLY.to_string()) && web[0].contains(&"rust-src".to_string()));
        assert_eq!(install_plan("cargo-ndk", true).unwrap()[0].last().map(String::as_str), Some("--force"));
        assert_eq!(install_plan("package:libmpv", false).unwrap()[0][..4], ["kompoz", "packages", "install", "libmpv"]);
        assert!(install_plan("frobnicate", false).is_err());
    }

    #[test]
    fn the_report_is_text_and_json() {
        let r = Report {
            checks: vec![
                check("rust", "rustc", State::Ok, "rustc 1.93.0", None),
                check("android", "cargo-ndk", State::Missing, "not installed", Some("cargo-ndk")),
            ],
            compat: Some(kompoz_api_index::compat::graph::Report::default()),
        };
        let text = to_text(&r);
        assert!(
            text.contains("✓ rustc: rustc 1.93.0")
                && text.contains("✗ cargo-ndk: not installed  [--install cargo-ndk]"),
            "{text}"
        );
        assert!(text.contains("1 missing"));
        let json = kompoz_api_index::json::parse(&to_json(&r)).unwrap();
        assert_eq!(json.get("checks").as_array()[1].get("state").as_str(), Some("missing"));
        assert_eq!(json.get("checks").as_array()[1].get("part").as_str(), Some("cargo-ndk"));
        assert_eq!(json.get("compat").get("ok").as_bool(), Some(true));
    }

    #[test]
    fn sysinfo_names_the_system() {
        let s = sysinfo(None).to_text();
        assert!(s.contains("system") && s.contains(std::env::consts::ARCH) && s.contains("rustc"), "{s}");
        assert!(!s.contains("app's KompozR") && !s.contains("the app's own report"), "{s}");
    }

    #[test]
    fn sysinfo_reads_vulkaninfo_devices_with_their_drivers() {
        let summary = "VULKANINFO\n==========\nVulkan Instance Version: 1.4.363\n\nDevices:\n========\nGPU0:\n\
                       \tapiVersion         = 1.4.363\n\tdriverVersion      = 26.3.1\n\
                       \tdeviceType         = PHYSICAL_DEVICE_TYPE_INTEGRATED_GPU\n\
                       \tdeviceName         = Intel(R) Graphics (RPL-P)\n\
                       \tdriverName         = Intel open-source Mesa driver\n\tdriverInfo         = Mesa 26.3.1\n\
                       GPU1:\n\tapiVersion         = 1.4.357\n\tdeviceType         = PHYSICAL_DEVICE_TYPE_DISCRETE_GPU\n\
                       \tdeviceName         = NVIDIA GeForce RTX 4060 Laptop GPU\n\tdriverName         = NVIDIA\n\
                       \tdriverInfo         = 620.85.02\n";
        assert_eq!(
            vulkan_summary_devices(summary),
            [
                "Intel(R) Graphics (RPL-P) (Intel open-source Mesa driver Mesa 26.3.1; Vulkan 1.4.363; integrated)",
                "NVIDIA GeForce RTX 4060 Laptop GPU (NVIDIA 620.85.02; Vulkan 1.4.357; discrete)",
            ]
        );
        assert!(vulkan_summary_devices("no devices").is_empty());
    }

    #[test]
    fn sysinfo_keeps_the_apps_info_block_only() {
        let out = "kompoz: renderer: KompozR on vulkan\nkompoz: info: KompozR 0.3.0 on linux x86_64\n\
                   kompoz: info: GPU: vulkan on Intel\nsomething else\n";
        assert_eq!(info_lines(out), ["KompozR 0.3.0 on linux x86_64", "GPU: vulkan on Intel"]);
        let info = SysInfo {
            facts: vec![("gpu".into(), "A \"b\"".into()), ("gpu".into(), "C".into())],
            app_info: Some(info_lines(out)),
        };
        assert_eq!(
            info.to_json(),
            r#"{"facts":[{"name":"gpu","value":"A \"b\""},{"name":"gpu","value":"C"}],"app_info":["KompozR 0.3.0 on linux x86_64","GPU: vulkan on Intel"]}"#
        );
        assert!(info.to_text().contains("gpu             A \"b\"\ngpu             C\n"), "{}", info.to_text());
    }
}
