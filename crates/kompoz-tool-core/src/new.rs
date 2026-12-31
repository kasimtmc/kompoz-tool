//! `kompoz new <name> [--kotlin | --rust] [--path <dir>] [--id <id>] [--title <text>] [--framework <source>]
//! [--git] [--android] [--web] [--force]`: a new KompozR app's crate, `<dir>/<name>/` (the current folder's unless
//! `--path`), that builds and runs as it is:
//!
//! ```text
//! Cargo.toml        kompoz (crates.io's, KompozR's Git repository at this tool's version's tag, or a checkout by
//!                   path: framework.rs, `--framework`) and kompoz-platform's build helper; [package.metadata.kompoz]
//!                   (name, id, icons: what `kompoz package` reads); outside KompozR a workspace of its own (with its
//!                   profile for Android; from a checkout its Cargo.lock: the crates' versions KompozR is tested with)
//! src/lib.rs        the app (TITLE, its composable `App`, `android_app!`: the library Android loads)
//! src/app.kr        its UI in Kotlin's syntax (the default, --kotlin; Compose's own words), or in lib.rs in Rust's
//!                   (--rust)
//! src/main.rs       the desktop's and the web's program: a window showing `App`
//! build.rs          Windows' resources (icon, manifest, version)
//! icons/            its icon (16, 32, 48, 256 pixels: drawn here; replace them with your own)
//! README.md, .gitignore
//! .github/workflows/release.yml
//!                   (outside KompozR's workspace) its release on a pushed tag: packaged on each desktop's runner,
//!                   SHA256SUMS over the files and its signature (`kompoz release sign`, the repository's secret
//!                   KOMPOZ_SIGNING_KEY), the AppImage's .zsync attached: what the app's updater checks
//! android/         with --android: its Gradle project (KompozR's Android side found through `cargo metadata`, its
//!                   library built by cargo-ndk), made of the tool's copy of KompozR's showcase's
//! .cargo/config.toml  with --web the web's check (`cargo +nightly check-web`)
//! ```
//!
//! `kompoz new --library <name>` makes a library on top of KompozR instead (templates/library/; the rules it keeps
//! are KompozR's docs/reference/en/libraries.md): its manifest (`part = "library"`, the core it works with, `kompoz`
//! without default features), `src/lib.rs` (a composable and the `prelude`), `tests/<crate>.rs` (a headless test on
//! one thread), README.md, .gitignore.
//!
//! Under a KompozR checkout's examples/ (taken by path) an app is a member of its workspace (as the examples are);
//! elsewhere its own workspace. The id (reverse DNS) is `--id`, else `com.example.<name>`: change it to yours before
//! shipping.

use crate::framework::{self, Source, toml_text};
use kompoz_api_index::png::{self, Picture};
use std::path::{Path, PathBuf};

const CARGO_TOML: &str = include_str!("../templates/new/Cargo.toml.in");
const BUILD_RS: &str = include_str!("../templates/new/build.rs.in");
const MAIN_RS: &str = include_str!("../templates/new/main.rs.in");
const LIB_KOTLIN: &str = include_str!("../templates/new/lib-kotlin.rs.in");
const APP_KR: &str = include_str!("../templates/new/app.kr.in");
const LIB_RUST: &str = include_str!("../templates/new/lib-rust.rs.in");
// (stage 20) The app's release workflow: its packages, SHA256SUMS and its signature, the AppImage's .zsync
const RELEASE_WORKFLOW: &str = include_str!("../templates/new/release.yml.in");
const LIBRARY_TOML: &str = include_str!("../templates/library/Cargo.toml.in");
const LIBRARY_RS: &str = include_str!("../templates/library/lib.rs.in");
const LIBRARY_TEST: &str = include_str!("../templates/library/test.rs.in");
/// KompozR's minimum Rust, which a new library declares (`rust-version`).
pub const MSRV: &str = "1.95";
const SETTINGS_GRADLE: &str = include_str!("../templates/new/android/settings.gradle.kts.in");
const MANIFEST_XML: &str = include_str!("../templates/new/android/AndroidManifest.xml.in");
const MAIN_ACTIVITY: &str = include_str!("../templates/new/android/MainActivity.kt.in");
// (KompozR's showcase's Gradle project is the one kept up to date: the new one is made of the tool's copy of its
// files, templates/new/android/showcase/, compared with a checkout's by the tests)
const ROOT_GRADLE: &str = include_str!("../templates/new/android/showcase/build.gradle.kts");
const SHOWCASE_SETTINGS: &str = include_str!("../templates/new/android/showcase/settings.gradle.kts");
const APP_GRADLE: &str = include_str!("../templates/new/android/showcase/app/build.gradle.kts");
const GRADLE_PROPERTIES: &str = include_str!("../templates/new/android/showcase/gradle.properties");
const THEMES: &str = include_str!("../templates/new/android/showcase/app/src/main/res/values/themes.xml");
const THEMES_NIGHT: &str = include_str!("../templates/new/android/showcase/app/src/main/res/values-night/themes.xml");
/// The Gradle wrapper: the showcase's, as it is.
pub(crate) const GRADLE_WRAPPER: [(&str, &[u8]); 4] = [
    ("gradlew", include_bytes!("../templates/new/android/showcase/gradlew")),
    ("gradlew.bat", include_bytes!("../templates/new/android/showcase/gradlew.bat")),
    (
        "gradle/wrapper/gradle-wrapper.jar",
        include_bytes!("../templates/new/android/showcase/gradle/wrapper/gradle-wrapper.jar"),
    ),
    (
        "gradle/wrapper/gradle-wrapper.properties",
        include_bytes!("../templates/new/android/showcase/gradle/wrapper/gradle-wrapper.properties"),
    ),
];

const USAGE: &str = "usage: kompoz new <name> [--kotlin | --rust] [--path <dir>] [--id <reverse DNS>] [--title <text>] \
                     [--framework path:<checkout> | git[:<url>[#tag=…]] | crates-io[:<version>]] [--git] [--android] \
                     [--web] [--force]\n       kompoz new --library <name> [--path <dir>] [--title <text>] [--framework …] [--git] [--force]";

/// What `kompoz new` makes.
#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    /// The app's crate's name (and its folder's).
    pub name: String,
    /// Its UI in Kotlin's syntax (else in Rust's).
    pub kotlin: bool,
    /// The folder it is made in (else the current one).
    pub path: Option<PathBuf>,
    pub id: Option<String>,
    pub title: Option<String>,
    /// Where it takes KompozR from (else [`Source::default_for_new`]).
    pub framework: Option<Source>,
    pub android: bool,
    pub web: bool,
    /// Writes over the files of a folder that isn't empty.
    pub force: bool,
    /// A library on top of KompozR, not an app.
    pub library: bool,
}

impl Options {
    /// The options of an app `name` with every default.
    pub fn new(name: &str) -> Options {
        Options {
            name: name.into(),
            kotlin: true,
            path: None,
            id: None,
            title: None,
            framework: None,
            android: false,
            web: false,
            force: false,
            library: false,
        }
    }
}

/// `kompoz new`'s arguments.
pub fn parse_options(args: &[&str]) -> Result<Options, String> {
    let mut o = Options::new("");
    let mut it = args.iter();
    while let Some(&arg) = it.next() {
        let mut value = || it.next().map(|v| v.to_string()).ok_or_else(|| format!("{arg}: a value is missing"));
        match arg {
            "--kotlin" => o.kotlin = true,
            "--rust" => o.kotlin = false,
            "--path" => o.path = Some(PathBuf::from(value()?)),
            "--id" => o.id = Some(value()?),
            "--title" => o.title = Some(value()?),
            "--git" => o.framework = Some(Source::parse("git")?),
            "--framework" => o.framework = Some(Source::parse(&value()?)?),
            "--android" => o.android = true,
            "--web" => o.web = true,
            "--force" => o.force = true,
            "--library" => o.library = true,
            a if a.starts_with('-') => return Err(format!("{a}?\n{USAGE}")),
            a if o.name.is_empty() => o.name = a.to_string(),
            a => return Err(format!("{a}?\n{USAGE}")),
        }
    }
    if o.name.is_empty() {
        return Err(USAGE.into());
    }
    check_name(&o.name)?;
    if o.library && (o.android || o.web || o.id.is_some()) {
        return Err("--library: a library has no --android, --web or --id of its own (its platform parts: KompozR's \
                    docs/reference/en/libraries.md)"
            .into());
    }
    Ok(o)
}

/// A crate's name as Cargo takes one, which is also a program's and a library's: ASCII letters, digits, `-`, `_`,
/// starting with a letter; not a name Rust or the platforms keep.
fn check_name(name: &str) -> Result<(), String> {
    let ok = name.starts_with(|c: char| c.is_ascii_lowercase())
        && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
        && name.len() <= 64;
    let kept = ["test", "std", "core", "alloc", "proc_macro", "kompoz", "self", "crate", "super", "build", "main"];
    if !ok || kept.contains(&name) || name.starts_with("kompoz-") {
        return Err(format!(
            "{name}: not an app's name (lowercase ASCII letters, digits, - and _, starting with a letter; not a \
             name Rust or KompozR keeps)"
        ));
    }
    Ok(())
}

/// A title from a name (`my-notes` → `My Notes`).
pub(crate) fn title_of(name: &str) -> String {
    name.split(['-', '_'])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            c.next().map(|f| f.to_uppercase().chain(c).collect::<String>()).unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// `template` with each `{{key}}` replaced; a key left over is an error (a template and its values out of step).
fn fill(template: &str, values: &[(&str, &str)]) -> Result<String, String> {
    let mut text = template.to_string();
    for (key, value) in values {
        text = text.replace(&format!("{{{{{key}}}}}"), value);
    }
    match text.find("{{") {
        Some(at) => Err(format!("a template's value missing: {}", &text[at..text.len().min(at + 30)])),
        None => Ok(text),
    }
}

/// (stage 20) The app's release workflow (templates/new/release.yml.in) for the app `title`: its placeholders
/// filled, GitHub's own expressions (`${{ secrets.… }}`, a space inside their braces) kept as they are. The title is
/// written into a shell string and a comment: its quotes, `$`, backquotes, backslashes and control characters left
/// out.
fn release_workflow(title: &str) -> Result<String, String> {
    let title: String = title.chars().filter(|c| !matches!(c, '"' | '$' | '`' | '\\') && !c.is_control()).collect();
    let text = RELEASE_WORKFLOW.replace("{{title}}", title.trim());
    match text.match_indices("{{").find(|(at, _)| !text[at + 2..].starts_with(' ')) {
        Some((at, _)) => Err(format!("the release workflow's value missing: {}", &text[at..text.len().min(at + 30)])),
        None => Ok(text),
    }
}

/// `text` with `from` replaced by `to`, which must be in it (the showcase's Gradle files changed: this says where).
fn replaced(text: &str, from: &str, to: &str) -> Result<String, String> {
    if !text.contains(from) {
        return Err(format!("the showcase's Gradle files no longer hold `{from}`: kompoz-tool's new.rs follows them"));
    }
    Ok(text.replace(from, to))
}

/// The app's icon at `size` pixels: a rounded square of KompozR's purple, lighter at the top, with a white ring
/// (4×4 samples a pixel). Meant to be replaced; the packages need one from the start.
fn icon(size: usize) -> Picture {
    let mut rgba = Vec::with_capacity(size * size * 4);
    let s = size as f32;
    let radius = s * 0.22;
    for y in 0..size {
        for x in 0..size {
            let (mut inside, mut ring) = (0.0f32, 0.0f32);
            for sy in 0..4 {
                for sx in 0..4 {
                    let px = x as f32 + (sx as f32 + 0.5) / 4.0;
                    let py = y as f32 + (sy as f32 + 0.5) / 4.0;
                    // (the rounded square: the distance past its corners' circles)
                    let qx = (px - s / 2.0).abs() - (s / 2.0 - radius);
                    let qy = (py - s / 2.0).abs() - (s / 2.0 - radius);
                    let outside = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - radius;
                    if outside <= 0.0 {
                        inside += 1.0 / 16.0;
                        let d = (px - s / 2.0).hypot(py - s / 2.0);
                        if (d - s * 0.26).abs() <= s * 0.07 {
                            ring += 1.0 / 16.0;
                        }
                    }
                }
            }
            let t = y as f32 / s;
            let base = [0x7f as f32 - 40.0 * t, 0x67 as f32 - 40.0 * t, 0xbe as f32 - 30.0 * t];
            let mix = |c: f32| if inside > 0.0 { (c * (inside - ring) + 255.0 * ring) / inside } else { 0.0 };
            rgba.extend([mix(base[0]), mix(base[1]), mix(base[2])].map(|c| c.round().clamp(0.0, 255.0) as u8));
            rgba.push((inside * 255.0).round() as u8);
        }
    }
    Picture { width: size, height: size, rgba }
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// The umbrella's features the new app enables: its template uses Material 3 (`kompoz` alone is the core; each
/// library is its feature, the guide's "Features" table).
pub const APP_FEATURES: &str = "[\"material3\"]";

/// `kompoz new …`.
pub fn run(args: &[&str]) -> Result<(), String> {
    create(&parse_options(args)?).map(|_| ())
}

/// The app `o` describes made; its folder.
pub fn create(o: &Options) -> Result<PathBuf, String> {
    check_name(&o.name)?;
    let source = o.framework.clone().unwrap_or_else(Source::default_for_new);
    // (a checkout's root without Windows' verbatim prefix: a path dependency written `//?/D:/…` is no URL cargo takes)
    let source = match source {
        Source::Path(root) => {
            let root = crate::project::canonical(&root)?;
            if !framework::is_checkout(&root) {
                return Err(format!("{}: not a checkout of KompozR (no crates/core/kompoz)", root.display()));
            }
            Source::Path(root)
        }
        other => other,
    };
    let parent = match &o.path {
        Some(p) => p.clone(),
        None => std::env::current_dir().map_err(|e| format!("the current folder: {e}"))?,
    };
    std::fs::create_dir_all(&parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    let parent = crate::project::canonical(&parent)?;
    let dir = parent.join(&o.name);
    if dir.exists() && !o.force && std::fs::read_dir(&dir).map(|mut d| d.next().is_some()).unwrap_or(true) {
        return Err(format!("{}: there already (--force writes over its files)", dir.display()));
    }
    // (under a checkout's examples/: a member of its workspace, as the examples are; crates/ is KompozR's own;
    // anywhere else, KompozR's checkout too, a workspace of its own)
    let checkout = match &source {
        Source::Path(root) => Some(root.clone()),
        _ => None,
    };
    let member = checkout.as_ref().is_some_and(|root| parent == root.join("examples"));
    if let Some(root) = &checkout
        && (parent == root.join("crates") || framework::CRATE_GROUPS.iter().any(|g| parent == root.join(g)))
    {
        return Err(format!("{}: crates/ holds KompozR's own crates: an app goes elsewhere", dir.display()));
    }
    let crate_name = o.name.replace('-', "_");
    let title = o.title.clone().unwrap_or_else(|| title_of(&o.name));
    if o.library {
        return library(o, &dir, &source, &checkout, member, &crate_name, &title);
    }
    let id = o.id.clone().unwrap_or_else(|| format!("com.example.{crate_name}"));
    crate::package::app::validate_id(&id)?;
    // (Android's package and Kotlin's: each part an identifier)
    if id.split('.').any(|p| p.contains('-')) {
        return Err(format!("{id}: Android's and Kotlin's package names have no `-`: use `_`"));
    }
    let version = match &checkout {
        Some(root) => framework::checkout_facts(root)?.0,
        None => framework::FRAMEWORK_VERSION.to_string(),
    };
    let relative_to = member.then_some(dir.as_path());
    let kompoz = format!("{{ {}, features = {APP_FEATURES} }}", source.dependency("kompoz", relative_to)?);
    let platform = format!("{{ {}, default-features = false }}", source.dependency("kompoz-platform", relative_to)?);
    let workspace = if member {
        String::new()
    } else {
        "\n# A workspace of its own (not a member of a workspace above it).\n[workspace]\n\n# Android's library (cargo-ndk's \
         build, `android/`): optimized as a release build, its line tables kept for the backtraces a panic logs.\n\
         [profile.android]\ninherits = \"release\"\ndebug = \"line-tables-only\"\n"
            .to_string()
    };
    let kotlin_package = id.clone();
    // (stage 20: the packages' icon the running app's own too, where its KompozR has `app_icon!()`; explicit, it
    // comes before a window's and a tray's)
    let (icon_call, icon_note) = if source.has_app_icon() {
        (
            "\n        .icon_bytes(kompoz::app_icon!())",
            ";\n    // its icon theirs too, embedded from `icons` by app_icon!: its notifications have it before any window",
        )
    } else {
        ("", "")
    };
    let values: [(&str, &str); 11] = [
        ("icon", icon_call),
        ("icon_note", icon_note),
        ("name", &o.name),
        ("crate", &crate_name),
        ("title", &toml_text(&title)),
        ("id", &id),
        ("kotlin_package", &kotlin_package),
        ("kompoz", &kompoz),
        ("kompoz_platform", &platform),
        ("workspace", &workspace),
        ("version", &version),
    ];
    write(&dir.join("Cargo.toml"), fill(CARGO_TOML, &values)?.as_bytes())?;
    write(&dir.join("build.rs"), fill(BUILD_RS, &values)?.as_bytes())?;
    write(&dir.join("src/main.rs"), fill(MAIN_RS, &values)?.as_bytes())?;
    if o.kotlin {
        write(&dir.join("src/lib.rs"), fill(LIB_KOTLIN, &values)?.as_bytes())?;
        write(&dir.join("src/app.kr"), fill(APP_KR, &values)?.as_bytes())?;
    } else {
        write(&dir.join("src/lib.rs"), fill(LIB_RUST, &values)?.as_bytes())?;
    }
    for size in [16, 32, 48, 256] {
        write(&dir.join(format!("icons/icon-{size}.png")), &png::encode(&icon(size)))?;
    }
    write(
        &dir.join(".gitignore"),
        b"/target\n/android/.gradle\n/android/build\n/android/app/build\n/android/local.properties\n",
    )?;
    // (a checkout's lock file: the crates' versions KompozR is tested with)
    if let Some(root) = checkout.as_ref().filter(|_| !member)
        && root.join("Cargo.lock").is_file()
    {
        std::fs::copy(root.join("Cargo.lock"), dir.join("Cargo.lock")).map_err(|e| format!("Cargo.lock: {e}"))?;
    }
    if o.web && !member {
        write(
            &dir.join(".cargo/config.toml"),
            "[alias]\n\
             # The web's check (wasm32-unknown-unknown), as KompozR's: std rebuilt with unwinding (Kotlin's exceptions and\n\
             # jumps unwind), the standard exception-handling instructions: `cargo +nightly check-web`.\n\
             check-web = [\"check\", \"--target\", \"wasm32-unknown-unknown\", \"-Zbuild-std=std,panic_unwind\", \"--config\", \
             \"target.wasm32-unknown-unknown.rustflags = ['-Cpanic=unwind', '-Cllvm-args=-wasm-use-legacy-eh=false']\"]\n"
                .as_bytes(),
        )?;
    }
    if o.android {
        android_project(&dir, &values, &o.name, &id)?;
    }
    // (stage 20: its release, where it is a repository of its own; KompozR's examples are released by KompozR's)
    if !member {
        write(&dir.join(".github/workflows/release.yml"), release_workflow(&title)?.as_bytes())?;
    }
    write(&dir.join("README.md"), readme(o, &title, &id).as_bytes())?;
    println!("new: {} ({}, {id}) in {}", title, if o.kotlin { "Kotlin's syntax" } else { "Rust's" }, dir.display());
    println!("new: cd {} && cargo run", dir.display());
    Ok(dir)
}

/// The core releases a library made with the core `version` declares it works with: that minor release (`0.3.2` →
/// `0.3`; `1.4.0` → `1`), in Cargo's requirement syntax.
fn core_requirement(version: &str) -> String {
    let mut parts = version.split('.');
    match (parts.next(), parts.next()) {
        (Some("0"), Some(minor)) => format!("0.{minor}"),
        (Some(major), _) => major.to_string(),
        _ => version.to_string(),
    }
}

/// The core release a library made with KompozR from `source` works with: a checkout's tested set's (its
/// `crates/core/kompoz/kompoz-set.txt`'s `core`; a checkout without one, its version); else the release `source`
/// names (crates.io's version, a Git tag): up to 0.6.0 that number itself (a set's number was its core's), the
/// tool's own release's core ([`framework::FRAMEWORK_CORE`]) for its release, and from 0.7.0 (`kompoz`'s version
/// its set's own number) otherwise unknown here: said, with what to do. A branch's or a revision's: the tool's
/// release's.
fn library_core(source: &Source, checkout: Option<&Path>) -> Result<String, String> {
    if let Some(root) = checkout {
        let set = root.join("crates/core/kompoz/kompoz-set.txt");
        return match std::fs::read_to_string(&set) {
            Ok(text) => {
                let set = kompoz_api_index::compat::Set::parse(&text).map_err(|e| format!("{}: {e}", set.display()))?;
                let core = set.core.ok_or_else(|| format!("{}: no `core` line", root.display()))?;
                Ok(core.to_string())
            }
            Err(_) => Ok(framework::checkout_facts(root)?.0),
        };
    }
    let release = match source {
        Source::Registry { version } => Some(version.trim_start_matches(['=', '^', '~']).to_string()),
        Source::Git { reference: framework::GitReference::Tag(tag), .. } => {
            Some(tag.trim_start_matches('v').to_string())
        }
        _ => None,
    };
    let Some(release) = release else { return Ok(framework::FRAMEWORK_CORE.to_string()) };
    if framework::minor_requirement(&release) == framework::minor_requirement(framework::FRAMEWORK_VERSION) {
        return Ok(framework::FRAMEWORK_CORE.to_string());
    }
    let mut parts = release.split('.').map(|p| p.parse::<u64>());
    match (parts.next(), parts.next()) {
        (Some(Ok(major)), Some(Ok(minor))) if (major, minor) < framework::SET_NUMBERS_SINCE => Ok(release),
        _ => Err(format!(
            "kompoz {release}: the core of its set isn't known to this tool (from KompozR 0.7.0 `kompoz`'s version is \
             its tested set's own number): make the library with --framework path:<a checkout of that release>, or \
             set its [package.metadata.kompoz] core to the `core` line of that release's \
             crates/core/kompoz/kompoz-set.txt"
        )),
    }
}

/// `kompoz new --library`: the library `o` names, in `dir`.
fn library(
    o: &Options,
    dir: &Path,
    source: &Source,
    checkout: &Option<PathBuf>,
    member: bool,
    crate_name: &str,
    title: &str,
) -> Result<PathBuf, String> {
    let version = library_core(source, checkout.as_deref())?;
    let relative_to = member.then_some(dir);
    let dependency = source.dependency("kompoz", relative_to)?;
    let kompoz = format!("{{ {dependency}, default-features = false }}");
    let kompoz_test = format!("{{ {dependency}, features = [\"test\"] }}");
    let workspace =
        if member { "" } else { "\n# A workspace of its own (not a member of a workspace above it).\n[workspace]\n" };
    let core = core_requirement(&version);
    let values: [(&str, &str); 8] = [
        ("name", &o.name),
        ("crate", crate_name),
        ("title", &toml_text(title)),
        ("msrv", MSRV),
        ("core", &core),
        ("kompoz", &kompoz),
        ("kompoz_test", &kompoz_test),
        ("workspace", workspace),
    ];
    write(&dir.join("Cargo.toml"), fill(LIBRARY_TOML, &values)?.as_bytes())?;
    write(&dir.join("src/lib.rs"), fill(LIBRARY_RS, &values)?.as_bytes())?;
    write(&dir.join(format!("tests/{crate_name}.rs")), fill(LIBRARY_TEST, &values)?.as_bytes())?;
    write(&dir.join(".gitignore"), b"/target\n")?;
    let readme = format!(
        "# {title}\n\nA library for [KompozR](https://github.com/kasimtmc/KompozR) apps, made with `kompoz new --library`.\n\n\
         ```rust\nuse {crate_name}::prelude::*;\n\nGreeting(name = \"KompozR\".to_string());\n```\n\n\
         It works with KompozR's core {core} (`[package.metadata.kompoz] core`). Its test: `cargo test`.\n\n\
         The rules a KompozR library keeps (its name, manifest, API, Kotlin syntax, platform parts, licences, tests):\n\
         KompozR's [libraries](https://github.com/kasimtmc/KompozR/blob/main/docs/reference/en/libraries.md) page.\n"
    );
    write(&dir.join("README.md"), readme.as_bytes())?;
    println!("new: the library {title} (KompozR's core {core}) in {}", dir.display());
    println!("new: cd {} && cargo test", dir.display());
    Ok(dir.to_path_buf())
}

/// An app's Android Gradle project made for it in `place` (`place/android/`) where it has none of its own (`kompoz
/// package android`, `kompoz dev android`): `new --android`'s, naming the app's crate folder `crate_dir` by its
/// absolute path instead of `..`. Made anew each time (Gradle's own build output in it is kept).
pub(crate) fn hosted_android_project(
    place: &Path,
    crate_dir: &Path,
    package: &str,
    title: &str,
    id: &str,
) -> Result<(), String> {
    let crate_name = package.replace('-', "_");
    let values =
        [("name", package), ("crate", crate_name.as_str()), ("title", title), ("kotlin_package", id), ("id", id)];
    android_project(place, &values, package, id)?;
    let path = |p: &Path| p.to_string_lossy().replace('\\', "/").replace('"', "\\\"");
    let android = place.join("android");
    for (file, from, to) in [
        (
            "settings.gradle.kts",
            "rootDir.resolve(\"../Cargo.toml\")",
            format!("File(\"{}\")", path(&crate_dir.join("Cargo.toml"))),
        ),
        ("app/build.gradle.kts", "rootProject.file(\"..\")", format!("File(\"{}\")", path(crate_dir))),
    ] {
        let at = android.join(file);
        let text = std::fs::read_to_string(&at).map_err(|e| format!("{}: {e}", at.display()))?;
        write(&at, replaced(&text, from, &to)?.as_bytes())?;
    }
    Ok(())
}

/// The Android Gradle project (android/): the showcase's, its workspace the app's folder and its crate the app's.
pub(crate) fn android_project(dir: &Path, values: &[(&str, &str)], package: &str, id: &str) -> Result<(), String> {
    let android = dir.join("android");
    // (the template's head, then the showcase's KompozR modules block: the app's crate its own, its manifest beside)
    let at = SHOWCASE_SETTINGS.find("// The app's crate").ok_or(
        "the showcase's settings.gradle.kts no longer holds `// The app's crate`: kompoz-tool's new.rs follows it",
    )?;
    let mut modules = replaced(&SHOWCASE_SETTINGS[at..], ".orElse(\"showcase\")", &format!(".orElse(\"{package}\")"))?;
    modules = replaced(&modules, "rootDir.resolve(\"../../../Cargo.toml\")", "rootDir.resolve(\"../Cargo.toml\")")?;
    modules = replaced(&modules, "KompozR's\n// workspace, three folders up.", "the app's,\n// beside this folder.")?;
    modules = replaced(
        &modules,
        " The same block is in the settings `kompoz new --android` writes.",
        " (KompozR's examples' settings have the same block.)",
    )?;
    let settings = fill(SETTINGS_GRADLE, values)? + &modules;
    write(&android.join("settings.gradle.kts"), settings.as_bytes())?;
    write(&android.join("build.gradle.kts"), ROOT_GRADLE.as_bytes())?;
    // (cargo-ndk's profile `android`: KompozR's, or the app's own [profile.android] where it is a workspace)
    write(&android.join("gradle.properties"), GRADLE_PROPERTIES.as_bytes())?;
    let mut app = replaced(APP_GRADLE, "rootProject.file(\"../../..\")", "rootProject.file(\"..\")")?;
    // (the package's name: cargo's `-p` takes it as it is, `my-app`; its library is `libmy_app.so`)
    app = replaced(&app, ".orElse(\"showcase\")", &format!(".orElse(\"{package}\")"))?;
    app = replaced(&app, "namespace = \"dev.kompozr.showcase\"", &format!("namespace = \"{id}\""))?;
    app = replaced(&app, "appId ?: \"dev.kompozr.showcase\"", &format!("appId ?: \"{id}\""))?;
    app = replaced(
        &app,
        "if (appId == null && rustCrate != \"showcase\") applicationIdSuffix = \".$rustLibrary\"\n",
        "",
    )?;
    app = replaced(
        &app,
        ".orElse(\"KompozR\")",
        &format!(".orElse(\"{}\")", values.iter().find(|(k, _)| *k == "title").map_or("", |(_, v)| v)),
    )?;
    write(&android.join("app/build.gradle.kts"), app.as_bytes())?;
    let main = android.join("app/src/main");
    write(&main.join("AndroidManifest.xml"), fill(MANIFEST_XML, values)?.as_bytes())?;
    let kotlin_dir = id.split('.').fold(main.join("kotlin"), |d, p| d.join(p));
    write(&kotlin_dir.join("MainActivity.kt"), fill(MAIN_ACTIVITY, values)?.as_bytes())?;
    write(&main.join("res/values/themes.xml"), THEMES.as_bytes())?;
    write(&main.join("res/values-night/themes.xml"), THEMES_NIGHT.as_bytes())?;
    for (folder, size) in [
        ("mipmap-mdpi", 48),
        ("mipmap-hdpi", 72),
        ("mipmap-xhdpi", 96),
        ("mipmap-xxhdpi", 144),
        ("mipmap-xxxhdpi", 192),
    ] {
        write(&main.join("res").join(folder).join("ic_launcher.png"), &png::encode(&icon(size)))?;
    }
    // (the Gradle wrapper: the showcase's, its jar as it is)
    for (file, bytes) in GRADLE_WRAPPER {
        write(&android.join(file), bytes)?;
        #[cfg(unix)]
        if file == "gradlew" {
            use std::os::unix::fs::PermissionsExt;
            let path = android.join(file);
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
                .map_err(|e| format!("{}: {e}", path.display()))?;
        }
    }
    Ok(())
}

fn readme(o: &Options, title: &str, id: &str) -> String {
    let ui = if o.kotlin { "src/app.kr (Kotlin's syntax, as Compose writes it)" } else { "src/lib.rs (Rust's syntax)" };
    let mut text = format!(
        "# {title}\n\nA KompozR app. Its UI: {ui}; its program: src/main.rs.\n\n```sh\ncargo run\n\
         KOMPOZ_HEADLESS=1 KOMPOZ_SCRIPT=\"wait 30; shot shot.png; quit\" cargo run   # without a display\n\
         kompoz dev                # restarted as its sources change\n\
         kompoz add media          # a KompozR library added (kompoz remove media takes it away)\n\
         kompoz doctor             # the toolchain, and whether the app's KompozR versions go together\n```\n\n\
         ## Packages\n\nIts id is `{id}` (Cargo.toml's `[package.metadata.kompoz]`, with its name, icons and menu \
         categories): make it yours before you ship. In this folder (the `kompoz` tool: `cargo install kompoz-tool`):\n\n```sh\n"
    );
    for platform in ["linux", "windows", "macos", "android", "web"] {
        text.push_str(&format!("kompoz package {platform}\n"));
    }
    text.push_str(&format!(
        "kompoz licenses           # what it ships of whose, and under which licenses\n```\n\nLinux: a .tar.gz, an \
         AppImage, a Flatpak; Windows: a .zip; macOS: a .app (zip, dmg); Android: an APK{}; the web: a static page (zip).\n",
        if o.android { " (android/, its Gradle project)" } else { " (`kompoz new --android` writes its Gradle project)" },
    ));
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_are_read() {
        let o = parse_options(&["my-app", "--rust", "--path", "/tmp/x", "--android", "--git"]).unwrap();
        assert_eq!(o.name, "my-app");
        assert!(!o.kotlin && o.android && !o.web);
        assert!(matches!(o.framework, Some(Source::Git { .. })));
        assert_eq!(o.path, Some(PathBuf::from("/tmp/x")));
        let o = parse_options(&["my-app", "--framework", "crates-io:0.3"]).unwrap();
        assert_eq!(o.framework, Some(Source::Registry { version: "0.3".into() }));
        assert!(parse_options(&["My App"]).is_err());
        assert!(parse_options(&["kompoz"]).is_err());
        assert!(parse_options(&["1app"]).is_err());
        assert!(parse_options(&[]).is_err());
        assert!(parse_options(&["a", "b"]).is_err());
    }

    #[test]
    fn a_library_is_made() {
        assert!(parse_options(&["calendar-kompoz", "--library"]).unwrap().library);
        assert!(parse_options(&["calendar-kompoz", "--library", "--android"]).is_err());
        assert!(parse_options(&["kompoz-calendar", "--library"]).is_err());
        assert_eq!(core_requirement("0.3.2"), "0.3");
        assert_eq!(core_requirement("1.4.0"), "1");
        // (the core of the set the source names: from 0.7.0 kompoz's version is the set's own number)
        let registry = |v: &str| Source::Registry { version: v.into() };
        assert_eq!(library_core(&registry("0.5"), None).unwrap(), "0.5");
        assert_eq!(library_core(&registry("0.3"), None).unwrap(), framework::FRAMEWORK_CORE);
        let tag = Source::parse("git:#tag=v0.6.0").unwrap();
        assert_eq!(library_core(&tag, None).unwrap(), "0.6.0");
        let e = library_core(&registry("0.7"), None).unwrap_err();
        assert!(e.contains("kompoz 0.7: the core of its set isn't known") && e.contains("kompoz-set.txt"), "{e}");
        let place = std::env::temp_dir().join(format!("kompoz-library-core-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&place);
        let set = "kompoz-set 2\nset\t0.7.0\ncore\t0.6.1\ncrate\tkompoz\t0.7.0\tumbrella\t-\t-\n";
        write(&place.join("crates/core/kompoz/kompoz-set.txt"), set.as_bytes()).unwrap();
        assert_eq!(library_core(&Source::Path(place.clone()), Some(&place)).unwrap(), "0.6.1");
        assert_eq!(core_requirement(&library_core(&Source::Path(place.clone()), Some(&place)).unwrap()), "0.6");
        std::fs::remove_dir_all(&place).unwrap();
        let parent = std::env::temp_dir().join(format!("kompoz-new-library-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&parent);
        let mut o = Options::new("calendar-kompoz");
        o.library = true;
        o.path = Some(parent.clone());
        o.framework = Some(Source::Registry { version: "0.3.0".into() });
        let dir = create(&o).unwrap();
        let manifest: toml_edit::DocumentMut =
            std::fs::read_to_string(dir.join("Cargo.toml")).unwrap().parse().unwrap();
        let kompoz = &manifest["package"]["metadata"]["kompoz"];
        assert_eq!(kompoz["part"].as_str(), Some("library"));
        assert_eq!(kompoz["core"].as_str(), Some("0.3"));
        assert_eq!(manifest["package"]["rust-version"].as_str(), Some(MSRV));
        assert_eq!(manifest["dependencies"]["kompoz"]["default-features"].as_bool(), Some(false));
        assert!(manifest["dev-dependencies"]["kompoz"]["features"].to_string().contains("test"));
        for file in ["src/lib.rs", "tests/calendar_kompoz.rs", "README.md", ".gitignore"] {
            assert!(dir.join(file).is_file(), "{file}");
        }
        assert!(
            std::fs::read_to_string(dir.join("tests/calendar_kompoz.rs")).unwrap().contains("use calendar_kompoz::")
        );
        std::fs::remove_dir_all(&parent).unwrap();
    }

    /// (stage 20) The program gives the app its packages' icon (`app_icon!()`) where its KompozR has the macro; an
    /// older release's app is written without it (it wouldn't build).
    #[test]
    fn the_program_has_the_packages_icon_where_its_kompozr_does() {
        let parent = std::env::temp_dir().join(format!("kompoz-new-icon-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&parent);
        for (name, source, has) in [
            ("old-app", Source::Registry { version: "0.3".into() }, false),
            ("new-app", Source::Registry { version: "0.5".into() }, true),
            ("tip-app", Source::parse("git:#branch=main").unwrap(), true),
        ] {
            let mut o = Options::new(name);
            o.path = Some(parent.clone());
            o.framework = Some(source);
            let dir = create(&o).unwrap();
            let main = std::fs::read_to_string(dir.join("src/main.rs")).unwrap();
            assert_eq!(main.contains(".icon_bytes(kompoz::app_icon!())"), has, "{main}");
            assert!(main.contains(".id(kompoz::app_id!())") && !main.contains("{{"), "{main}");
        }
        std::fs::remove_dir_all(&parent).unwrap();
    }

    /// (stage 20) A new app's release workflow: its packages with the AppImage's .zsync, SHA256SUMS signed by
    /// `kompoz release sign` with the repository's secret in that step's environment alone (never echoed, never in
    /// a file), verified, then the release; the title filled, GitHub's expressions kept.
    #[test]
    fn a_new_app_has_its_release_workflow() {
        let parent = std::env::temp_dir().join(format!("kompoz-new-release-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&parent);
        let mut o = Options::new("notes");
        o.path = Some(parent.clone());
        o.title = Some("Notes \"$HOME\"".into());
        o.framework = Some(Source::Registry { version: "0.6".into() });
        let dir = create(&o).unwrap();
        let workflow = std::fs::read_to_string(dir.join(".github/workflows/release.yml")).unwrap();
        for part in [
            "dist/*.AppImage.zsync",
            "kompoz release sign dist",
            "kompoz release verify dist",
            "KOMPOZ_SIGNING_KEY: ${{ secrets.KOMPOZ_SIGNING_KEY }}",
            "--title \"Notes HOME ${TAG#v}\"",
            "tags: [\"v*\"]",
        ] {
            assert!(workflow.contains(part), "{part}: {workflow}");
        }
        assert!(!workflow.contains("{{title}}") && !workflow.contains("\t"), "{workflow}");
        // (the secret named once in an environment, nowhere else but the comments)
        let lines: Vec<&str> =
            workflow.lines().filter(|l| l.contains("KOMPOZ_SIGNING_KEY") && !l.trim_start().starts_with('#')).collect();
        assert_eq!(lines, ["          KOMPOZ_SIGNING_KEY: ${{ secrets.KOMPOZ_SIGNING_KEY }}"]);
        assert!(!workflow.contains("set -x") && !workflow.contains("secrets.KOMPOZ_SIGNING_KEY }} >"));
        assert!(release_workflow("A").is_ok());
        std::fs::remove_dir_all(&parent).unwrap();
    }

    #[test]
    fn templates_are_filled() {
        assert_eq!(fill("{{a}}-{{b}}", &[("a", "1"), ("b", "2")]).unwrap(), "1-2");
        assert!(fill("{{a}}{{c}}", &[("a", "1")]).is_err());
        assert_eq!(title_of("my-notes_app"), "My Notes App");
    }

    #[test]
    fn the_showcases_gradle_files_are_still_as_new_reads_them() {
        let dir = std::env::temp_dir().join(format!("kompoz-new-android-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let values =
            [("name", "my-app"), ("crate", "my_app"), ("title", "My App"), ("kotlin_package", "com.example.my_app")];
        android_project(&dir, &values, "my-app", "com.example.my_app").unwrap();
        let app = std::fs::read_to_string(dir.join("android/app/build.gradle.kts")).unwrap();
        assert!(app.contains("namespace = \"com.example.my_app\"") && app.contains(".orElse(\"my-app\")"));
        let settings = std::fs::read_to_string(dir.join("android/settings.gradle.kts")).unwrap();
        assert!(settings.contains("rootProject.name = \"my-app\"") && settings.contains(".orElse(\"my-app\")"));
        assert!(settings.contains("rootDir.resolve(\"../Cargo.toml\")") && settings.contains("kompozrModules"));
        assert!(!settings.contains("showcase"), "{settings}");
        // (stage 20) The app's own manifest part its Cargo.toml says (`<queries>`), written by the settings and
        // merged by the app's build.
        assert!(
            settings.contains("val kompozrQueries") && settings.contains("build/kompozr-manifest/AndroidManifest.xml")
        );
        // (stage 21) Its intents and providers too, as KompozR's showcase's settings write them.
        assert!(settings.contains("val kompozrQueryIntents") && settings.contains("val kompozrQueryProviders"));
        assert!(settings.contains("<provider android:authorities=") && settings.contains("<intent>"));
        assert!(app.contains("rootProject.file(\"build/kompozr-manifest/AndroidManifest.xml\")"));
        assert!(dir.join("android/app/src/main/kotlin/com/example/my_app/MainActivity.kt").is_file());
        assert!(dir.join("android/gradle/wrapper/gradle-wrapper.jar").is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The tool's copy of KompozR's showcase's Gradle project (what `new --android` is made of) is the checkout's,
    /// where the tests have one (`KOMPOZR_SOURCE`, else `../KompozR` beside this repository).
    #[test]
    fn the_showcase_copy_is_the_checkouts() {
        let Some(root) = framework::checkout_for_tests() else {
            eprintln!("no KompozR checkout (KOMPOZR_SOURCE): the showcase's copy not compared");
            return;
        };
        let showcase = root.join("examples/showcase/android");
        let copies: [(&str, &[u8]); 6] = [
            ("build.gradle.kts", ROOT_GRADLE.as_bytes()),
            ("settings.gradle.kts", SHOWCASE_SETTINGS.as_bytes()),
            ("app/build.gradle.kts", APP_GRADLE.as_bytes()),
            ("gradle.properties", GRADLE_PROPERTIES.as_bytes()),
            ("app/src/main/res/values/themes.xml", THEMES.as_bytes()),
            ("app/src/main/res/values-night/themes.xml", THEMES_NIGHT.as_bytes()),
        ];
        for (file, copy) in copies.into_iter().chain(GRADLE_WRAPPER) {
            let theirs = std::fs::read(showcase.join(file)).unwrap();
            assert!(
                theirs == copy,
                "{file}: KompozR's showcase's differs from templates/new/android/showcase/'s: copy it over"
            );
        }
    }

    #[test]
    fn the_icon_is_a_rounded_square() {
        let picture = icon(32);
        let alpha = |x: usize, y: usize| picture.rgba[(y * 32 + x) * 4 + 3];
        assert_eq!(alpha(0, 0), 0);
        assert_eq!(alpha(16, 2), 255);
        // (the ring white, the middle the purple)
        assert_eq!(&picture.rgba[(16 * 32 + 16) * 4..(16 * 32 + 16) * 4 + 1], &[0x7f - 20]);
    }
}
