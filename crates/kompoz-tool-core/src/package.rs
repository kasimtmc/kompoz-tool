//! `kompoz package <target>`: an app made into what is shipped for a platform — the current folder's, a package of
//! the workspace here (`--package <crate>`), or any crate by its manifest (`--manifest-path <Cargo.toml>`). Its facts come from its manifest (app.rs: `[package.metadata.kompoz]`: name, id,
//! icons, categories, files read beside the program, its own licenses); what is made lands in
//! `<target dir>/package/` (or `--out`), named `<package>-<version>-<platform>-<arch>.<ext>`.
//!
//! ```text
//! kompoz package linux   [common] [--no-appimage] [--no-flatpak | --flatpak] [--no-deb | --deb]
//!                             [--no-rpm | --rpm] [--no-aur | --aur]
//!     a .tar.gz (a prefix: bin/, lib/<package>/, share/ with the desktop entry, AppStream metadata, hicolor
//!     icons, licenses), an AppImage (appimagetool and its runtime downloaded once, pinned, checksums checked), a
//!     Flatpak bundle (flatpak-builder on org.freedesktop.Platform; built where flatpak-builder is, said where it
//!     isn't, required with --flatpak), a .deb, an .rpm and an AUR package (dpkg-deb, rpmbuild, makepkg: likewise;
//!     the AUR's PKGBUILD always written) (linux.rs, system.rs)
//! kompoz package windows [common] [--lavapipe <dir>] [--vulkan-loader <dll>] [--no-software-driver]
//!                             [--mpv <libmpv-2.dll or dir> | --no-mpv]
//!     windows-dist's folder (the program, lavapipe, the Vulkan loader, libmpv where it plays with it, the
//!     licenses) as a .zip (windows.rs)
//! kompoz package macos   [common] [--no-dmg]
//!     a .app bundle signed ad hoc, as a .zip and a .dmg; on macOS (macos.rs)
//! kompoz package android [common] [--abi <abi>]… [--gradle | --no-gradle] [--bridges <dir>] [--bundle]
//!                             [--release] [--keystore <file> [--key-alias <alias>]] [--online]
//!     the APK, arm64-v8a and x86_64, signed with the debug key (or the key store's: its passwords from
//!     KOMPOZ_KEYSTORE_PASSWORD and KOMPOZ_KEY_PASSWORD), debuggable unless --release; with --bundle the app bundle
//!     (.aab) too. Without Gradle where the app can be (no Kotlin/Java of its own but empty activities) and
//!     KompozR's prebuilt Android bridges are there (--bridges, KOMPOZ_ANDROID_BRIDGES, the package store's):
//!     aapt2 and the tool's own dex, zip and signature (android/gradle_free.rs); else (or with --gradle) by the
//!     app's own android/ Gradle project, or the showcase's hosting the crate's library, Gradle offline unless
//!     --online (android.rs)
//! kompoz package web     [common] [--firefox | --webkit] [--threads]
//!     the static page (index.html, its JavaScript, the module) as a .zip, served as it is by any server (web.rs);
//!     with --threads also the threaded decoding module (decoder-threads.wasm, as `kompoz web build --threads`
//!     builds it), which the page's media decoders use on several threads where the hosting serves the page
//!     cross-origin isolated
//!
//! common: [--package <crate> | --manifest-path <Cargo.toml>] [--bin <name>] [--target <triple>]
//!         [--profile <name>] [--out <dir>] [--no-build] [--check]
//! ```
//!
//! What is made is listed in `SHA256SUMS` in the same folder (`sha256sum`'s format, merged: the lines of an earlier
//! run's files kept), signed into `SHA256SUMS.sig` where `KOMPOZ_SIGNING_KEY` holds the secret key of the manifest's
//! `[package.metadata.kompoz.updates] public_key` (release.rs): what an app's updater requires of a release.
//!
//! `--check` runs what was made as a user would get it: the archives unpacked (by the system's own tar, unzip),
//! the program started headless by a script that takes a shot and quits (lavapipe where no GPU is asked for),
//! the AppImage itself run (`--appimage-extract-and-run` without FUSE), the Flatpak run in its sandbox, the web
//! page served from the unpacked folder and opened in a headless browser, the APK's libraries and signature
//! checked; the desktop entry and AppStream metadata validated by desktop-file-validate and appstreamcli where
//! they are installed.

mod android;
pub(crate) mod app;
mod desktop;
mod libraries;
mod linux;
mod macos;
mod system;
mod web;
mod windows;

pub(crate) use app::App;
pub use app::Which;
pub(crate) use macos::host_target;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const USAGE: &str = "usage: kompoz package linux|windows|macos|android|web [--package <crate> | --manifest-path \
                     <Cargo.toml>] [--bin <name>] [--target <triple>] [--profile <name>] [--out <dir>] [--no-build] \
                     [--check] | linux: [--no-appimage] [--no-flatpak | --flatpak] [--no-deb | --deb] [--no-rpm | \
                     --rpm] [--no-aur | --aur] | windows: [--lavapipe <dir>] \
                     [--vulkan-loader <dll>] [--no-software-driver] [--mpv <dll or dir> | --no-mpv] | macos: [--no-dmg] | android: [--abi <abi>]… \
                     [--gradle | --no-gradle] [--bridges <dir>] [--bundle] [--release] [--keystore <file> \
                     [--key-alias <alias>]] [--online] | web: [--firefox | --webkit] [--threads]";

/// Whether the Flatpak is built.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Flatpak {
    /// Where flatpak-builder is (said where it isn't).
    WhereThere,
    Required,
    No,
}

/// Whether a package made by a tool of the system's is made (the .deb, the .rpm, the AUR's).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Made {
    /// Where its tool is (said where it isn't).
    WhereThere,
    Required,
    No,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    pub platform: String,
    pub which: Which,
    pub bin: Option<String>,
    pub target: Option<String>,
    pub profile: String,
    pub out: Option<PathBuf>,
    pub build: bool,
    pub check: bool,
    pub appimage: bool,
    pub flatpak: Flatpak,
    pub deb: Made,
    pub rpm: Made,
    pub aur: Made,
    pub no_dmg: bool,
    /// windows-dist's own options, passed on.
    pub windows: Vec<String>,
    pub abis: Vec<String>,
    pub online: bool,
    /// Android: Gradle or not (none: without where the app can be built so and the bridges are there).
    pub gradle: Option<bool>,
    /// Android: the prebuilt bridges' folder.
    pub bridges: Option<PathBuf>,
    /// Android: the app bundle too.
    pub bundle: bool,
    /// Android: a release build (not debuggable).
    pub release: bool,
    /// Android: the key store and the key's alias (none: the debug key).
    pub keystore: Option<PathBuf>,
    pub key_alias: Option<String>,
    /// The browser the web page is checked in.
    pub browser: crate::browser::Browser,
    /// The web: the threaded decoding module in the page too.
    pub threads: bool,
}

pub fn parse_options(args: &[&str]) -> Result<Options, String> {
    let (platform, rest) = args.split_first().ok_or(USAGE)?;
    if !matches!(*platform, "linux" | "windows" | "macos" | "android" | "web") {
        return Err(format!("{platform}?\n{USAGE}"));
    }
    let mut o = Options {
        platform: platform.to_string(),
        which: Which::Here,
        bin: None,
        target: None,
        profile: "release".into(),
        out: None,
        build: true,
        check: false,
        appimage: true,
        flatpak: Flatpak::WhereThere,
        deb: Made::WhereThere,
        rpm: Made::WhereThere,
        aur: Made::WhereThere,
        no_dmg: false,
        windows: Vec::new(),
        abis: Vec::new(),
        online: false,
        gradle: None,
        bridges: None,
        bundle: false,
        release: false,
        keystore: None,
        key_alias: None,
        browser: crate::browser::Browser::Chrome,
        threads: false,
    };
    let mut it = rest.iter();
    while let Some(&arg) = it.next() {
        let mut value = || it.next().map(|v| v.to_string()).ok_or_else(|| format!("{arg}: a value is missing"));
        match arg {
            "--package" | "-p" => o.which = Which::Package(value()?),
            "--manifest-path" => o.which = Which::Manifest(PathBuf::from(value()?)),
            "--bin" => o.bin = Some(value()?),
            "--target" => o.target = Some(value()?),
            "--profile" => o.profile = value()?,
            "--out" => o.out = Some(PathBuf::from(value()?)),
            "--no-build" => o.build = false,
            "--check" => o.check = true,
            "--no-appimage" if o.platform == "linux" => o.appimage = false,
            "--no-flatpak" if o.platform == "linux" => o.flatpak = Flatpak::No,
            "--flatpak" if o.platform == "linux" => o.flatpak = Flatpak::Required,
            "--no-deb" if o.platform == "linux" => o.deb = Made::No,
            "--deb" if o.platform == "linux" => o.deb = Made::Required,
            "--no-rpm" if o.platform == "linux" => o.rpm = Made::No,
            "--rpm" if o.platform == "linux" => o.rpm = Made::Required,
            "--no-aur" if o.platform == "linux" => o.aur = Made::No,
            "--aur" if o.platform == "linux" => o.aur = Made::Required,
            "--no-dmg" if o.platform == "macos" => o.no_dmg = true,
            "--lavapipe" | "--vulkan-loader" | "--mpv" if o.platform == "windows" => {
                let v = value()?;
                o.windows.extend([arg.to_string(), v]);
            }
            "--no-software-driver" | "--no-mpv" if o.platform == "windows" => o.windows.push(arg.to_string()),
            "--abi" if o.platform == "android" => o.abis.push(value()?),
            "--online" if o.platform == "android" => o.online = true,
            "--gradle" if o.platform == "android" => o.gradle = Some(true),
            "--no-gradle" if o.platform == "android" => o.gradle = Some(false),
            "--bridges" if o.platform == "android" => o.bridges = Some(PathBuf::from(value()?)),
            "--bundle" if o.platform == "android" => o.bundle = true,
            "--release" if o.platform == "android" => o.release = true,
            "--keystore" if o.platform == "android" => o.keystore = Some(PathBuf::from(value()?)),
            "--key-alias" if o.platform == "android" => o.key_alias = Some(value()?),
            "--firefox" if o.platform == "web" => o.browser = crate::browser::Browser::Firefox,
            "--webkit" if o.platform == "web" => o.browser = crate::browser::Browser::WebKit,
            "--threads" if o.platform == "web" => o.threads = true,
            other => return Err(format!("{other}?\n{USAGE}")),
        }
    }
    Ok(o)
}

/// `kompoz package …` run in `cwd`.
pub fn run(cwd: &Path, args: &[&str]) -> Result<(), String> {
    let o = parse_options(args)?;
    make(cwd, &o).map(|_| ())
}

/// The packages `o` asks for made; their paths.
pub fn make(cwd: &Path, o: &Options) -> Result<Vec<PathBuf>, String> {
    let app = app::load(cwd, &o.which, o.bin.as_deref())?;
    // (cargo runs in the app's workspace)
    let root = app.workspace.clone();
    let root = root.as_path();
    let out = o.out.clone().unwrap_or_else(|| app.target_dir.join("package"));
    // (absolute: the steps after run tools in other directories — flatpak-builder in its own, a checked program in
    // its run's — where a path relative to here would point elsewhere, as CI's `--out dist/…` did)
    let out = if out.is_absolute() {
        out
    } else {
        std::env::current_dir().map_err(|e| format!("the current directory: {e}"))?.join(out)
    };
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    println!("package: {} {} ({}) for {}", app.name, app.version, app.id, o.platform);
    // (the signing key checked against the manifest's before anything is built)
    let key = crate::release::signing_key(app.public_key(), crate::release::signing_key_from_env()?, false)?;
    let mut made = match o.platform.as_str() {
        "linux" => linux::run(root, &app, o, &out)?,
        "windows" => windows::run(root, &app, o, &out)?,
        "macos" => macos::run(root, &app, o, &out)?,
        "android" => android::run(root, &app, o, &out)?,
        _ => web::run(root, &app, o, &out)?,
    };
    // (SHA256SUMS of what was made, merged into the folder's: the lines of other runs' files kept)
    let files: Vec<PathBuf> =
        made.iter().filter(|p| p.is_file() && p.parent() == Some(out.as_path())).cloned().collect();
    if !files.is_empty() {
        made.extend(crate::release::write_sums(&out, &files, true, key.as_ref(), &app.package)?);
    }
    for path in &made {
        println!("package: {}", path.display());
    }
    Ok(made)
}

/// The app's program built (`--profile`, `--target`), or found built with `--no-build`: its path.
pub(crate) fn build_program(app: &App, o: &Options, target: Option<&str>) -> Result<PathBuf, String> {
    build_bin(app, o, target, &app.bin)
}

/// A program `bin` of the app's package built as [`build_program`] builds the app's own (a privileged helper's,
/// linux.rs), or found built with `--no-build`: its path.
pub(crate) fn build_bin(app: &App, o: &Options, target: Option<&str>, bin: &str) -> Result<PathBuf, String> {
    let profile_dir = match o.profile.as_str() {
        "dev" | "test" => "debug",
        "bench" => "release",
        p => p,
    };
    let built = |dir: &Path| {
        let dir = match target {
            Some(t) => dir.join(t).join(profile_dir),
            None => dir.join(profile_dir),
        };
        let exe = if target.is_some_and(|t| t.contains("-windows-")) || (target.is_none() && cfg!(windows)) {
            format!("{bin}.exe")
        } else {
            bin.to_string()
        };
        dir.join(exe)
    };
    if !o.build {
        let program = built(&app.target_dir);
        return if program.is_file() {
            Ok(program)
        } else {
            Err(format!("{}: not built (--no-build)", program.display()))
        };
    }
    let mut cargo = app.cargo("build");
    cargo.args(["--profile", &o.profile, "--bin", bin]);
    if let Some(t) = target {
        cargo.args(["--target", t]);
    }
    let status = cargo.status().map_err(|e| format!("cargo build: {e}"))?;
    if !status.success() {
        return Err(format!("cargo build of {}'s {bin}: {status}", app.package));
    }
    let program = built(&app.target_dir);
    if program.is_file() { Ok(program) } else { Err(format!("cargo build left no {}", program.display())) }
}

/// What is shipped of whose: KompozR's LICENSE and NOTICE (KompozR/), the app's own license files (<package>/),
/// the crates built into the program for `target` (crates/, THIRD-PARTY.txt: windows-dist's list), in `dir`.
pub(crate) fn licenses(root: &Path, app: &App, target: &str, dir: &Path) -> Result<(), String> {
    for (name, text) in crate::licenses::framework_notices(root, Some(&app.manifest))? {
        write_file(&dir.join("KompozR").join(format!("{name}.txt")), text.as_bytes(), 0o644)?;
    }
    for license in &app.licenses {
        let source = app.dir.join(license);
        let name = source.file_name().ok_or_else(|| format!("license {license}: no file name"))?;
        copy(&source, &dir.join(&app.package).join(name))?;
    }
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    crate::windows_dist::crate_licenses(&cargo, root, Some(&app.manifest), &app.package, target, &dir.join("crates"))?;
    Ok(())
}

pub(crate) fn copy(from: &Path, to: &Path) -> Result<(), String> {
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    std::fs::copy(from, to).map(|_| ()).map_err(|e| format!("{} → {}: {e}", from.display(), to.display()))
}

pub(crate) fn copy_tree(from: &Path, to: &Path) -> Result<(), String> {
    if from.is_dir() {
        let entries = std::fs::read_dir(from).map_err(|e| format!("{}: {e}", from.display()))?;
        for entry in entries.flatten() {
            copy_tree(&entry.path(), &to.join(entry.file_name()))?;
        }
        Ok(())
    } else {
        copy(from, to)
    }
}

/// A symbolic link `link` → `target` (Unix's; the packages that have them are made on Unix).
pub(crate) fn symlink(target: &str, link: &Path) -> Result<(), String> {
    if let Some(parent) = link.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    #[cfg(unix)]
    return std::os::unix::fs::symlink(target, link).map_err(|e| format!("{}: {e}", link.display()));
    #[cfg(not(unix))]
    Err(format!("{}: symbolic links are made on Unix only (→ {target})", link.display()))
}

/// Writes `text` into `path` (its folders made), with `mode` on Unix.
pub(crate) fn write_file(path: &Path, text: &[u8], mode: u32) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
            .map_err(|e| format!("{}: {e}", path.display()))?;
    }
    #[cfg(not(unix))]
    let _ = mode;
    Ok(())
}

/// Runs `command`; an error naming it if it can't run or fails.
pub(crate) fn run_checked(command: &mut Command) -> Result<(), String> {
    let name = format!("{command:?}");
    let status = command.status().map_err(|e| format!("{name}: {e}"))?;
    if status.success() { Ok(()) } else { Err(format!("{name}: {status}")) }
}

/// A shared library of the system's by its soname (ldconfig's cache, else the usual folders), where it is.
pub fn find_system_library(soname: &str) -> Option<PathBuf> {
    libraries::find_library(soname)
}

/// A program on PATH (its path), or none.
pub(crate) fn on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|dir| dir.join(name)).find(|p| p.is_file())
}

/// Mesa's lavapipe's driver file (Linux's), where it is installed.
pub(crate) fn lavapipe_icd() -> Option<PathBuf> {
    ["/usr/share/vulkan/icd.d", "/usr/local/share/vulkan/icd.d", "/etc/vulkan/icd.d"].iter().find_map(|dir| {
        std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).find(|p| {
            p.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("lvp_icd") && n.to_string_lossy().ends_with(".json"))
        })
    })
}

/// The script a packaged program is checked with: a shot after its first frames, frames more (the web sends its
/// shot on after it is taken), then quit.
pub(crate) const CHECK_SCRIPT: &str = "wait 30;shot check.png;wait 10;quit";

/// `program` (with `env`) run headless in `dir` by [`CHECK_SCRIPT`]: it must end well, its shot be a picture, its
/// log hold no GPU validation error. On Linux on lavapipe where no driver is named (as CI's checks run).
pub(crate) fn run_headless(program: &Path, env: &[(&str, &str)], dir: &Path) -> Result<(), String> {
    run_by_script(Command::new(program), env, dir)
}

pub(crate) fn run_by_script(command: Command, env: &[(&str, &str)], dir: &Path) -> Result<(), String> {
    run_by_script_shot(command, env, dir, &dir.join("check.png"), false)
}

/// The line a wrapper prints after the program with its exit status (`status_in_log`), where what runs it doesn't
/// pass the status on (Flathub's flatpak-builder: its `--run` ends with 1 whatever ran).
pub(crate) const EXIT_MARKER: &str = "kompoz-check-exit:";

/// [`run_by_script`] with the shot landing at `shot` (a sandbox's own folder, as the program sees it written), the
/// program's status read from its log's [`EXIT_MARKER`] line with `status_in_log`.
pub(crate) fn run_by_script_shot(
    mut command: Command,
    env: &[(&str, &str)],
    dir: &Path,
    shot: &Path,
    status_in_log: bool,
) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let _ = std::fs::remove_file(shot);
    if cfg!(target_os = "linux")
        && std::env::var_os("VK_DRIVER_FILES").is_none()
        && std::env::var_os("VK_ICD_FILENAMES").is_none()
        && let Some(icd) = lavapipe_icd()
    {
        command.env("VK_DRIVER_FILES", icd);
    }
    if cfg!(windows) {
        command.env("KOMPOZ_GPU_SOFTWARE", "1");
    }
    command
        .current_dir(dir)
        .env("KOMPOZ_HEADLESS", "1")
        .env("KOMPOZ_SCRIPT", CHECK_SCRIPT)
        .env_remove("KOMPOZ_STATE_FILE")
        .envs(env.iter().copied())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let shown = format!("{:?}", command.get_program());
    let output = command.output().map_err(|e| format!("{shown}: {e}"))?;
    let log = format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    let _ = std::fs::write(dir.join("check.log"), &log);
    if status_in_log {
        let status = log.lines().find_map(|l| l.trim().strip_prefix(EXIT_MARKER)).map(str::trim);
        if status != Some("0") {
            return Err(format!("{shown}: the program ended with {}:\n{log}", status.unwrap_or("no status")));
        }
    } else if !output.status.success() {
        return Err(format!("{shown} ended with {}:\n{log}", output.status));
    }
    if log.contains("GPU validation") {
        return Err(format!("{shown}: GPU validation errors:\n{log}"));
    }
    let bytes = std::fs::read(shot).map_err(|e| format!("{shown} took no shot ({e}):\n{log}"))?;
    let picture = kompoz_api_index::png::decode(&bytes).map_err(|e| format!("{}: {e}", shot.display()))?;
    if picture.width == 0 || picture.height == 0 || picture.rgba.chunks(4).all(|p| p == &picture.rgba[..4]) {
        return Err(format!("{}: an empty shot ({}×{}, one color)", shot.display(), picture.width, picture.height));
    }
    println!(
        "package: checked: {shown} ran headless, its shot {}×{}: {}",
        picture.width,
        picture.height,
        shot.display()
    );
    Ok(())
}

/// A file's SHA-256 in hex.
pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    let mut hash = crate::sha256::Sha256::new();
    hash.update(bytes);
    hash.digest().iter().map(|b| format!("{b:02x}")).collect()
}

/// `url` downloaded once into `cache` as `name` (curl), its SHA-256 `sha256`: the cached copy where it is there
/// and right; else downloaded and checked (a wrong one removed, an error).
pub(crate) fn download_pinned(url: &str, sha256: &str, cache: &Path, name: &str) -> Result<PathBuf, String> {
    let path = cache.join(name);
    if let Ok(bytes) = std::fs::read(&path) {
        if sha256_hex(&bytes) == sha256 {
            return Ok(path);
        }
        let _ = std::fs::remove_file(&path);
    }
    std::fs::create_dir_all(cache).map_err(|e| format!("{}: {e}", cache.display()))?;
    let partial = cache.join(format!("{name}.part"));
    println!("package: downloading {url}");
    run_checked(Command::new("curl").args(["-fsSL", "--retry", "3", "-o"]).arg(&partial).arg(url))?;
    let bytes = std::fs::read(&partial).map_err(|e| format!("{}: {e}", partial.display()))?;
    let got = sha256_hex(&bytes);
    if got != sha256 {
        let _ = std::fs::remove_file(&partial);
        return Err(format!("{url}: its SHA-256 is {got}, not the pinned {sha256}"));
    }
    std::fs::rename(&partial, &path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
}

/// The user's cache for KompozR's tools (`$XDG_CACHE_HOME/kompoz`, else ~/.cache/kompoz).
pub(crate) fn cache_dir() -> PathBuf {
    std::env::var_os("XDG_CACHE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .unwrap_or_else(std::env::temp_dir)
        .join("kompoz")
}

/// A zip unpacked into `into` by the system's `unzip` (else bsdtar, else `tar`, which reads zips on Windows and
/// macOS): what a user's own tool makes of it.
pub(crate) fn unzip(zip: &Path, into: &Path) -> Result<(), String> {
    let _ = std::fs::remove_dir_all(into);
    std::fs::create_dir_all(into).map_err(|e| format!("{}: {e}", into.display()))?;
    if on_path("unzip").is_some() {
        return run_checked(Command::new("unzip").arg("-q").arg(zip).arg("-d").arg(into));
    }
    let tar = if on_path("bsdtar").is_some() { "bsdtar" } else { "tar" };
    run_checked(Command::new(tar).arg("-xf").arg(zip).arg("-C").arg(into))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_are_read() {
        let o = parse_options(&["linux", "--package", "counter", "--check", "--no-flatpak"]).unwrap();
        assert_eq!(o.platform, "linux");
        assert_eq!(o.which, Which::Package("counter".into()));
        assert!(o.check && o.build && o.appimage);
        assert_eq!(o.flatpak, Flatpak::No);
        assert_eq!((o.deb, o.rpm, o.aur), (Made::WhereThere, Made::WhereThere, Made::WhereThere));
        let o = parse_options(&["linux", "--deb", "--no-rpm", "--aur"]).unwrap();
        assert_eq!((o.deb, o.rpm, o.aur), (Made::Required, Made::No, Made::Required));
        assert!(parse_options(&["windows", "--deb"]).is_err());
        let o = parse_options(&["windows", "--lavapipe", "mesa", "--no-software-driver"]).unwrap();
        assert_eq!(o.windows, ["--lavapipe", "mesa", "--no-software-driver"]);
        let o = parse_options(&["windows", "--mpv", "mpv-dev", "--no-mpv"]).unwrap();
        assert_eq!(o.windows, ["--mpv", "mpv-dev", "--no-mpv"]);
        assert!(parse_options(&["linux", "--mpv", "mpv-dev"]).is_err());
        assert_eq!(o.which, Which::Here);
        let o = parse_options(&["android", "--abi", "x86_64", "--manifest-path", "app/Cargo.toml"]).unwrap();
        assert_eq!(
            (o.abis.as_slice(), &o.which),
            (&["x86_64".to_string()][..], &Which::Manifest("app/Cargo.toml".into()))
        );
        assert!(parse_options(&["linux", "--no-dmg"]).is_err());
        assert!(parse_options(&["web", "--threads"]).unwrap().threads);
        assert!(!parse_options(&["web"]).unwrap().threads);
        assert!(parse_options(&["linux", "--threads"]).is_err());
        assert!(parse_options(&["solaris"]).is_err());
        assert!(parse_options(&[]).is_err());
    }
}
