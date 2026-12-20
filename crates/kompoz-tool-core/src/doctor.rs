//! `kompoz doctor [-p <package> | --manifest-path <Cargo.toml>] [--json] [--sysinfo [--run]] [--install <part>…]
//! [--update] [--yes]`: what the machine has of what KompozR apps are built, run, checked and packaged with — the
//! Rust toolchain and its targets, each platform's tools (Android's SDK, NDK and cargo-ndk; the web's nightly and
//! browsers; Windows' cross linker and software Vulkan; Linux's packaging tools and system libraries; macOS'
//! command-line tools), the editors' language server, the prebuilt packages installed — and, in an app's folder,
//! whether its KompozR packages go together (compat.rs) and what its libraries still lack.
//!
//! Each thing missing says what installs it, as a part `--install` takes (`kompoz doctor --install android`), as
//! Android Studio's sdkmanager does for its SDK: the commands it runs are shown, and run only when the user says yes
//! (or `--yes`). `--update` updates what is installed (rustup's toolchains, the SDK's packages, cargo's installed
//! tools, the prebuilt packages). Parts a system package manager installs (a C cross linker) are said, not run: the
//! tool doesn't run `sudo`.
//!
//! `--sysinfo` prints the block an issue report wants: the system, its CPU, memory, GPUs and display, the toolchain's
//! and KompozR's versions, KompozR's environment variables; with `--run` (in an app's folder) also the app's own
//! start-up report (`KOMPOZ_INFO=1`, run headless: its GPU backend and adapter, window system, loaded libraries, media
//! engine, registered libraries — where its KompozR prints it).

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
    pub compat: Option<crate::compat::Report>,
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

/// The app's own checks: its packages' compatibility, its libraries' Android project and prebuilt packages.
fn app_checks(app: &AppCrate, host: &str) -> Result<(Vec<Check>, crate::compat::Report), String> {
    let manifest = app.manifest.clone().unwrap_or_else(|| app.dir.join("Cargo.toml"));
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = crate::windows_dist::cargo_for(&cargo, &app.workspace, Some(&manifest), "metadata")
        .args(["--format-version", "1"])
        .output()
        .map_err(|e| format!("cargo metadata: {e}"))?;
    if !output.status.success() {
        return Err(format!("cargo metadata: {}", String::from_utf8_lossy(&output.stderr).trim()));
    }
    let metadata = crate::json::parse(&String::from_utf8_lossy(&output.stdout))?;
    let report = crate::compat::check(&metadata);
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
        && let Ok(supported) = crate::compat::requirement(SUPPORTED_FRAMEWORK)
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
    let linked = crate::linked::linked(&app.workspace, Some(&manifest), &app.package, host)?;
    for library in linked.libraries() {
        for name in crate::repository::needed_by(library, host) {
            let soname = match name.as_str() {
                "gstreamer-core" | "gstreamer-good" => Some("libgstreamer-1.0.so.0"),
                "gstreamer-base" => Some("libgstbase-1.0.so.0"),
                "wpewebkit" => Some("libWPEWebKit-2.0.so.1"),
                "wpebackend-fdo" => Some("libWPEBackend-fdo-1.0.so.1"),
                "libmpv" => Some("libmpv.so.2"),
                _ => None,
            };
            let system_has = soname.is_some_and(|s| crate::package::find_system_library(s).is_some());
            if !system_has && crate::repository::installed_path(&name, host).is_none() {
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
        t.push_str(&crate::compat::to_text(compat));
    }
    let missing = r.checks.iter().filter(|c| c.state == State::Missing).count();
    t.push_str(&format!("\n{missing} missing; `kompoz doctor --install <part>` installs a part (asking first)\n"));
    t
}

/// The report as JSON (the editors' plugins read it).
pub fn to_json(r: &Report) -> String {
    let q = crate::json::quote;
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
        r.compat.as_ref().map_or("null".into(), crate::compat::to_json)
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

/// The system's facts for an issue report.
pub fn sysinfo() -> String {
    let mut t = String::from("kompoz doctor --sysinfo\n");
    let line = |t: &mut String, k: &str, v: &str| t.push_str(&format!("{k:<14}{v}\n"));
    line(
        &mut t,
        "tool",
        &format!("kompoz {} (KompozR {})", env!("CARGO_PKG_VERSION"), crate::framework::FRAMEWORK_VERSION),
    );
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
    line(&mut t, "system", &format!("{os} ({})", std::env::consts::ARCH));
    if let Some(kernel) = version_of("uname", &["-sr"]).filter(|_| !cfg!(windows)) {
        line(&mut t, "kernel", &kernel);
    }
    if let Ok(cpu) = std::fs::read_to_string("/proc/cpuinfo") {
        let model = cpu.lines().find_map(|l| {
            l.strip_prefix("model name").and_then(|r| r.split_once(':')).map(|(_, v)| v.trim().to_string())
        });
        let cores = cpu.lines().filter(|l| l.starts_with("processor")).count();
        line(&mut t, "cpu", &format!("{} ({cores} threads)", model.unwrap_or_default()));
    }
    if let Ok(mem) = std::fs::read_to_string("/proc/meminfo") {
        let kb = |key: &str| {
            mem.lines().find_map(|l| l.strip_prefix(key)?.split_whitespace().next()?.parse::<u64>().ok()).unwrap_or(0)
        };
        line(
            &mut t,
            "memory",
            &format!(
                "{:.1} GiB, {:.1} GiB available",
                kb("MemTotal:") as f64 / 1048576.0,
                kb("MemAvailable:") as f64 / 1048576.0
            ),
        );
    }
    let gpus = Command::new("vulkaninfo")
        .arg("--summary")
        .output()
        .ok()
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .filter_map(|l| {
                    l.trim()
                        .strip_prefix("deviceName")
                        .and_then(|r| r.split_once('='))
                        .map(|(_, v)| v.trim().to_string())
                })
                .collect::<Vec<_>>()
        })
        .filter(|g| !g.is_empty())
        .or_else(|| {
            let o = Command::new("lspci").output().ok()?;
            let found: Vec<String> = String::from_utf8_lossy(&o.stdout)
                .lines()
                .filter(|l| l.contains("VGA") || l.contains("3D controller") || l.contains("Display controller"))
                .map(|l| l.split_once(": ").map_or(l, |(_, v)| v).to_string())
                .collect();
            (!found.is_empty()).then_some(found)
        });
    line(&mut t, "gpu", &gpus.map(|g| g.join("; ")).unwrap_or_else(|| "(vulkaninfo and lspci said nothing)".into()));
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let display = [
        env("XDG_SESSION_TYPE").map(|v| format!("session {v}")),
        env("WAYLAND_DISPLAY").map(|v| format!("Wayland {v}")),
        env("DISPLAY").map(|v| format!("X11 {v}")),
        env("XDG_CURRENT_DESKTOP").map(|v| format!("desktop {v}")),
    ];
    let display: Vec<String> = display.into_iter().flatten().collect();
    line(&mut t, "display", &if display.is_empty() { "(none said)".to_string() } else { display.join(", ") });
    line(&mut t, "rustc", &version_of("rustc", &["-V"]).unwrap_or_default());
    line(&mut t, "cargo", &version_of("cargo", &["-V"]).unwrap_or_default());
    let mut vars: Vec<(String, String)> = std::env::vars().filter(|(k, _)| k.starts_with("KOMPOZ")).collect();
    vars.sort();
    for (k, v) in vars {
        line(&mut t, "env", &format!("{k}={v}"));
    }
    t
}

/// The app's own start-up report: its program run headless with `KOMPOZ_INFO=1` and a script that quits.
fn app_info(app: &AppCrate) -> Result<String, String> {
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
    let block: Vec<&str> = text.lines().filter(|l| l.starts_with("kompoz")).collect();
    Ok(if block.is_empty() {
        "(the app printed no KOMPOZ_INFO block: its KompozR is older than the report)\n".into()
    } else {
        block.join("\n") + "\n"
    })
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
        print!("{}", sysinfo());
        if run_app && let Some(app) = &app {
            print!("{}", app_info(app)?);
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
    use super::*;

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
            compat: Some(crate::compat::Report::default()),
        };
        let text = to_text(&r);
        assert!(
            text.contains("✓ rustc: rustc 1.93.0")
                && text.contains("✗ cargo-ndk: not installed  [--install cargo-ndk]"),
            "{text}"
        );
        assert!(text.contains("1 missing"));
        let json = crate::json::parse(&to_json(&r)).unwrap();
        assert_eq!(json.get("checks").as_array()[1].get("state").as_str(), Some("missing"));
        assert_eq!(json.get("checks").as_array()[1].get("part").as_str(), Some("cargo-ndk"));
        assert_eq!(json.get("compat").get("ok").as_bool(), Some(true));
    }

    #[test]
    fn sysinfo_names_the_system() {
        let s = sysinfo();
        assert!(s.contains("system") && s.contains(std::env::consts::ARCH) && s.contains("rustc"), "{s}");
    }
}
