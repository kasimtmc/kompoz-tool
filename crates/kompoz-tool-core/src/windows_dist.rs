//! `kompoz windows-dist [<package>] …`: a KompozR app laid out as a folder to ship for Windows (decision U9,
//! stage 15 W8): its program(s), the files it reads beside itself, the software Vulkan for computers without a
//! Vulkan driver or loader, the licenses.
//!
//! ```text
//! <package>-<version>-windows-<arch>/
//!   <package>.exe             its icon, manifest (per-monitor DPI v2, UTF-8, long paths, asInvoker) and version
//!                             information inside it (kompoz_platform::build::windows_resources: checked here)
//!   <included files>          --include: files and folders read beside the program (resources, …)
//!   vulkan_lvp.dll            Mesa's lavapipe from mesa-dist-win (--lavapipe), with the DLLs it imports from there
//!   lvp_icd.<arch>.json       its driver file, naming it relative to itself
//!   vulkan-1.dll              Khronos' loader (--vulkan-loader): only where the system has none
//!   libmpv-2.dll              mpv's library (--mpv), where the program plays with it (kompoz-mpv)
//!   NOTICE.txt, README.txt    what is in the folder and whose it is; how it runs
//!   licenses/                 KompozR's LICENSE and NOTICE; Mesa's (MIT) with LLVM's, zlib's, Zstandard's; the
//!                             loader's (Apache-2.0); libmpv's notice (GPL-2.0-or-later); every crate built in
//!                             (from its source in Cargo's registry); --license files
//! ```
//!
//! The program finds the software Vulkan itself (kompoz-gpu's device/vulkan/loader.rs): the system's loader and
//! drivers first; lavapipe only where they have no device, for its own process only.
//!
//! (stage 19) `--gpu-backend auto|vulkan|d3d11|software` builds the program for one graphics API (kompoz-gpu's
//! `GpuBackend`, by name: the build's `KOMPOZ_PACKAGED_GPU_BACKEND`, which the app's own choice gives way to;
//! `KOMPOZ_GPU` still overrides both). `d3d11` ships no software Vulkan (no lavapipe, no vulkan-1.dll): Direct3D 11
//! is Windows' own, and WARP draws where no GPU does.
//!
//! Nothing is downloaded: mesa-dist-win's archive (`mesa3d-<version>-release-msvc.7z`, extracted) and a loader
//! (`vulkan-1.dll`, from LunarG's Vulkan SDK or its runtime) are given by path (`--lavapipe`/`KOMPOZ_LAVAPIPE`,
//! `--vulkan-loader`/`KOMPOZ_VULKAN_LOADER`), else taken from the prebuilt packages installed for the target
//! (repository.rs: `lavapipe`'s `bin/vulkan_lvp.dll` and `bin/lvp_icd.x86_64.json`, `vulkan-loader`'s
//! `bin/vulkan-1.dll`, their licence files shipped too); CI downloads and caches them. `--no-software-driver` makes
//! a folder without them (the program then needs the computer's Vulkan).
//!
//! (stage 19) libmpv: kompoz-mpv loads `libmpv-2.dll` (or `mpv-2.dll`) at run time, and Windows looks for it
//! beside the program first. Where the program loads it (its name is in the program only where kompoz-mpv's player
//! is: the linker drops what nothing calls; `--needs-mpv`/`--no-mpv` override, as `kompoz package`'s manifest
//! `mpv = true`/`false` does), the file is given by path (`--mpv <libmpv-2.dll or its folder>`/`KOMPOZ_MPV_WINDOWS`:
//! shinchiro's mpv-winbuild-cmake's `mpv-dev-x86_64-*.7z`, extracted) and copied beside the program with its
//! license notice (that build is GPL-2.0-or-later: mpv's and FFmpeg's GPL parts); else the installed `libmpv`
//! package's `bin/` (mpv's own LGPL build, LGPL-3.0-or-later) with that package's licence files. `--no-mpv` makes a
//! folder without it (the app's mpv player then says mpv isn't there).
//!
//! The program is built with `--target` (default: this Windows host's, else `x86_64-pc-windows-gnu`) and
//! `--profile` (default `release`); for MSVC with the C runtime linked in (`+crt-static`: no Visual C++
//! redistributable to install). Every binary shipped is checked: its machine, its resources, and that it imports no
//! compiler runtime that isn't shipped beside it (Visual C++'s, MinGW's).

use crate::pe;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

const USAGE: &str = "usage: kompoz windows-dist [<package>] [--manifest-path <Cargo.toml>] [--target <triple>] [--profile <name>] [--bin <name>]… \
                     [--include <path>]… [--license <path>]… [--lavapipe <mesa-dist-win dir>] [--vulkan-loader \
                     <vulkan-1.dll or dir>] [--no-software-driver] [--mpv <libmpv-2.dll or dir> | --no-mpv | \
                     --needs-mpv] [--gpu-backend auto|vulkan|d3d11|software] [--no-build] [--out <dir>]";

/// The graphics APIs a package can be built for (kompoz-gpu's `GpuBackend` names; a later one — d3d12 — is another).
const GPU_BACKENDS: &[&str] = &["auto", "vulkan", "d3d11", "software"];

/// The licenses of what is shipped beside the program.
const APACHE_2_0: &str = include_str!("../windows-dist/Apache-2.0.txt");
const APACHE_2_0_LLVM: &str = include_str!("../windows-dist/Apache-2.0-WITH-LLVM-exception.txt");
const MESA: &str = include_str!("../windows-dist/mesa.txt");
const ZLIB: &str = include_str!("../windows-dist/zlib.txt");
const ZSTD: &str = include_str!("../windows-dist/zstd-BSD-3-Clause.txt");
const VULKAN_LOADER: &str = include_str!("../windows-dist/vulkan-loader.txt");
const LIBMPV: &str = include_str!("../windows-dist/libmpv.txt");

/// The files kompoz-mpv loads on Windows, in its order (its `library_names()`); the second is in the first's name,
/// so a program that names either holds it.
const MPV_DLLS: &[&str] = &["libmpv-2.dll", "mpv-2.dll"];

/// What was asked.
#[derive(Debug, Default, PartialEq)]
struct Options {
    package: String,
    /// The app's manifest (`--manifest-path`; the current folder's where no package is named).
    manifest: Option<PathBuf>,
    target: Option<String>,
    profile: String,
    bins: Vec<String>,
    includes: Vec<String>,
    licenses: Vec<String>,
    lavapipe: Option<PathBuf>,
    vulkan_loader: Option<PathBuf>,
    software_driver: bool,
    /// libmpv to ship (`--mpv`, `KOMPOZ_MPV_WINDOWS`): the DLL, or the folder holding it.
    mpv: Option<PathBuf>,
    /// Whether the program plays with libmpv as said (`--needs-mpv`, `--no-mpv`; none: as the program says).
    mpv_said: Option<bool>,
    /// The graphics API the program is built for (`GPU_BACKENDS`' name).
    gpu_backend: String,
    build: bool,
    out: Option<PathBuf>,
}

impl Options {
    /// Whether the package ships the software Vulkan (lavapipe and the loader): asked for, and Vulkan in the
    /// program's choice (a Direct3D 11 program draws on WARP where no GPU does).
    fn ships_software_vulkan(&self) -> bool {
        self.software_driver && self.gpu_backend != "d3d11"
    }

    /// libmpv to ship: none where the program doesn't play with it (or `--no-mpv`), else the file or folder given;
    /// where none is, why and where to get one. `program_loads`: whether the program names libmpv.
    fn mpv_to_ship(&self, program_loads: bool) -> Result<Option<&Path>, String> {
        if !self.mpv_said.unwrap_or(program_loads) {
            return Ok(None);
        }
        self.mpv.as_deref().map(Some).ok_or_else(|| {
            format!(
                "{}'s program plays with libmpv (kompoz-mpv), which Windows doesn't have: --mpv <libmpv-2.dll or the \
                 folder holding it> (shinchiro's mpv-winbuild-cmake builds it: mpv-dev-x86_64-<date>-git-<commit>.7z \
                 from https://github.com/shinchiro/mpv-winbuild-cmake/releases, extracted; GPL-2.0-or-later), or \
                 KOMPOZ_MPV_WINDOWS; --no-mpv for a folder without it (the app's mpv player then says mpv isn't \
                 there)\n{USAGE}",
                self.package
            )
        })
    }
}

/// What to do about MinGW's C++ runtime among the missing DLLs: KompozR's build helper links it in (`libstdc++.a`,
/// stage 20) where it finds MinGW-w64's `g++` for the target; a program importing it still was built without it.
fn mingw_cxx_hint(missing: &[&String]) -> &'static str {
    if missing.iter().any(|dll| dll.to_ascii_lowercase().starts_with("libstdc++")) {
        "; MinGW's C++ runtime (a dependency built with C++): the package's build script calling \
         kompoz_platform::build::windows_resources links it in, with MinGW-w64's g++ for the target installed \
         (x86_64-w64-mingw32-g++, or CXX naming it)"
    } else {
        ""
    }
}

/// Whether a program names libmpv (as kompoz-mpv's player does: the linker drops it where nothing calls it).
fn names_libmpv(program: &[u8]) -> bool {
    let name = MPV_DLLS[1].as_bytes();
    program.windows(name.len()).any(|w| w.eq_ignore_ascii_case(name))
}

fn parse_options(args: &[&str]) -> Result<Options, String> {
    let mut o = Options {
        profile: "release".into(),
        software_driver: true,
        gpu_backend: "auto".into(),
        build: true,
        ..Default::default()
    };
    let mut i = 0;
    while i < args.len() {
        let value = |i: usize| args.get(i + 1).map(|s| s.to_string()).ok_or_else(|| format!("{}: a value", args[i]));
        match args[i] {
            "--manifest-path" => o.manifest = Some(value(i)?.into()),
            "--target" => o.target = Some(value(i)?),
            "--profile" => o.profile = value(i)?,
            "--bin" => o.bins.push(value(i)?),
            "--include" => o.includes.push(value(i)?),
            "--license" => o.licenses.push(value(i)?),
            "--lavapipe" => o.lavapipe = Some(value(i)?.into()),
            "--vulkan-loader" => o.vulkan_loader = Some(value(i)?.into()),
            "--mpv" => o.mpv = Some(value(i)?.into()),
            "--out" => o.out = Some(value(i)?.into()),
            "--gpu-backend" => {
                let name = value(i)?.to_ascii_lowercase();
                let name = if name == "direct3d11" { "d3d11".to_string() } else { name };
                if !GPU_BACKENDS.contains(&name.as_str()) {
                    return Err(format!("--gpu-backend {name}: not one of {}", GPU_BACKENDS.join(", ")));
                }
                o.gpu_backend = name;
            }
            "--no-software-driver" => {
                o.software_driver = false;
                i += 1;
                continue;
            }
            "--no-mpv" | "--needs-mpv" => {
                let said = args[i] == "--needs-mpv";
                if o.mpv_said.is_some_and(|s| s != said) {
                    return Err(format!("--no-mpv and --needs-mpv: one of them\n{USAGE}"));
                }
                o.mpv_said = Some(said);
                i += 1;
                continue;
            }
            "--no-build" => {
                o.build = false;
                i += 1;
                continue;
            }
            a if a.starts_with('-') => return Err(format!("{a}?\n{USAGE}")),
            a if o.package.is_empty() => {
                o.package = a.to_string();
                i += 1;
                continue;
            }
            a => return Err(format!("{a}?\n{USAGE}")),
        }
        i += 2;
    }
    if !o.package.is_empty() && o.bins.is_empty() {
        o.bins.push(o.package.clone());
    }
    let env_path = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    // (else the prebuilt packages installed for the target: repository.rs)
    let target = o.target.clone().unwrap_or_else(default_target);
    let installed = |name: &str| crate::repository::installed_path(name, &target);
    o.lavapipe =
        o.lavapipe.or_else(|| env_path("KOMPOZ_LAVAPIPE")).or_else(|| installed("lavapipe").map(|d| d.join("bin")));
    o.vulkan_loader = o
        .vulkan_loader
        .or_else(|| env_path("KOMPOZ_VULKAN_LOADER"))
        .or_else(|| installed("vulkan-loader").map(|d| d.join("bin/vulkan-1.dll")));
    o.mpv = o.mpv.or_else(|| env_path("KOMPOZ_MPV_WINDOWS")).or_else(|| installed("libmpv").map(|d| d.join("bin")));
    Ok(o)
}

/// The default target: this Windows host's, else MinGW's x86-64 (the cross build from Linux).
pub(crate) fn default_target() -> String {
    if cfg!(windows) {
        let arch = if cfg!(target_arch = "aarch64") { "aarch64" } else { "x86_64" };
        let env = if cfg!(target_env = "gnu") { "gnu" } else { "msvc" };
        format!("{arch}-pc-windows-{env}")
    } else {
        "x86_64-pc-windows-gnu".into()
    }
}

/// `kompoz windows-dist …` run in `cwd` (cargo runs there: the package's workspace, or `--manifest-path`'s).
pub fn run(cwd: &Path, args: &[&str]) -> Result<(), String> {
    let mut o = parse_options(args)?;
    if o.package.is_empty() {
        let app = crate::project::AppCrate::find(None, o.manifest.as_deref(), cwd)?;
        o.manifest = app.manifest.clone();
        o.package = app.package.clone();
        o.bins.push(app.package);
    }
    let root = cwd;
    let target = o.target.clone().unwrap_or_else(default_target);
    if !target.contains("-windows-") {
        return Err(format!("{target}: not a Windows target"));
    }
    let arch = target.split('-').next().unwrap_or_default().to_string();
    let machine = pe::machine_of_arch(&arch).ok_or_else(|| format!("{target}: an architecture this doesn't know"))?;
    let msvc = target.ends_with("-msvc");
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let manifest = o.manifest.as_deref();
    let (package_dir, version) = package_of(&cargo, root, manifest, &o.package)?;

    if o.ships_software_vulkan() && (o.lavapipe.is_none() || o.vulkan_loader.is_none()) {
        return Err(format!(
            "the software Vulkan to ship: --lavapipe <dir> (mesa-dist-win's mesa3d-<version>-release-msvc.7z, \
             extracted: https://github.com/pal1000/mesa-dist-win/releases) and --vulkan-loader <vulkan-1.dll> (LunarG's \
             Vulkan SDK or runtime: https://vulkan.lunarg.com), or KOMPOZ_LAVAPIPE / KOMPOZ_VULKAN_LOADER; \
             --no-software-driver for a folder without them\n{USAGE}"
        ));
    }

    // The program.
    let target_dir = target_dir(&cargo, root, manifest)?;
    if o.build {
        build(&cargo, root, &o, &target, msvc)?;
    }
    let profile_dir = match o.profile.as_str() {
        "dev" | "test" => "debug",
        "bench" => "release",
        p => p,
    };
    let built = target_dir.join(&target).join(profile_dir);
    let out = o
        .out
        .clone()
        .unwrap_or_else(|| target_dir.join("windows-dist").join(format!("{}-{version}-windows-{arch}", o.package)));
    if out.exists() {
        std::fs::remove_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    }
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let mut shipped_binaries: Vec<PathBuf> = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    let mut loads_mpv = false;
    for bin in &o.bins {
        let exe = built.join(format!("{bin}.exe"));
        let bytes =
            std::fs::read(&exe).map_err(|e| format!("{}: {e} (built? --no-build skips building)", exe.display()))?;
        let facts = pe::parse(&bytes).map_err(|e| format!("{}: {e}", exe.display()))?;
        check_machine(&exe, facts.machine, machine)?;
        if !facts.resource_types.contains(&pe::RT_MANIFEST) || !facts.resource_types.contains(&pe::RT_VERSION) {
            return Err(format!(
                "{}: no manifest or version information inside: the package's build script should call \
                 kompoz_platform::build::windows_resources (its DPI awareness, UTF-8 code page and long paths come \
                 from the manifest)",
                exe.display()
            ));
        }
        if !facts.resource_types.contains(&pe::RT_GROUP_ICON) {
            notes.push(format!("{bin}.exe has no icon (WindowsResources::icon): Windows' generic one is shown"));
        }
        loads_mpv |= names_libmpv(&bytes);
        copy(&exe, &out.join(format!("{bin}.exe")))?;
        shipped_binaries.push(out.join(format!("{bin}.exe")));
    }
    // (no half-made folder left where libmpv is missing)
    let mpv = o.mpv_to_ship(loads_mpv).inspect_err(|_| drop(std::fs::remove_dir_all(&out)))?;
    if mpv.is_none() && o.mpv.is_some() && o.mpv_said.is_none() {
        notes.push("the program doesn't play with libmpv: --mpv's (or KOMPOZ_MPV_WINDOWS') isn't shipped".into());
    }

    // What it reads beside itself.
    for include in &o.includes {
        let source = package_dir.join(include);
        let name = source.file_name().ok_or_else(|| format!("--include {include}: no file name"))?;
        copy_tree(&source, &out.join(name))?;
    }

    // The software Vulkan.
    let mut shipped_driver = None;
    if o.ships_software_vulkan() {
        let (lavapipe, loader) = (o.lavapipe.as_deref().unwrap_or(Path::new("")), o.vulkan_loader.as_deref());
        let library = find_dll(lavapipe, "vulkan_lvp.dll", &arch)?;
        let icd = icd_json(&library)?;
        let api_version =
            json_string(&std::fs::read_to_string(&icd).map_err(|e| format!("{}: {e}", icd.display()))?, "api_version")
                .ok_or_else(|| format!("{}: no api_version", icd.display()))?;
        copy_with_imports(&library, &out, machine, &mut shipped_binaries)?;
        std::fs::write(out.join(format!("lvp_icd.{arch}.json")), icd_text(&api_version))
            .map_err(|e| format!("lvp_icd.{arch}.json: {e}"))?;
        let loader = find_dll(loader.unwrap_or(Path::new("")), "vulkan-1.dll", &arch)?;
        let bytes = std::fs::read(&loader).map_err(|e| format!("{}: {e}", loader.display()))?;
        check_machine(&loader, pe::parse(&bytes).map_err(|e| format!("{}: {e}", loader.display()))?.machine, machine)?;
        copy(&loader, &out.join("vulkan-1.dll"))?;
        shipped_binaries.push(out.join("vulkan-1.dll"));
        shipped_driver = Some((api_version, lavapipe.to_path_buf(), loader.clone()));
    }

    // libmpv, beside the program (Windows looks there first), with the DLLs beside it that it imports.
    let mut shipped_mpv = None;
    if let Some(given) = mpv {
        let library =
            find_dll(given, MPV_DLLS[0], &arch).or_else(|e| find_dll(given, MPV_DLLS[1], &arch).map_err(|_| e))?;
        copy_with_imports(&library, &out, machine, &mut shipped_binaries)?;
        let name = library.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        println!("windows-dist: the program plays with libmpv: {} shipped as {name}", library.display());
        shipped_mpv = Some((name, given.to_path_buf(), from_package(given, "libmpv")));
    }

    // No compiler runtime that isn't shipped.
    let shipped_names: BTreeSet<String> = std::fs::read_dir(&out)
        .map_err(|e| format!("{}: {e}", out.display()))?
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_ascii_lowercase())
        .collect();
    for binary in &shipped_binaries {
        let bytes = std::fs::read(binary).map_err(|e| format!("{}: {e}", binary.display()))?;
        let facts = pe::parse(&bytes).map_err(|e| format!("{}: {e}", binary.display()))?;
        let missing: Vec<&String> = facts
            .imports
            .iter()
            .filter(|dll| pe::is_toolchain_runtime(dll) && !shipped_names.contains(&dll.to_ascii_lowercase()))
            .collect();
        if !missing.is_empty() {
            return Err(format!(
                "{} imports {missing:?}, a compiler's runtime Windows doesn't have: build with the C runtime linked \
                 in (MSVC: -Ctarget-feature=+crt-static, which this task sets) or ship it{}",
                binary.display(),
                mingw_cxx_hint(&missing)
            ));
        }
    }

    // The licenses.
    let licenses = out.join("licenses");
    let write = |path: PathBuf, text: &str| -> Result<(), String> {
        std::fs::create_dir_all(path.parent().unwrap_or(&licenses)).map_err(|e| format!("{}: {e}", path.display()))?;
        std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))
    };
    for (name, text) in crate::licenses::framework_notices(root, manifest)? {
        write(licenses.join("KompozR").join(format!("{name}.txt")), &text)?;
    }
    if let Some((_, mesa_dir, loader)) = &shipped_driver {
        write(licenses.join("lavapipe").join("mesa.txt"), MESA)?;
        write(licenses.join("lavapipe").join("Apache-2.0-WITH-LLVM-exception.txt"), APACHE_2_0_LLVM)?;
        write(licenses.join("lavapipe").join("zlib.txt"), ZLIB)?;
        write(licenses.join("lavapipe").join("zstd-BSD-3-Clause.txt"), ZSTD)?;
        // (and whatever license files mesa-dist-win's archive has at its top)
        for file in license_files(mesa_dir) {
            let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            copy(&file, &licenses.join("lavapipe").join("mesa-dist-win").join(name))?;
        }
        write(licenses.join("vulkan-loader").join("vulkan-loader.txt"), VULKAN_LOADER)?;
        write(licenses.join("vulkan-loader").join("Apache-2.0.txt"), APACHE_2_0)?;
        // (a prebuilt package's own licence files, where they come from one: repository.rs)
        for (given, name) in [(mesa_dir, "lavapipe"), (loader, "vulkan-loader")] {
            if let Some((texts, _)) = from_package(given, name) {
                copy_tree(&texts, &licenses.join(name).join("package"))?;
            }
        }
    }
    if let Some((_, given, package)) = &shipped_mpv {
        match package {
            // (the prebuilt package's licence texts, which say what its build is)
            Some((texts, _)) => copy_tree(texts, &licenses.join("mpv"))?,
            None => write(licenses.join("mpv").join("libmpv.txt"), LIBMPV)?,
        }
        // (and whatever license files the folder given has at its top)
        if given.is_dir() {
            for file in license_files(given) {
                let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                copy(&file, &licenses.join("mpv").join("mpv-dev").join(name))?;
            }
        }
    }
    for license in &o.licenses {
        let source = package_dir.join(license);
        let name = source.file_name().ok_or_else(|| format!("--license {license}: no file name"))?;
        copy(&source, &licenses.join(&o.package).join(name))?;
    }
    let crates = crate_licenses(&cargo, root, manifest, &o.package, &target, &licenses.join("crates"))?;

    // What is in the folder.
    let notice = notice_text(
        &o,
        &version,
        shipped_driver.as_ref().map(|(v, _, _)| v.as_str()),
        shipped_mpv.as_ref().map(|(name, _, package)| (name.as_str(), package.as_ref().map(|(_, l)| l.as_str()))),
        &crates,
    );
    let shipped_mpv = shipped_mpv.as_ref().map(|(name, _, _)| name.as_str());
    std::fs::write(out.join("NOTICE.txt"), notice.replace('\n', "\r\n")).map_err(|e| format!("NOTICE.txt: {e}"))?;
    std::fs::write(
        out.join("README.txt"),
        readme_text(&o, &version, shipped_driver.is_some(), loads_mpv, shipped_mpv).replace('\n', "\r\n"),
    )
    .map_err(|e| format!("README.txt: {e}"))?;
    for note in &notes {
        println!("windows-dist: note: {note}");
    }
    println!("windows-dist: {}", out.display());
    Ok(())
}

/// `cargo <subcommand>` for the package: in KompozR's workspace, or `--manifest-path` its manifest's.
pub(crate) use kompoz_api_index::linked::cargo_for;

/// The package's directory and version (`cargo pkgid`).
fn package_of(
    cargo: &std::ffi::OsStr,
    root: &Path,
    manifest: Option<&Path>,
    package: &str,
) -> Result<(PathBuf, String), String> {
    let output = cargo_for(cargo, root, manifest, "pkgid")
        .args(["-p", package])
        .output()
        .map_err(|e| format!("cargo pkgid: {e}"))?;
    if !output.status.success() {
        return Err(format!("cargo pkgid -p {package}: {}", String::from_utf8_lossy(&output.stderr)));
    }
    parse_pkgid(String::from_utf8_lossy(&output.stdout).trim()).ok_or_else(|| format!("{package}: not a path package"))
}

/// `path+file:///dir#name@1.2.3` (or `…#1.2.3`, the name the directory's) as the directory and the version.
fn parse_pkgid(id: &str) -> Option<(PathBuf, String)> {
    let rest = id.strip_prefix("path+file://")?;
    let (path, fragment) = rest.split_once('#')?;
    let version = fragment.rsplit_once('@').map_or(fragment, |(_, v)| v);
    // (percent-decoded: a space is %20)
    let bytes = path.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(b) = path.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            decoded.push(b);
            i += 3;
            continue;
        }
        decoded.push(bytes[i]);
        i += 1;
    }
    let mut path = String::from_utf8(decoded).ok()?;
    // (Windows: file:///C:/dir)
    if path.len() > 3 && path.as_bytes()[0] == b'/' && path.as_bytes()[2] == b':' {
        path.remove(0);
    }
    Some((PathBuf::from(path), version.to_string()))
}

/// Cargo's target directory for the package (`cargo metadata`'s: CARGO_TARGET_DIR, the configuration's, or its
/// workspace's `target`).
fn target_dir(cargo: &std::ffi::OsStr, root: &Path, manifest: Option<&Path>) -> Result<PathBuf, String> {
    let output = cargo_for(cargo, root, manifest, "metadata")
        .args(["--format-version", "1", "--no-deps"])
        .output()
        .map_err(|e| format!("cargo metadata: {e}"))?;
    if !output.status.success() {
        return Err(format!("cargo metadata: {}", String::from_utf8_lossy(&output.stderr)));
    }
    let metadata = kompoz_api_index::json::parse(&String::from_utf8_lossy(&output.stdout))?;
    metadata
        .get("target_directory")
        .as_str()
        .map(PathBuf::from)
        .ok_or_else(|| "cargo metadata: no target_directory".into())
}

/// `cargo build` of the binaries; for MSVC with the C runtime linked in.
fn build(cargo: &std::ffi::OsStr, root: &Path, o: &Options, target: &str, msvc: bool) -> Result<(), String> {
    let mut command = cargo_for(cargo, root, o.manifest.as_deref(), "build");
    command.args(["--target", target, "--profile", &o.profile, "-p", &o.package]);
    // (stage 19) The graphics API it is built for (kompoz-platform reads it as it is compiled).
    command.env("KOMPOZ_PACKAGED_GPU_BACKEND", &o.gpu_backend);
    for bin in &o.bins {
        command.args(["--bin", bin]);
    }
    if msvc {
        const CRT_STATIC: &str = "-Ctarget-feature=+crt-static";
        // (RUSTFLAGS in the environment replaces the configuration's flags, which a --config would add to)
        if let Some(flags) = std::env::var("CARGO_ENCODED_RUSTFLAGS").ok().filter(|f| !f.is_empty()) {
            command.env("CARGO_ENCODED_RUSTFLAGS", format!("{flags}\x1f{CRT_STATIC}"));
        } else if let Some(flags) = std::env::var("RUSTFLAGS").ok().filter(|f| !f.is_empty()) {
            command.env("RUSTFLAGS", format!("{flags} {CRT_STATIC}"));
        } else {
            command.args(["--config", &format!("target.{target}.rustflags=[\"{CRT_STATIC}\"]")]);
        }
    }
    let status = command.status().map_err(|e| format!("cargo build: {e}"))?;
    if status.success() { Ok(()) } else { Err(format!("cargo build: {status}")) }
}

fn check_machine(path: &Path, found: u16, wanted: u16) -> Result<(), String> {
    if found == wanted {
        return Ok(());
    }
    Err(format!("{}: made for machine {found:#x}, not the target's {wanted:#x}", path.display()))
}

fn copy(from: &Path, to: &Path) -> Result<(), String> {
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    std::fs::copy(from, to).map(|_| ()).map_err(|e| format!("{} → {}: {e}", from.display(), to.display()))
}

fn copy_tree(from: &Path, to: &Path) -> Result<(), String> {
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

/// DLL `name` for `arch`: `path` itself, or in it (directly, or in a folder of the architecture's: mesa-dist-win's
/// `x64`, `arm64`, …; the SDK's runtime's `x64`).
fn find_dll(path: &Path, name: &str, arch: &str) -> Result<PathBuf, String> {
    if path.is_file() {
        return Ok(path.to_path_buf());
    }
    if path.join(name).is_file() {
        return Ok(path.join(name));
    }
    let folders: &[&str] = match arch {
        "x86_64" => &["x64", "x86_64", "amd64"],
        "aarch64" => &["arm64", "aarch64"],
        _ => &["x86", "i686"],
    };
    let mut found = Vec::new();
    find_files(path, name, 4, &mut found);
    found
        .into_iter()
        .find(|p| {
            p.parent().and_then(Path::file_name).is_some_and(|f| folders.iter().any(|a| f.eq_ignore_ascii_case(a)))
        })
        .ok_or_else(|| format!("no {name} for {arch} in {}", path.display()))
}

fn find_files(dir: &Path, name: &str, depth: usize, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if depth > 0 {
                find_files(&path, name, depth - 1, found);
            }
        } else if entry.file_name().to_string_lossy().eq_ignore_ascii_case(name) {
            found.push(path);
        }
    }
}

/// Lavapipe's driver file beside its library (`lvp_icd.x86_64.json`, `lvp_icd.json`, …).
fn icd_json(library: &Path) -> Result<PathBuf, String> {
    let dir = library.parent().unwrap_or(Path::new("."));
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    entries
        .flatten()
        .map(|e| e.path())
        .find(|p| {
            let name = p.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
            name.starts_with("lvp_icd") && name.ends_with(".json")
        })
        .ok_or_else(|| format!("no lvp_icd*.json beside {}", library.display()))
}

/// The driver file shipped: the library relative to it (the loader resolves a relative path against the file's
/// directory), whatever path mesa-dist-win's names.
fn icd_text(api_version: &str) -> String {
    format!(
        "{{\n    \"file_format_version\": \"1.0.1\",\n    \"ICD\": {{\n        \"library_path\": \".\\\\vulkan_lvp.dll\",\n        \
         \"api_version\": \"{api_version}\"\n    }}\n}}\n"
    )
}

/// The string value of `key` in a JSON text (the first; driver files are small and flat enough).
fn json_string(text: &str, key: &str) -> Option<String> {
    let at = text.find(&format!("\"{key}\""))? + key.len() + 2;
    let rest = text[at..].trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
    Some(rest[..rest.find('"')?].to_string())
}

/// `library` copied into `out`, with the DLLs it imports that are beside it (theirs too).
fn copy_with_imports(library: &Path, out: &Path, machine: u16, shipped: &mut Vec<PathBuf>) -> Result<(), String> {
    let name = library.file_name().ok_or("a library without a name")?;
    let to = out.join(name);
    if to.exists() {
        return Ok(());
    }
    let bytes = std::fs::read(library).map_err(|e| format!("{}: {e}", library.display()))?;
    let facts = pe::parse(&bytes).map_err(|e| format!("{}: {e}", library.display()))?;
    check_machine(library, facts.machine, machine)?;
    copy(library, &to)?;
    shipped.push(to);
    let dir = library.parent().unwrap_or(Path::new("."));
    let beside: Vec<PathBuf> =
        std::fs::read_dir(dir).map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    for import in &facts.imports {
        if let Some(found) =
            beside.iter().find(|p| p.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(import)))
        {
            copy_with_imports(found, out, machine, shipped)?;
        }
    }
    Ok(())
}

/// The license files at the top of `dir` and in its `licenses` folder (its patent licenses among them).
/// The prebuilt package (repository.rs) a path given is in (`<store>/<target>/<name>/bin[/<file>]`): its licence
/// files' folder (`share/licenses/<name>/`) and its licence, where it is one.
fn from_package(path: &Path, name: &str) -> Option<(PathBuf, String)> {
    let dir = path.ancestors().take(3).find(|d| d.join(crate::repository::INSTALLED_FILE).is_file())?;
    let read = |file: &str| kompoz_api_index::json::parse(&std::fs::read_to_string(dir.join(file)).ok()?).ok();
    let texts = dir.join("share").join("licenses").join(name);
    // (the archive's own word for its target first: libmpv's Windows build is LGPL-3.0-or-later alone, where the
    // index says the license of every target's)
    let license = [crate::repository::PACKAGE_FILE, crate::repository::INSTALLED_FILE]
        .iter()
        .find_map(|f| read(f).and_then(|j| j.get("license").as_str().map(String::from)))?;
    texts.is_dir().then_some((texts, license))
}

fn license_files(dir: &Path) -> Vec<PathBuf> {
    let (mut files, patents) = crate::licenses::license_files(dir);
    files.extend(patents);
    files
}

/// The crates of the package's dependency tree for `target` (`cargo tree`: normal dependencies, those built into the
/// program), each crate's license files copied from where its source is into `into/<name>-<version>/` and its patent
/// licenses into `into/../PATENTS/<name>-<version>/` (licenses.rs), and `into/../THIRD-PARTY.txt`'s list.
pub(crate) fn crate_licenses(
    cargo: &std::ffi::OsStr,
    root: &Path,
    manifest: Option<&Path>,
    package: &str,
    target: &str,
    into: &Path,
) -> Result<Vec<crate::licenses::CrateLicense>, String> {
    let run = |command: &mut Command, what: &str| -> Result<String, String> {
        let output = command.output().map_err(|e| format!("cargo {what}: {e}"))?;
        if !output.status.success() {
            return Err(format!("cargo {what}: {}", String::from_utf8_lossy(&output.stderr)));
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    };
    let tree = run(
        cargo_for(cargo, root, manifest, "tree")
            .args(["-p", package, "--target", target, "-e", "normal", "--prefix", "none", "--format"])
            .arg("{p}\t{l}\t{r}"),
        "tree",
    )?;
    let metadata = run(
        cargo_for(cargo, root, manifest, "metadata").args(["--format-version", "1", "--filter-platform", target]),
        "metadata",
    )?;
    let mut crates = crate::licenses::crates_of(&tree, &kompoz_api_index::json::parse(&metadata)?);
    // (the program's own crate: its licenses are the app's, `--license`)
    crates.retain(|c| c.name != package);
    let dir = into.parent().unwrap_or(into);
    let mut list = String::from(
        "The crates built into the program, with their licenses (their license files: crates/<name>-<version>/; \
         patent licenses: PATENTS/<name>-<version>/).\n\n",
    );
    for c in &crates {
        let place = format!("{}-{}", c.name, c.version);
        for (files, folder) in [(&c.files, into.to_path_buf()), (&c.patents, dir.join("PATENTS"))] {
            for file in files {
                copy(file, &folder.join(&place).join(file.file_name().unwrap_or_default()))?;
            }
        }
        let note = if c.files.is_empty() && !c.kompozr { " (no license file in its source)" } else { "" };
        let patent = if c.patents.is_empty() { "" } else { " (and a patent license: PATENTS/)" };
        list.push_str(&format!("{} {}: {}{note}{patent}\n  {}\n", c.name, c.version, c.license, c.repository));
    }
    std::fs::create_dir_all(into).map_err(|e| format!("{}: {e}", into.display()))?;
    // (Windows' Notepad wants its lines' ends; elsewhere Unix's)
    let list = if target.contains("-windows-") { list.replace('\n', "\r\n") } else { list };
    let list_path = dir.join("THIRD-PARTY.txt");
    std::fs::write(&list_path, list).map_err(|e| format!("{}: {e}", list_path.display()))?;
    Ok(crates)
}

fn notice_text(
    o: &Options,
    version: &str,
    lavapipe: Option<&str>,
    mpv: Option<(&str, Option<&str>)>,
    crates: &[crate::licenses::CrateLicense],
) -> String {
    let mut t = format!(
        "{} {version}\n\nBuilt with KompozR (Apache License, Version 2.0: licenses/KompozR/LICENSE.txt, and its NOTICE: \
         licenses/KompozR/NOTICE.txt).\n",
        o.package
    );
    if let Some(api) = lavapipe {
        t.push_str(&format!(
            "\nvulkan_lvp.dll and lvp_icd.*.json: Mesa's lavapipe (Vulkan {api} on the CPU), as mesa-dist-win builds \
             it, MIT license, with LLVM (Apache-2.0 WITH LLVM-exception), zlib and Zstandard linked in: \
             licenses/lavapipe/.\n\
             vulkan-1.dll: Khronos' Vulkan loader, Apache License 2.0: licenses/vulkan-loader/.\n"
        ));
    }
    match mpv {
        Some((name, Some(license))) => t.push_str(&format!(
            "\n{name}: mpv's library (https://mpv.io) with FFmpeg and the other libraries its build links in, as \
             the prebuilt package libmpv has it, {license}: licenses/mpv/ (its licence texts, what is linked in and \
             where the source is).\n"
        )),
        Some((name, None)) => t.push_str(&format!(
            "\n{name}: mpv's library (https://mpv.io) with FFmpeg and the other libraries its build links in, GNU \
             General Public License version 2 or later: licenses/mpv/libmpv.txt (with where its source is).\n"
        )),
        None => {}
    }
    if !o.licenses.is_empty() {
        t.push_str(&format!("\nThe program's own: licenses/{}/.\n", o.package));
    }
    t.push_str(&format!(
        "\n{} crates are built into the program, under their own licenses: licenses/THIRD-PARTY.txt, \
         licenses/crates/.\n",
        crates.len()
    ));
    t
}

fn readme_text(o: &Options, version: &str, software_driver: bool, loads_mpv: bool, mpv: Option<&str>) -> String {
    let exe = format!("{}.exe", o.bins[0]);
    let mut t =
        format!("{} {version} for Windows 10 and later.\n\nRun {exe}. Keep the files beside it together.\n", o.package);
    if o.gpu_backend == "d3d11" {
        t.push_str(
            "\nIt draws with Direct3D 11: the computer's GPU (feature level 11_0 or later), else WARP, Windows' own \
             renderer on the CPU. KOMPOZ_GPU=vulkan in the environment draws with Vulkan instead, where the computer \
             has a Vulkan driver.\n",
        );
    } else if software_driver {
        t.push_str(
            "\nIt draws with Vulkan: the computer's own driver where it has one. Where it has none (a virtual machine, \
             a remote session, an old GPU), it draws on the CPU with Mesa's lavapipe shipped here (vulkan_lvp.dll), \
             for this program only: nothing is installed or registered on the system. vulkan-1.dll is used only where \
             Windows has no Vulkan loader of its own. KOMPOZ_GPU_SOFTWARE=1 in the environment draws with lavapipe \
             even where a driver exists.\n",
        );
    } else {
        t.push_str("\nIt draws with Vulkan: the computer needs a Vulkan driver (its GPU's).\n");
    }
    if let Some(name) = mpv {
        t.push_str(&format!("\nIt plays media with mpv: mpv's library, {name}, is shipped here.\n"));
    } else if loads_mpv {
        t.push_str(
            "\nIt plays media with mpv where mpv's library is put beside it: libmpv-2.dll (shinchiro's \
             mpv-winbuild-cmake builds it: mpv-dev-x86_64-*.7z from https://github.com/shinchiro/mpv-winbuild-cmake/\
             releases). Without it, its mpv player says mpv isn't there.\n",
        );
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_are_read() {
        let o =
            parse_options(&["showcase", "--profile", "dev", "--include", "images", "--no-software-driver"]).unwrap();
        assert_eq!(o.package, "showcase");
        assert_eq!(o.profile, "dev");
        assert_eq!(o.bins, vec!["showcase".to_string()]);
        assert_eq!(o.includes, vec!["images".to_string()]);
        assert!(!o.software_driver && o.build);
        assert_eq!(o.gpu_backend, "auto");
        let d3d = parse_options(&["showcase", "--gpu-backend", "Direct3D11"]).unwrap();
        assert_eq!(d3d.gpu_backend, "d3d11");
        assert!(d3d.software_driver && !d3d.ships_software_vulkan());
        assert!(parse_options(&["showcase", "--gpu-backend", "opengl"]).is_err());
        assert!(parse_options(&[]).is_ok_and(|o| o.package.is_empty()));
        assert!(parse_options(&["a", "b"]).is_err());
        assert!(parse_options(&["a", "--mpv"]).is_err());
        assert!(parse_options(&["a", "--bin"]).is_err());
    }

    #[test]
    fn libmpv_is_shipped_where_the_program_plays_with_it() {
        // (KOMPOZ_MPV_WINDOWS may be set where the tests run: --mpv given explicitly or the field cleared)
        let mut o = parse_options(&["showcase"]).unwrap();
        o.mpv = None;
        assert_eq!(o.mpv_said, None);
        // A program that doesn't name libmpv needs none.
        assert_eq!(o.mpv_to_ship(false), Ok(None));
        // One that does needs one given, and says where to get it.
        let why = o.mpv_to_ship(true).unwrap_err();
        assert!(why.contains("--mpv") && why.contains("shinchiro/mpv-winbuild-cmake") && why.contains("--no-mpv"));
        let o = parse_options(&["showcase", "--mpv", "mpv-dev"]).unwrap();
        assert_eq!(o.mpv.as_deref(), Some(Path::new("mpv-dev")));
        assert_eq!(o.mpv_to_ship(true), Ok(Some(Path::new("mpv-dev"))));
        assert_eq!(o.mpv_to_ship(false), Ok(None));
        // --no-mpv: none, whatever the program says; --needs-mpv: one, whatever it says.
        let o = parse_options(&["showcase", "--no-mpv"]).unwrap();
        assert_eq!(o.mpv_said, Some(false));
        assert_eq!(o.mpv_to_ship(true), Ok(None));
        let o = parse_options(&["showcase", "--needs-mpv", "--mpv", "x/libmpv-2.dll"]).unwrap();
        assert_eq!(o.mpv_to_ship(false), Ok(Some(Path::new("x/libmpv-2.dll"))));
        assert!(parse_options(&["showcase", "--no-mpv", "--needs-mpv"]).is_err());
        assert!(parse_options(&["showcase", "--no-mpv", "--no-mpv"]).is_ok());
        // What the program names.
        assert!(names_libmpv(b"\0libmpv-2.dll\0mpv-2.dll\0"));
        assert!(names_libmpv(b"..MPV-2.DLL.."));
        assert!(!names_libmpv(b"libmpv.so.2 vulkan-1.dll"));
    }

    #[test]
    fn a_missing_mingw_cxx_runtime_says_how_to_link_it_in() {
        let (cxx, gcc) = ("libstdc++-6.dll".to_string(), "libgcc_s_seh-1.dll".to_string());
        assert!(mingw_cxx_hint(&[&gcc, &cxx]).contains("windows_resources"));
        assert_eq!(mingw_cxx_hint(&[&gcc]), "");
    }

    #[test]
    fn the_readme_and_notice_say_what_of_mpv_is_there() {
        let o = parse_options(&["showcase", "--no-software-driver"]).unwrap();
        let shipped = readme_text(&o, "1.0", false, true, Some("libmpv-2.dll"));
        assert!(shipped.contains("libmpv-2.dll, is shipped here"));
        let left_out = readme_text(&o, "1.0", false, true, None);
        assert!(left_out.contains("where mpv's library is put beside it"));
        assert!(!readme_text(&o, "1.0", false, false, None).contains("mpv"));
        let notice = notice_text(&o, "1.0", None, Some(("libmpv-2.dll", None)), &[]);
        assert!(notice.contains("licenses/mpv/libmpv.txt") && notice.contains("version 2 or later"));
        let packaged = notice_text(&o, "1.0", None, Some(("libmpv-2.dll", Some("LGPL-3.0-or-later"))), &[]);
        assert!(packaged.contains("LGPL-3.0-or-later: licenses/mpv/") && !packaged.contains("version 2 or later"));
        assert!(!notice_text(&o, "1.0", None, None, &[]).contains("mpv"));
    }

    #[test]
    fn a_prebuilt_package_gives_its_licence_files() {
        let store = std::env::temp_dir().join(format!("kompoz-windows-dist-package-{}", std::process::id()));
        let package = store.join("x86_64-pc-windows-gnu/libmpv");
        std::fs::create_dir_all(package.join("bin")).unwrap();
        std::fs::create_dir_all(package.join("share/licenses/libmpv")).unwrap();
        std::fs::write(package.join("bin/libmpv-2.dll"), "dll").unwrap();
        std::fs::write(
            package.join(crate::repository::INSTALLED_FILE),
            r#"{"name":"libmpv","license":"LGPL-2.1-or-later AND LGPL-3.0-or-later"}"#,
        )
        .unwrap();
        // (the archive's own record, its target's license, over the index's of every target)
        std::fs::write(
            package.join(crate::repository::PACKAGE_FILE),
            r#"{"name":"libmpv","license":"LGPL-3.0-or-later"}"#,
        )
        .unwrap();
        let found = from_package(&package.join("bin"), "libmpv");
        assert_eq!(found, Some((package.join("share/licenses/libmpv"), "LGPL-3.0-or-later".to_string())));
        assert_eq!(
            from_package(&package.join("bin/libmpv-2.dll"), "libmpv").map(|f| f.1).as_deref(),
            Some("LGPL-3.0-or-later")
        );
        assert_eq!(from_package(&store, "libmpv"), None);
        std::fs::remove_dir_all(&store).unwrap();
    }

    #[test]
    fn package_ids_give_the_directory_and_version() {
        assert_eq!(
            parse_pkgid("path+file:///home/a%20b/examples/showcase#0.1.0"),
            Some((PathBuf::from("/home/a b/examples/showcase"), "0.1.0".into()))
        );
        assert_eq!(
            parse_pkgid("path+file:///C:/work/app#my-app@2.3.4"),
            Some((PathBuf::from("C:/work/app"), "2.3.4".into()))
        );
        assert_eq!(parse_pkgid("registry+https://github.com/rust-lang/crates.io-index#ash@0.38.0"), None);
    }

    #[test]
    fn the_driver_file_names_the_library_beside_it() {
        let source = "{\n  \"ICD\": {\n    \"api_version\" : \"1.4.335\",\n    \"library_path\": \"C:\\\\mesa\\\\x64\\\\vulkan_lvp.dll\"\n  },\n  \"file_format_version\": \"1.0.0\"\n}";
        assert_eq!(json_string(source, "api_version").as_deref(), Some("1.4.335"));
        let text = icd_text("1.4.335");
        assert_eq!(json_string(&text, "library_path").as_deref(), Some(".\\\\vulkan_lvp.dll"));
        assert_eq!(json_string(&text, "api_version").as_deref(), Some("1.4.335"));
    }

    #[test]
    fn dlls_are_found_in_their_architectures_folder() {
        let dir = std::env::temp_dir().join(format!("kompoz-windows-dist-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for arch in ["x64", "x86", "arm64"] {
            std::fs::create_dir_all(dir.join(arch)).unwrap();
            std::fs::write(dir.join(arch).join("vulkan_lvp.dll"), arch).unwrap();
        }
        assert_eq!(find_dll(&dir, "vulkan_lvp.dll", "x86_64").unwrap(), dir.join("x64").join("vulkan_lvp.dll"));
        assert_eq!(find_dll(&dir, "vulkan_lvp.dll", "aarch64").unwrap(), dir.join("arm64").join("vulkan_lvp.dll"));
        assert!(find_dll(&dir, "vulkan-1.dll", "x86_64").is_err());
        let file = dir.join("x64").join("vulkan_lvp.dll");
        assert_eq!(find_dll(&file, "vulkan_lvp.dll", "x86_64").unwrap(), file);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
