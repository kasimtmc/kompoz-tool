//! The APK and the app bundle without Gradle: what an app needs is Rust, cargo-ndk and the Android SDK (its build
//! tools' aapt2 and a platform's android.jar), nothing of Java's — KompozR's Kotlin comes as prebuilt bridges
//! (bridges.rs), the R classes and the app's activity are dex written here (dex.rs), the zip, its alignment and its
//! signature are the tool's own (zip.rs, sign.rs, keystore.rs).
//!
//! 1. The app's Android project read (its own `android/`, else the one the tool makes for it: the same files
//!    Gradle would build): `app/src/main/AndroidManifest.xml`, `res/`, `assets/`; `app/build.gradle.kts`'s
//!    `versionCode`, `minSdk`, `targetSdk`. Its Kotlin/Java may only be activities extending KompozActivity with
//!    nothing in them (`kompoz new`'s `MainActivity`): anything else needs Gradle (`--gradle`), and says so.
//! 2. The manifest merged with the bridges' (manifest.rs), `src/<library>/AndroidManifest.xml` of a KompozR library
//!    the app ships merged first (the showcase's `src/media`, as its Gradle build adds it with `:kompoz-media`).
//! 3. Resources: each bridge's `res/` and the app's compiled by `aapt2 compile` (a bridge's once, kept in the work
//!    folder), linked by `aapt2 link` (the bridges' first, the app's last: an app's resource wins) against the
//!    platform's android.jar — the ids every package's R gets, `--output-text-symbols`.
//! 4. Dex: the R classes of every bridge's package (its R.txt's names, the link's ids) and the app's activities as
//!    `classes.dex`, then each bridge's dex files as they are (`classes2.dex`, …: Android loads them all).
//! 5. The APK: the link's manifest and resources (resources.arsc stored, 4-aligned), the dex stored, the native
//!    libraries stored and 16 KiB-aligned (the manifest says `extractNativeLibs="false"`, as Gradle's does), the
//!    bridges' assets and Java resources; signed with v2 and v3.
//! 6. The bundle (`--bundle`): the link again in protobuf form, laid out as bundletool reads it (`base/manifest/`,
//!    `base/dex/`, `base/res/`, `base/lib/`, `base/assets/`, `base/root/`, `BundleConfig.pb`, `base/native.pb`),
//!    signed with a JAR signature.

use super::bridges::Bridges;
use super::dex;
use super::keystore::Signer;
use super::manifest;
use super::zip::{self, Entry};
use kompoz_api_index::xml::Element;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

/// What an app's Gradle-free build is given.
pub struct Input {
    /// The app's Android (Gradle) project: its own, or the one made for it.
    pub project: PathBuf,
    pub id: String,
    pub label: String,
    pub version_name: String,
    /// Its library's name (`lib<library>.so`).
    pub library: String,
    /// Its crate's name (`showcase`): the app project's `src/<crate>/AndroidManifest.xml`, where it has one, is the
    /// crate's own (as the app's build.gradle.kts merges it for that crate only).
    pub krate: String,
    /// The KompozR crates with Android modules it links.
    pub modules: Vec<String>,
    /// Its native libraries: ABI and file.
    pub libraries: Vec<(String, PathBuf)>,
    pub bridges: Bridges,
    /// Where the build's files are put.
    pub work: PathBuf,
    pub debuggable: bool,
    pub signer: Signer,
    /// The JAR signature's files' name (a bundle's).
    pub signer_name: String,
    pub bundle: bool,
    /// (stage 20) The app's own part of its manifest that its Cargo.toml says (KompozR's manifest standard's
    /// `App::android_manifest`: `<queries>`), merged after the project's own manifests, as the app's Gradle build
    /// merges the one its settings write (build/kompozr-manifest/AndroidManifest.xml).
    pub cargo_manifest: Option<String>,
}

pub struct Output {
    pub apk: Vec<u8>,
    pub bundle: Option<Vec<u8>>,
    /// The merged manifest's permissions.
    pub permissions: Vec<String>,
}

/// How an app's APK is built (`kompoz package android`'s and `kompoz dev android`'s choice, [`way`]).
#[derive(Debug)]
pub enum Way {
    Gradle,
    /// Without Gradle, with these bridges (checked against the app's KompozR modules).
    WithoutGradle(Bridges),
}

/// The way an app whose Android project is `project` and whose KompozR Android modules are `modules` is built:
/// `asked`'s where it is given (`--gradle`: `Some(true)`; `--no-gradle`: `Some(false)`, the bridges then needed and
/// checked, an error where they can't be used); else without Gradle where the app's own Kotlin/Java is only
/// activities extending KompozActivity and the bridges (`bridges`: [`super::bridges::find`]'s) are there and of the
/// app's KompozR, else with Gradle, saying why (`who`: the command's name).
pub(crate) fn way(
    asked: Option<bool>,
    project: &Path,
    bridges: Option<&Path>,
    modules: &[crate::linked::AndroidModule],
    who: &str,
) -> Result<Way, String> {
    let missing = || {
        format!(
            "KompozR's prebuilt Android bridges aren't here (`kompoz packages install {} --target android`, \
             KOMPOZ_ANDROID_BRIDGES or --bridges <dir>)",
            super::bridges::PACKAGE
        )
    };
    let usable = |dir: &Path| -> Result<Bridges, String> {
        let bridges = Bridges::read(dir)?;
        check_bridges(&bridges, modules)?;
        Ok(bridges)
    };
    match asked {
        Some(true) => Ok(Way::Gradle),
        Some(false) => {
            let dir = bridges.ok_or_else(|| format!("--no-gradle: {}", missing()))?;
            Ok(Way::WithoutGradle(usable(dir)?))
        }
        None => {
            let why = match (app_activities(&project.join("app")), bridges) {
                (Err(why), _) => why,
                (Ok(_), None) => missing(),
                (Ok(_), Some(dir)) => match usable(dir) {
                    Ok(bridges) => return Ok(Way::WithoutGradle(bridges)),
                    Err(why) => why,
                },
            };
            println!("{who}: with Gradle: {why}");
            Ok(Way::Gradle)
        }
    }
}

/// The bridges have each of the app's KompozR modules, of its version and, where the app's graph has a module's
/// sources (KompozR by path or Git, a checkout), of those sources.
pub(crate) fn check_bridges(bridges: &Bridges, modules: &[crate::linked::AndroidModule]) -> Result<(), String> {
    for m in modules {
        let b = bridges.index.module(&m.krate).ok_or(format!(
            "the bridges in {} have no module {}",
            bridges.dir.display(),
            m.krate
        ))?;
        if b.version != m.version {
            return Err(format!(
                "the bridges' {} is {}, the app links {} (KompozR {}'s bridges are needed)",
                m.krate, b.version, m.version, m.version
            ));
        }
        if m.dir.is_dir() && super::bridges::sources_hash(&m.dir)? != b.hash {
            return Err(format!(
                "{}'s Android sources ({}) aren't the bridges' (changed since they were built): build them again \
                 (`cargo xtask android bridges` in KompozR) or build with Gradle (--gradle)",
                m.krate,
                m.dir.display()
            ));
        }
    }
    Ok(())
}

/// The project's `app/build.gradle.kts` facts.
#[derive(Debug, PartialEq)]
pub struct GradleFacts {
    pub version_code: u32,
    pub min_sdk: u32,
    pub target_sdk: u32,
}

/// `versionCode`, `minSdk` (or the showcase's `minSdkLevel`) and `targetSdk` of the app's Gradle file: the build
/// without Gradle reads the numbers the Gradle build has.
pub fn gradle_facts(text: &str) -> GradleFacts {
    let number = |keys: &[&str], default: u32| -> u32 {
        for line in text.lines().map(str::trim) {
            for key in keys {
                if let Some(rest) = line.strip_prefix(key) {
                    let rest = rest.trim_start();
                    if let Some(v) = rest.strip_prefix('=')
                        && let Ok(n) = v.trim().parse()
                    {
                        return n;
                    }
                }
            }
        }
        default
    };
    GradleFacts {
        version_code: number(&["versionCode"], 1),
        min_sdk: number(&["val minSdkLevel", "minSdk"], super::MIN_SDK.parse().unwrap()),
        target_sdk: number(&["targetSdk"], 36),
    }
}

/// The class a Kotlin or Java file declares if it is only an activity extending KompozActivity (or a subclass of
/// it the bridges have) with nothing in it: (its class, its superclass), dotted.
pub fn trivial_activity(text: &str) -> Option<(String, String)> {
    let mut package = String::new();
    let mut imports = BTreeMap::new();
    let mut class = None;
    let mut code = String::new();
    // (comments out: `//` lines and `/* … */` blocks)
    let mut rest = text;
    while let Some(start) = rest.find("/*") {
        code.push_str(&rest[..start]);
        rest = &rest[start..];
        rest = &rest[rest.find("*/")? + 2..];
    }
    code.push_str(rest);
    for line in code.lines().map(|l| l.split("//").next().unwrap_or("").trim().trim_end_matches(';')) {
        if line.is_empty() {
            continue;
        }
        if let Some(p) = line.strip_prefix("package ") {
            package = p.trim().to_string();
        } else if let Some(i) = line.strip_prefix("import ") {
            let i = i.trim();
            imports.insert(i.rsplit('.').next()?.to_string(), i.to_string());
        } else if class.is_none() {
            // Kotlin: `class MainActivity : KompozActivity()`; Java: `public class MainActivity extends KompozActivity {}`
            let words: Vec<&str> = line
                .split(|c: char| c.is_whitespace() || c == ':' || c == '{' || c == '}')
                .filter(|w| !w.is_empty())
                .collect();
            let at = words.iter().position(|w| *w == "class")?;
            if words[..at].iter().any(|w| !matches!(*w, "open" | "public" | "final")) {
                return None;
            }
            let name = words.get(at + 1)?;
            let rest: Vec<&str> = words[at + 2..].iter().copied().filter(|w| *w != "extends").collect();
            let superclass = match rest.as_slice() {
                [s] => s.trim_end_matches("()"),
                _ => return None,
            };
            if !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
                return None;
            }
            class = Some((name.to_string(), superclass.to_string()));
        } else {
            return None;
        }
    }
    let (name, superclass) = class?;
    let superclass = imports.get(&superclass).cloned().unwrap_or(superclass);
    if !superclass.contains('.') {
        return None;
    }
    let full = if package.is_empty() { name } else { format!("{package}.{name}") };
    Some((full, superclass))
}

/// The activities of the app's own Kotlin/Java (`src/main/kotlin`, `src/main/java`); an error naming the first file
/// that is more than one.
pub fn app_activities(app: &Path) -> Result<Vec<(String, String)>, String> {
    let mut files = Vec::new();
    for dir in ["src/main/kotlin", "src/main/java"] {
        collect(&app.join(dir), &mut files);
    }
    let mut out = Vec::new();
    for file in files.iter().filter(|f| f.extension().is_some_and(|e| e == "kt" || e == "java")) {
        let text = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
        out.push(trivial_activity(&text).ok_or_else(|| {
            format!(
                "{}: the app's own Kotlin/Java code (more than an activity extending KompozActivity): it is built \
                 with Gradle (`--gradle`)",
                file.display()
            )
        })?);
    }
    Ok(out)
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut paths: Vec<PathBuf> = entries.filter_map(|e| e.ok()).map(|e| e.path()).collect();
    paths.sort();
    for p in paths {
        if p.is_dir() {
            collect(&p, out);
        } else {
            out.push(p);
        }
    }
}

/// Files under `dir`, by their `/`-separated paths relative to it.
fn files_of(dir: &Path) -> Vec<(String, PathBuf)> {
    let mut files = Vec::new();
    collect(dir, &mut files);
    files.into_iter().map(|p| (p.strip_prefix(dir).unwrap().to_string_lossy().replace('\\', "/"), p)).collect()
}

/// The newest build tools with aapt2.
pub fn aapt2() -> Result<PathBuf, String> {
    let dir = super::sdk().join("build-tools");
    let exe = if cfg!(windows) { "aapt2.exe" } else { "aapt2" };
    let version =
        |name: &str| -> Option<Vec<u64>> { name.split('-').next()?.split('.').map(|n| n.parse().ok()).collect() };
    std::fs::read_dir(&dir)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .filter_map(|e| Some((version(e.file_name().to_str()?)?, e.path().join(exe))))
        .filter(|(_, p)| p.is_file())
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, p)| p)
        .ok_or_else(|| {
            format!("no Android build tools with aapt2 in {} (`kompoz doctor --install android`)", dir.display())
        })
}

/// The platform's android.jar for `sdk_level`, else the newest platform's.
pub fn android_jar(sdk_level: u32) -> Result<PathBuf, String> {
    let platforms = super::sdk().join("platforms");
    let exact = platforms.join(format!("android-{sdk_level}/android.jar"));
    if exact.is_file() {
        return Ok(exact);
    }
    let level = |name: &str| -> Option<(u32, u32)> {
        let v = name.strip_prefix("android-")?;
        let (major, minor) = v.split_once('.').unwrap_or((v, "0"));
        Some((major.parse().ok()?, minor.parse().ok()?))
    };
    std::fs::read_dir(&platforms)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .filter_map(|e| Some((level(e.file_name().to_str()?)?, e.path().join("android.jar"))))
        .filter(|(_, p)| p.is_file())
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, p)| p)
        .ok_or_else(|| format!("no Android platform in {} (`kompoz doctor --install android`)", platforms.display()))
}

fn run(command: &mut Command, what: &str) -> Result<(), String> {
    let out = command.output().map_err(|e| format!("{what}: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "{what}: {}\n{}{}",
            out.status,
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    Ok(())
}

/// The NDK's llvm-strip, if the NDK is there.
fn llvm_strip() -> Option<PathBuf> {
    let host = if cfg!(target_os = "macos") {
        "darwin-x86_64"
    } else if cfg!(windows) {
        "windows-x86_64"
    } else {
        "linux-x86_64"
    };
    let exe = if cfg!(windows) { "llvm-strip.exe" } else { "llvm-strip" };
    let path = super::ndk()?.join("toolchains/llvm/prebuilt").join(host).join("bin").join(exe);
    path.is_file().then_some(path)
}

/// A native library's bytes without its debug information and symbol table (`llvm-strip --strip-unneeded`, as
/// Gradle's strip task does for debug and release builds alike); as it is where the NDK has no llvm-strip.
fn stripped(path: &Path, work: &Path) -> Result<Vec<u8>, String> {
    let Some(strip) = llvm_strip() else {
        return read(path);
    };
    let out = work.join("stripped.so");
    let status = std::process::Command::new(&strip)
        .arg("--strip-unneeded")
        .arg("-o")
        .arg(&out)
        .arg(path)
        .status()
        .map_err(|e| format!("{}: {e}", strip.display()))?;
    if !status.success() {
        return Err(format!("{} {}: {status}", strip.display(), path.display()));
    }
    let bytes = read(&out)?;
    let _ = std::fs::remove_file(&out);
    Ok(bytes)
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// A bridge's res compiled (`aapt2 compile --dir`), once for its folder and aapt2.
fn compiled(aapt2: &Path, res: &Path, cache: &Path, name: &str) -> Result<PathBuf, String> {
    let mut key = crate::sha256::Sha256::new();
    key.update(res.to_string_lossy().as_bytes());
    key.update(aapt2.to_string_lossy().as_bytes());
    for (relative, path) in files_of(res) {
        key.update(relative.as_bytes());
        let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        key.update(format!("{modified:?}").as_bytes());
    }
    let hex: String = key.digest()[..8].iter().map(|b| format!("{b:02x}")).collect();
    let safe: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
    let out = cache.join(format!("{safe}-{hex}.zip"));
    if !out.is_file() {
        std::fs::create_dir_all(cache).map_err(|e| format!("{}: {e}", cache.display()))?;
        let partial = out.with_extension("part.zip");
        run(
            Command::new(aapt2).arg("compile").arg("--dir").arg(res).arg("-o").arg(&partial),
            &format!("aapt2 compile {name}"),
        )?;
        std::fs::rename(&partial, &out).map_err(|e| format!("{}: {e}", out.display()))?;
    }
    Ok(out)
}

/// The app project's own manifests merged into its main one, as its build.gradle.kts merges them: the app crate's
/// (`src/<crate>/AndroidManifest.xml`: what that crate alone asks for), then each linked KompozR module's part
/// (`src/<library>/AndroidManifest.xml`, `kompoz-` left off; none for kompoz-platform's), where the project has them.
fn own_manifests(app: &Path, krate: &str, modules: &[String]) -> Vec<PathBuf> {
    let own = |name: &str| app.join("src").join(name).join("AndroidManifest.xml");
    let mut out: Vec<PathBuf> = Some(own(krate)).filter(|p| !krate.is_empty() && p.is_file()).into_iter().collect();
    for module in modules.iter().filter(|m| *m != "kompoz-platform") {
        let path = own(module.trim_start_matches("kompoz-"));
        if path.is_file() && !out.contains(&path) {
            out.push(path);
        }
    }
    out
}

/// The APK (and the bundle) of `input`.
pub fn build(input: &Input) -> Result<Output, String> {
    let app = input.project.join("app");
    let main = app.join("src/main");
    let facts = gradle_facts(&std::fs::read_to_string(app.join("build.gradle.kts")).unwrap_or_default());
    if input.bridges.index.min_sdk > facts.min_sdk {
        return Err(format!("the bridges need minSdk {}, the app's is {}", input.bridges.index.min_sdk, facts.min_sdk));
    }
    let activities = app_activities(&app)?;
    let bundles = input.bridges.bundles_for(&input.modules)?;
    let aapt2 = aapt2()?;
    let jar = android_jar(facts.target_sdk)?;
    std::fs::create_dir_all(&input.work).map_err(|e| format!("{}: {e}", input.work.display()))?;

    // the manifest
    let parse_manifest = |path: &Path| -> Result<Element, String> {
        kompoz_api_index::xml::parse(&std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?)
            .map_err(|e| format!("{}: {e}", path.display()))
    };
    let app_manifest = parse_manifest(&main.join("AndroidManifest.xml"))?;
    let mut libraries = Vec::new();
    for own in own_manifests(&app, &input.krate, &input.modules) {
        libraries.push(manifest::Library { package: input.id.clone(), manifest: parse_manifest(&own)? });
    }
    if let Some(xml) = &input.cargo_manifest {
        let manifest = kompoz_api_index::xml::parse(xml).map_err(|e| format!("the Cargo.toml's manifest part: {e}"))?;
        libraries.push(manifest::Library { package: input.id.clone(), manifest });
    }
    for b in bundles.iter().rev() {
        let path = b.dir.join("AndroidManifest.xml");
        if path.is_file() {
            let m = parse_manifest(&path)?;
            let package = b.package.clone().or_else(|| m.attribute("package").map(String::from)).unwrap_or_default();
            libraries.push(manifest::Library { package, manifest: m });
        }
    }
    let values = [
        ("applicationId", input.id.as_str()),
        ("kompozrLabel", input.label.as_str()),
        ("kompozrLibrary", input.library.as_str()),
    ];
    let mut merged = manifest::merge(&app_manifest, &libraries, &values)?;
    if let Some(kompoz_api_index::xml::Node::Element(application)) = merged
        .children
        .iter_mut()
        .find(|n| matches!(n, kompoz_api_index::xml::Node::Element(e) if e.name == "application"))
        && application.attribute("android:extractNativeLibs").is_none()
    {
        application.attributes.push(("android:extractNativeLibs".into(), "false".into()));
    }
    let manifest_path = input.work.join("AndroidManifest.xml");
    write(&manifest_path, manifest::to_xml(&merged).as_bytes())?;

    // resources
    let cache = input.work.join("compiled");
    let mut overlays = Vec::new();
    for b in &bundles {
        let res = b.dir.join("res");
        if res.is_dir() {
            overlays.push(compiled(&aapt2, &res, &cache, &b.name)?);
        }
    }
    let app_res = main.join("res");
    if app_res.is_dir() {
        let out = input.work.join("app-res.zip");
        let _ = std::fs::remove_file(&out);
        run(
            Command::new(&aapt2).arg("compile").arg("--dir").arg(&app_res).arg("-o").arg(&out),
            "aapt2 compile (the app's)",
        )?;
        overlays.push(out);
    }
    let link = |proto: bool| -> Result<PathBuf, String> {
        let out = input.work.join(if proto { "linked-proto.apk" } else { "linked.apk" });
        let mut c = Command::new(&aapt2);
        c.arg("link").arg("-o").arg(&out).arg("-I").arg(&jar).arg("--manifest").arg(&manifest_path);
        c.args([
            "--min-sdk-version",
            &facts.min_sdk.to_string(),
            "--target-sdk-version",
            &facts.target_sdk.to_string(),
        ]);
        c.args(["--version-code", &facts.version_code.to_string(), "--version-name", &input.version_name]);
        c.arg("--auto-add-overlay");
        if input.debuggable {
            c.arg("--debug-mode");
        }
        if proto {
            c.arg("--proto-format");
        } else {
            c.arg("--output-text-symbols").arg(input.work.join("R.txt"));
        }
        for o in &overlays {
            c.arg("-R").arg(o);
        }
        run(&mut c, "aapt2 link")?;
        Ok(out)
    };
    let linked = link(false)?;
    let symbols =
        dex::parse_r_txt(&std::fs::read_to_string(input.work.join("R.txt")).map_err(|e| format!("R.txt: {e}"))?)?;
    let ids: BTreeMap<(&str, &str), &dex::Symbol> =
        symbols.iter().map(|s| ((s.kind.as_str(), s.name.as_str()), s)).collect();

    // dex: the R classes, the activities, then the bridges'
    let mut by_package: BTreeMap<String, Vec<dex::Symbol>> = BTreeMap::new();
    for b in &bundles {
        let (Some(package), r) = (&b.package, b.dir.join("R.txt")) else { continue };
        let names = if r.is_file() {
            dex::parse_r_txt(&std::fs::read_to_string(&r).map_err(|e| format!("{}: {e}", r.display()))?)?
        } else {
            Vec::new()
        };
        let list = by_package.entry(package.clone()).or_default();
        for s in names {
            let linked = ids.get(&(s.kind.as_str(), s.name.as_str())).ok_or_else(|| {
                format!("{}: its R.txt's {} {} isn't in the app's linked resources", b.name, s.kind, s.name)
            })?;
            list.push((*linked).clone());
        }
    }
    let mut classes = Vec::new();
    for (package, list) in &by_package {
        classes.extend(dex::r_classes(package, list));
    }
    for (class, superclass) in &activities {
        classes.push(dex::subclass(class, superclass));
    }
    let mut dex_files = dex::write_files(&classes)?;
    let mut defined = BTreeSet::new();
    for file in &dex_files {
        defined.extend(dex::defined_classes(file)?);
    }
    for b in &bundles {
        let mut files: Vec<(u32, PathBuf)> = std::fs::read_dir(&b.dir)
            .map_err(|e| format!("{}: {e}", b.dir.display()))?
            .filter_map(|e| e.ok())
            .filter_map(|e| {
                let name = e.file_name().to_str()?.to_string();
                let n = name.strip_prefix("classes")?.strip_suffix(".dex")?;
                Some((if n.is_empty() { 1 } else { n.parse().ok()? }, e.path()))
            })
            .collect();
        files.sort();
        for (_, path) in files {
            let bytes = read(&path)?;
            for class in dex::defined_classes(&bytes)? {
                if !defined.insert(class.clone()) {
                    return Err(format!("{}: the class {class} is in two of the app's dex files", path.display()));
                }
            }
            dex_files.push(bytes);
        }
    }
    let dex_name = |i: usize| if i == 0 { "classes.dex".to_string() } else { format!("classes{}.dex", i + 1) };

    // native libraries, assets, Java resources
    let mut native: Vec<(String, Vec<u8>)> = Vec::new();
    for (abi, path) in &input.libraries {
        native.push((format!("{abi}/lib{}.so", input.library), stripped(path, &input.work)?));
        for b in &bundles {
            for (relative, file) in files_of(&b.dir.join("jni").join(abi)) {
                native.push((format!("{abi}/{relative}"), stripped(&file, &input.work)?));
            }
        }
    }
    let mut assets: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut resources: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for (relative, file) in files_of(&main.join("assets")) {
        assets.insert(relative, read(&file)?);
    }
    for b in &bundles {
        for (relative, file) in files_of(&b.dir.join("assets")) {
            if let std::collections::btree_map::Entry::Vacant(e) = assets.entry(relative) {
                e.insert(read(&file)?);
            }
        }
        for (relative, file) in files_of(&b.dir.join("resources")) {
            if let std::collections::btree_map::Entry::Vacant(e) = resources.entry(relative) {
                e.insert(read(&file)?);
            }
        }
    }

    // the APK
    let linked_zip = kompoz_archive::zip::ZipReader::open(&linked)?;
    let mut entries = vec![Entry::deflated("AndroidManifest.xml", linked_zip.bytes("AndroidManifest.xml")?)];
    for (i, bytes) in dex_files.iter().enumerate() {
        entries.push(Entry::stored(dex_name(i), bytes.clone(), 4));
    }
    for name in linked_zip.all_names() {
        if name == "AndroidManifest.xml" || name.ends_with('/') {
            continue;
        }
        let bytes = linked_zip.bytes(&name)?;
        // (aapt2 stores what mustn't be compressed — resources.arsc, pictures, media —; kept so, 4-aligned)
        entries.push(if name == "resources.arsc" || !linked_zip.deflated(&name) {
            Entry::stored(name, bytes, 4)
        } else {
            Entry::deflated(name, bytes)
        });
    }
    for (name, bytes) in &native {
        entries.push(Entry::stored(format!("lib/{name}"), bytes.clone(), 16384));
    }
    for (name, bytes) in &assets {
        entries.push(Entry::deflated(format!("assets/{name}"), bytes.clone()));
    }
    for (name, bytes) in &resources {
        entries.push(Entry::deflated(name.clone(), bytes.clone()));
    }
    let unsigned = zip::write(&entries)?;
    let apk = super::sign::sign_apk(&unsigned, &input.signer, facts.min_sdk)?;

    // the bundle
    let bundle = if input.bundle {
        let proto = kompoz_archive::zip::ZipReader::open(&link(true)?)?;
        let mut files: Vec<(String, Vec<u8>)> = Vec::new();
        files.push(("base/manifest/AndroidManifest.xml".into(), proto.bytes("AndroidManifest.xml")?));
        for name in proto.all_names() {
            if name == "AndroidManifest.xml" || name.ends_with('/') {
                continue;
            }
            files.push((format!("base/{name}"), proto.bytes(&name)?));
        }
        for (i, bytes) in dex_files.iter().enumerate() {
            files.push((format!("base/dex/{}", dex_name(i)), bytes.clone()));
        }
        for (name, bytes) in &native {
            files.push((format!("base/lib/{name}"), bytes.clone()));
        }
        let abis: BTreeSet<&str> = input.libraries.iter().map(|(abi, _)| abi.as_str()).collect();
        files.push(("base/native.pb".into(), native_pb(&abis)?));
        for (name, bytes) in &assets {
            files.push((format!("base/assets/{name}"), bytes.clone()));
        }
        for (name, bytes) in &resources {
            files.push((format!("base/root/{name}"), bytes.clone()));
        }
        files.push(("BundleConfig.pb".into(), bundle_config()));
        let signature = super::sign::jar_signature(&files, &input.signer, &input.signer_name)?;
        let mut entries: Vec<Entry> = signature.into_iter().map(|(n, b)| Entry::deflated(n, b)).collect();
        entries.extend(files.into_iter().map(|(n, b)| Entry::deflated(n, b)));
        Some(zip::write(&entries)?)
    } else {
        None
    };
    Ok(Output { apk, bundle, permissions: manifest::permissions(&merged) })
}

/// Protobuf's wire form, as little of it as the bundle's two files need.
fn varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push((v as u8) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn field_bytes(out: &mut Vec<u8>, field: u32, bytes: &[u8]) {
    varint(out, ((field as u64) << 3) | 2);
    varint(out, bytes.len() as u64);
    out.extend_from_slice(bytes);
}

fn field_varint(out: &mut Vec<u8>, field: u32, v: u64) {
    varint(out, (field as u64) << 3);
    varint(out, v);
}

/// The version of bundletool whose bundle format this writes.
pub const BUNDLETOOL_VERSION: &str = "1.18.3";

/// BundleConfig.pb: `bundletool { version }` (bundletool's config.proto: BundleConfig.bundletool = 1,
/// Bundletool.version = 2).
fn bundle_config() -> Vec<u8> {
    let mut tool = Vec::new();
    field_bytes(&mut tool, 2, BUNDLETOOL_VERSION.as_bytes());
    let mut out = Vec::new();
    field_bytes(&mut out, 1, &tool);
    out
}

/// native.pb: each `lib/<abi>` folder's ABI (files.proto's NativeLibraries: directory = 1 { path = 1, targeting = 2
/// { abi = 1 { alias = 1 } } }).
fn native_pb(abis: &BTreeSet<&str>) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    for abi in abis {
        let alias = match *abi {
            "armeabi-v7a" => 2,
            "arm64-v8a" => 3,
            "x86" => 4,
            "x86_64" => 5,
            "riscv64" => 8,
            other => return Err(format!("the ABI {other} has no bundle targeting")),
        };
        let mut a = Vec::new();
        field_varint(&mut a, 1, alias);
        let mut targeting = Vec::new();
        field_bytes(&mut targeting, 1, &a);
        let mut directory = Vec::new();
        field_bytes(&mut directory, 1, format!("lib/{abi}").as_bytes());
        field_bytes(&mut directory, 2, &targeting);
        field_bytes(&mut out, 1, &directory);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_app_crates_own_manifest_is_merged_then_the_modules_parts() {
        let app = std::env::temp_dir().join(format!("kompoz-own-manifests-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&app);
        for dir in ["showcase", "media-session", "camera", "platform"] {
            std::fs::create_dir_all(app.join("src").join(dir)).unwrap();
            std::fs::write(app.join("src").join(dir).join("AndroidManifest.xml"), "<manifest/>").unwrap();
        }
        let modules: Vec<String> = ["kompoz-platform", "kompoz-media-session"].map(String::from).to_vec();
        let own = |krate: &str| own_manifests(&app, krate, &modules);
        let at = |name: &str| app.join("src").join(name).join("AndroidManifest.xml");
        // (the showcase's own permissions, then the linked media-session's part; not the camera's, not linked)
        assert_eq!(own("showcase"), [at("showcase"), at("media-session")]);
        // (another crate of the same project: not the showcase's)
        assert_eq!(own("counter"), [at("media-session")]);
        let _ = std::fs::remove_dir_all(&app);
    }

    #[test]
    fn the_gradle_files_numbers_are_read() {
        let showcase = "val minSdkLevel = 29\n    defaultConfig {\n        minSdk = minSdkLevel\n        targetSdk = 36\n        versionCode = 3\n";
        assert_eq!(gradle_facts(showcase), GradleFacts { version_code: 3, min_sdk: 29, target_sdk: 36 });
        assert_eq!(gradle_facts("").version_code, 1);
    }

    #[test]
    fn only_empty_activities_are_built_without_gradle() {
        let kotlin = "package dev.kompozr.showcase\n\nimport dev.kompozr.KompozActivity\n\n/** Docs. */\nclass MainActivity : KompozActivity()\n";
        assert_eq!(
            trivial_activity(kotlin),
            Some(("dev.kompozr.showcase.MainActivity".into(), "dev.kompozr.KompozActivity".into()))
        );
        let java = "package a.b;\nimport dev.kompozr.KompozActivity;\npublic class Main extends KompozActivity {}\n";
        assert_eq!(trivial_activity(java), Some(("a.b.Main".into(), "dev.kompozr.KompozActivity".into())));
        let more = "package a\nimport dev.kompozr.KompozActivity\nclass Main : KompozActivity() {\n    override fun onCreate() {}\n}\n";
        assert_eq!(trivial_activity(more), None);
        assert_eq!(trivial_activity("package a\nclass Probe : Instrumentation()\n"), None);
    }

    /// `package android`'s and `dev android`'s way: asked, else without Gradle where the app's Kotlin is only empty
    /// activities and the bridges are there and of its KompozR (each module's version, its sources' hash where the
    /// app has them), else with Gradle.
    #[test]
    fn the_way_is_asked_else_without_gradle_where_it_can_be() {
        let place = std::env::temp_dir().join(format!("kompoz-way-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&place);
        let write = |path: &str, text: &str| {
            let path = place.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        let activity = "project/app/src/main/kotlin/a/b/MainActivity.kt";
        write(activity, "package a.b\nimport dev.kompozr.KompozActivity\nclass MainActivity : KompozActivity()\n");
        write("module/android/src/main/kotlin/K.kt", "class K");
        let hash = super::super::bridges::sources_hash(&place.join("module/android")).unwrap();
        let index = |version: &str, hash: &str| {
            format!(
                "format\t1\nkompozr\t0.3.0\nmin-sdk\t29\n\
                 module\tkompoz-platform\t{version}\tdev.kompozr\t{hash}\tmodules/kompoz-platform\n"
            )
        };
        write("bridges/kompozr-android-bridges.txt", &index("0.3.0", &hash));
        write("old/kompozr-android-bridges.txt", &index("0.2.0", &hash));
        write("other/kompozr-android-bridges.txt", &index("0.3.0", "0000"));
        let project = place.join("project");
        let module = |dir: &str| crate::linked::AndroidModule {
            krate: "kompoz-platform".into(),
            project: ":kompoz".into(),
            version: "0.3.0".into(),
            dir: place.join(dir),
        };
        let with = [module("module/android")];
        let (bridges, old, other) = (place.join("bridges"), place.join("old"), place.join("other"));
        let way = |asked, bridges: Option<&Path>, modules: &[crate::linked::AndroidModule]| {
            way(asked, &project, bridges, modules, "test")
        };
        let without = |w: Result<Way, String>| matches!(w, Ok(Way::WithoutGradle(_)));
        let gradle = |w: Result<Way, String>| matches!(w, Ok(Way::Gradle));
        assert!(without(way(None, Some(&bridges), &with)));
        assert!(without(way(Some(false), Some(&bridges), &with)));
        assert!(gradle(way(Some(true), Some(&bridges), &with)));
        // (no bridges; an older KompozR's; other sources': with Gradle unless --no-gradle, which fails)
        for b in [None, Some(old.as_path()), Some(other.as_path())] {
            assert!(gradle(way(None, b, &with)), "{b:?}");
            assert!(way(Some(false), b, &with).is_err(), "{b:?}");
        }
        // (KompozR without its sources in the app's graph: crates.io's; the version alone checked)
        assert!(without(way(None, Some(&other), &[module("none")])));
        // (the app's own Kotlin: Gradle's)
        write(activity, "package a.b\nclass MainActivity : KompozActivity() {\n    fun more() {}\n}\n");
        assert!(gradle(way(None, Some(&bridges), &with)));
        let _ = std::fs::remove_dir_all(&place);
    }

    #[test]
    fn bundle_protos() {
        assert_eq!(bundle_config(), [0x0a, 0x08, 0x12, 0x06, b'1', b'.', b'1', b'8', b'.', b'3']);
        let abis: BTreeSet<&str> = ["x86_64"].into();
        let pb = native_pb(&abis).unwrap();
        assert_eq!(pb[0], 0x0a);
        assert!(pb.windows(10).any(|w| w == b"lib/x86_64"));
    }
}
