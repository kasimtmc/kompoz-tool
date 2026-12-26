//! The browsers the web's checks open, headless: Chrome on WebGPU (SwiftShader's, or the machine's GPU), Firefox
//! with WebGPU on, WebKit (WPE's MiniBrowser, Playwright's build); and the web's toolchain, the pinned nightly.
//!
//! The environment:
//!
//!   KOMPOZ_CHROME=<binary>         Chrome (else google-chrome-stable, google-chrome, chromium on the PATH)
//!   KOMPOZ_FIREFOX=<binary>        Firefox (else firefox on the PATH)
//!   KOMPOZ_WEBKIT=<binary>         WebKit, WPE's MiniBrowser (else Playwright's newest: webkit-*/minibrowser-wpe/
//!                                  MiniBrowser in PLAYWRIGHT_BROWSERS_PATH, else in ~/.cache/ms-playwright)
//!   KOMPOZ_WEB_TOOLCHAIN=<name>    the toolchain built with (else the pinned nightly if installed, else nightly)
//!
//! Nothing is downloaded: the browsers are the machine's.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

/// The web's pinned nightly (KompozR's CI's web jobs and `cargo check-web` pin the same).
pub const WEB_NIGHTLY: &str = "nightly-2026-11-13";

/// The toolchain the web is built with: KOMPOZ_WEB_TOOLCHAIN, else the web's pinned nightly if installed, else
/// nightly.
pub fn web_toolchain() -> String {
    std::env::var("KOMPOZ_WEB_TOOLCHAIN").unwrap_or_else(|_| {
        let installed = Command::new("rustup")
            .args(["toolchain", "list"])
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).lines().any(|l| l.starts_with(WEB_NIGHTLY)))
            .unwrap_or(false);
        if installed { WEB_NIGHTLY.to_string() } else { "nightly".to_string() }
    })
}

/// Whether `toolchain` can build for the web: installed, with rust-src (the web's std is rebuilt from it,
/// `-Zbuild-std`). Else what to run, exactly: nothing is installed by the tool. Read from the toolchain's sysroot
/// (`rustc +<toolchain> --print sysroot`), so a toolchain rustup didn't install is checked alike.
pub fn web_toolchain_ready(toolchain: &str) -> Result<(), String> {
    let sysroot = |chain: &str| {
        Command::new("rustc")
            .env_remove("RUSTUP_TOOLCHAIN")
            .args([&format!("+{chain}"), "--print", "sysroot"])
            .stderr(Stdio::null())
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| PathBuf::from(String::from_utf8_lossy(&o.stdout).trim()))
    };
    let own = sysroot(toolchain);
    // (another nightly the build could use instead: named only where it has rust-src and isn't the one chosen)
    let alternative = (std::env::var_os("KOMPOZ_WEB_TOOLCHAIN").is_none() && toolchain != "nightly")
        .then(|| sysroot("nightly"))
        .flatten()
        .filter(|s| has_rust_src(s))
        .map(|_| "nightly");
    web_toolchain_problem(toolchain, own.as_deref(), alternative).map_or(Ok(()), Err)
}

/// Whether a sysroot has rust-src (std's sources, `lib/rustlib/src/rust/library`).
fn has_rust_src(sysroot: &Path) -> bool {
    sysroot.join("lib/rustlib/src/rust/library/std/Cargo.toml").is_file()
}

/// What keeps `toolchain` (its sysroot; `None`: not installed) from building for the web, and what to run;
/// `alternative`: another toolchain with rust-src, named as the other way.
fn web_toolchain_problem(toolchain: &str, sysroot: Option<&Path>, alternative: Option<&str>) -> Option<String> {
    let or = alternative
        .map(|a| {
            format!("\n  or build with {a}, which has it: KOMPOZ_WEB_TOOLCHAIN={a} (KompozR's web is tested on {WEB_NIGHTLY})")
        })
        .unwrap_or_default();
    match sysroot {
        None => Some(format!(
            "web: the toolchain {toolchain} isn't installed; install it with rust-src (the web build rebuilds std from \
             it):\n  rustup toolchain install {toolchain} --component rust-src{or}"
        )),
        Some(s) if !has_rust_src(s) => Some(format!(
            "web: the toolchain {toolchain} has no rust-src (the web build rebuilds std from it: -Zbuild-std); add it \
             with:\n  rustup component add rust-src --toolchain {toolchain}{or}"
        )),
        Some(_) => None,
    }
}

/// A string field of a line of cargo's JSON (paths have no escapes but backslashes, Windows' only).
pub fn json_string(line: &str, field: &str) -> Option<String> {
    let key = format!("\"{field}\":\"");
    let start = line.find(&key)? + key.len();
    let end = start + line[start..].find('"')?;
    Some(line[start..end].replace("\\\\", "\\"))
}

pub fn percent_encoded(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b',' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

pub fn percent_decoded(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(b) = s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(b);
            i += 3;
            continue;
        }
        out.push(if bytes[i] == b'+' { b' ' } else { bytes[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The first of these on the PATH.
fn on_path(names: &[&str]) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    names.iter().find_map(|name| std::env::split_paths(&path).map(|dir| dir.join(name)).find(|p| p.is_file()))
}

fn browser_log(out: &Path) -> Result<Stdio, String> {
    let log = std::fs::File::create(out.join("browser.log")).map_err(|e| format!("browser.log: {e}"))?;
    Ok(Stdio::from(log))
}

/// Headless Chrome on WebGPU: SwiftShader's (Vulkan on the CPU, shipped with Chrome), or with `gpu` the machine's
/// GPU (Vulkan).
pub fn open_chrome(out: &Path, url: &str, gpu: bool) -> Result<Child, String> {
    let binary = std::env::var_os("KOMPOZ_CHROME")
        .map(PathBuf::from)
        .or_else(|| on_path(&["google-chrome-stable", "google-chrome", "chromium", "chromium-browser"]))
        .ok_or("kompoz: no Chrome (KOMPOZ_CHROME names one)")?;
    let profile = out.join("chrome-profile");
    let _ = std::fs::remove_dir_all(&profile);
    let mut chrome = Command::new(binary);
    chrome
        .arg("--headless=new")
        .arg(format!("--user-data-dir={}", profile.display()))
        .args(["--no-first-run", "--no-default-browser-check", "--disable-extensions", "--no-sandbox"])
        // (Room for an app's window, its pixels the CSS pixels.)
        .args(["--window-size=1000,1000", "--force-device-scale-factor=1"])
        .args(["--enable-unsafe-webgpu", "--enable-features=Vulkan", "--disable-gpu-watchdog"])
        // (a video playing with its sound without a user's gesture: the media check's)
        .arg("--autoplay-policy=no-user-gesture-required");
    // (A canvas WebGPU presents to is shared with the compositor: only a compositor on Vulkan too (ANGLE's) shares
    // it in headless Chrome; on GL its device is lost as the canvas is first configured.)
    chrome.arg("--use-angle=vulkan");
    if gpu {
        // (Headless Chrome keeps to software unless told the GPU is fine: its blocklist.)
        chrome.args(["--ignore-gpu-blocklist", "--enable-gpu"]);
    } else {
        chrome.args(["--use-webgpu-adapter=swiftshader", "--use-vulkan=swiftshader"]);
    }
    let log = browser_log(out)?;
    chrome.arg(url).stdout(Stdio::null()).stderr(log).spawn().map_err(|e| format!("Chrome: {e}"))
}

/// Headless Firefox with WebGPU on (its own pref, and past the blocklist: a CI machine's GPU is a software one),
/// JSPI and wasm's exception references, in a profile of its own.
pub fn open_firefox(out: &Path, url: &str) -> Result<Child, String> {
    let binary = std::env::var_os("KOMPOZ_FIREFOX")
        .map(PathBuf::from)
        .or_else(|| on_path(&["firefox", "firefox-esr"]))
        .ok_or("kompoz: no Firefox (KOMPOZ_FIREFOX names one)")?;
    let profile = out.join("firefox-profile");
    let _ = std::fs::remove_dir_all(&profile);
    std::fs::create_dir_all(&profile).map_err(|e| format!("{}: {e}", profile.display()))?;
    let prefs = [
        ("dom.webgpu.enabled", "true"),
        ("gfx.webgpu.ignore-blocklist", "true"),
        ("gfx.webgpu.force-enabled", "true"),
        ("javascript.options.wasm_js_promise_integration", "true"),
        ("javascript.options.wasm_exnref", "true"),
        // (a video playing with its sound without a user's gesture: the media check's)
        ("media.autoplay.default", "0"),
        ("media.autoplay.blocking_policy", "0"),
        ("browser.shell.checkDefaultBrowser", "false"),
        ("browser.aboutwelcome.enabled", "false"),
        ("datareporting.policy.dataSubmissionEnabled", "false"),
        ("toolkit.telemetry.reportingpolicy.firstRun", "false"),
    ];
    let user: String = prefs.iter().map(|(name, value)| format!("user_pref(\"{name}\", {value});\n")).collect();
    std::fs::write(profile.join("user.js"), user).map_err(|e| format!("user.js: {e}"))?;
    let log = browser_log(out)?;
    Command::new(binary)
        .args(["--headless", "--no-remote", "--width=1000", "--height=1000", "--profile"])
        .arg(&profile)
        .arg(url)
        .stdout(Stdio::null())
        .stderr(log)
        .spawn()
        .map_err(|e| format!("Firefox: {e}"))
}

/// Headless WebKit (Safari's engine): WPE's MiniBrowser, as Playwright builds it — no Playwright needed, the
/// MiniBrowser opens the page's address itself. WebGPU asked for (`+WebGPU`, still off by default in WebKit's own
/// builds; Linux's have no WebGPU behind it, so `navigator.gpu` stays missing there), in a profile of its own, the
/// window Chrome's and Firefox's size. A video plays with its sound without a user's gesture (MiniBrowser's
/// default). KOMPOZ_WEBKIT names what runs the browser itself (MiniBrowser: its wrapper `exec`s it), not
/// Playwright's pw_run.sh, which runs it as a child: stopping the script would leave the browser running.
pub fn open_webkit(out: &Path, url: &str) -> Result<Child, String> {
    let binary = std::env::var_os("KOMPOZ_WEBKIT")
        .map(PathBuf::from)
        .or_else(playwright_webkit)
        .ok_or("kompoz: no WebKit (KOMPOZ_WEBKIT names WPE's MiniBrowser)")?;
    let profile = out.join("webkit-profile");
    let _ = std::fs::remove_dir_all(&profile);
    let log = browser_log(out)?;
    Command::new(binary)
        .args(["--headless", "--size=1000x1000", "--features=+WebGPU"])
        .arg(format!("--user-data-dir={}", profile.display()))
        .arg(url)
        .stdout(Stdio::null())
        .stderr(log)
        .spawn()
        .map_err(|e| format!("WebKit: {e}"))
}

/// Playwright's newest WebKit's headless MiniBrowser (WPE's), where Playwright keeps its browsers.
fn playwright_webkit() -> Option<PathBuf> {
    let browsers = std::env::var_os("PLAYWRIGHT_BROWSERS_PATH")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache/ms-playwright")))?;
    let mut builds: Vec<(u64, PathBuf)> = std::fs::read_dir(&browsers)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let number = entry.file_name().to_str()?.strip_prefix("webkit-")?.parse().ok()?;
            let binary = entry.path().join("minibrowser-wpe/MiniBrowser");
            binary.is_file().then_some((number, binary))
        })
        .collect();
    builds.sort();
    builds.pop().map(|(_, binary)| binary)
}

/// The browser a web run opens: Chrome, unless `--firefox` or `--webkit` says otherwise.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Browser {
    Chrome,
    Firefox,
    WebKit,
}

impl Browser {
    /// The one the arguments ask for (one of `--firefox` and `--webkit` at most).
    pub fn of(args: &[&str]) -> Result<Browser, String> {
        match (args.contains(&"--firefox"), args.contains(&"--webkit")) {
            (true, true) => Err("--firefox or --webkit, not both".into()),
            (true, false) => Ok(Browser::Firefox),
            (false, true) => Ok(Browser::WebKit),
            (false, false) => Ok(Browser::Chrome),
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Browser::Chrome => "Chrome",
            Browser::Firefox => "Firefox",
            Browser::WebKit => "WebKit",
        }
    }

    /// Opened headless at `url`, its output into `out`'s browser.log (`gpu`: Chrome on the machine's GPU).
    pub(crate) fn open(self, out: &Path, url: &str, gpu: bool) -> Result<Child, String> {
        match self {
            Browser::Chrome => open_chrome(out, url, gpu),
            Browser::Firefox => open_firefox(out, url),
            Browser::WebKit => open_webkit(out, url),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sysroot with or without std's sources.
    fn sysroot(name: &str, rust_src: bool) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("kompoz-web-sysroot-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let std = dir.join("lib/rustlib/src/rust/library/std");
        std::fs::create_dir_all(if rust_src { &std } else { &dir }).unwrap();
        if rust_src {
            std::fs::write(std.join("Cargo.toml"), "[package]\nname = \"std\"\n").unwrap();
        }
        dir
    }

    #[test]
    fn a_toolchain_without_rust_src_says_what_to_run() {
        let without = sysroot("without", false);
        let said = web_toolchain_problem(WEB_NIGHTLY, Some(&without), None).unwrap();
        assert!(said.contains(&format!("rustup component add rust-src --toolchain {WEB_NIGHTLY}")), "{said}");
        assert!(!said.contains("KOMPOZ_WEB_TOOLCHAIN"), "{said}");
        // (another nightly that has it: the other way named)
        let said = web_toolchain_problem(WEB_NIGHTLY, Some(&without), Some("nightly")).unwrap();
        assert!(said.contains("KOMPOZ_WEB_TOOLCHAIN=nightly"), "{said}");
        let with = sysroot("with", true);
        assert_eq!(web_toolchain_problem(WEB_NIGHTLY, Some(&with), None), None);
        // (not installed at all)
        let said = web_toolchain_problem(WEB_NIGHTLY, None, None).unwrap();
        assert!(said.contains(&format!("rustup toolchain install {WEB_NIGHTLY} --component rust-src")), "{said}");
        let _ = std::fs::remove_dir_all(without);
        let _ = std::fs::remove_dir_all(with);
    }
}
