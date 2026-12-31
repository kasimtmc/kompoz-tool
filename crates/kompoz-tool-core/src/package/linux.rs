//! `kompoz package linux`: the app for Linux, from one layout of it (a prefix, as /usr's):
//!
//! ```text
//! bin/<program>                              → ../lib/<package>/<program>
//! lib/<package>/<program>                    and the files it reads beside itself (include)
//! share/applications/<id>.desktop            its desktop entry (desktop.rs)
//! share/man/man1/<program>.1.gz              its manual page
//! share/metainfo/<id>.metainfo.xml           its AppStream metadata
//! share/icons/hicolor/<n>x<n>/apps/<id>.png  its icons
//! share/polkit-1/actions/<id>.policy         its authentication prompt's polkit action, if it has one
//! share/licenses/<package>/                  KompozR's, the app's own, the crates' (THIRD-PARTY.txt, crates/)
//! ```
//!
//! (stage 21) A package installed at a prefix it knows (the .deb's, .rpm's and AUR's /usr; the .tar.gz's
//! /usr/local, where it is installed for everyone) also has what names that prefix ([`lay_out_prefixed`]):
//!
//! ```text
//! libexec/<id>/<helper>                      each of `linux.privileged_helpers`' programs (0755; the AUR's
//!                                            /usr/lib/<id>/: Arch has no libexec, system.rs)
//! share/polkit-1/actions/<id>.policy         one policy: an action `<id>.<helper>` of each, pkexec running
//!                                            the program there (App::polkit_policy_in), with the
//!                                            authentication prompt's action where it has one
//! share/dbus-1/services/<id>.<last>.service  a D-Bus service file of each of `linux.dbus_services`' names
//!                                            (manifest::dbus_service_file): Exec=<prefix>/bin/<program>
//! ```
//!
//! A helper is a program of the app's package of its name (built as the app's is, stripped as it is) or a file of
//! that name beside its manifest. The Flatpak and the AppImage have no helper: nothing in a sandbox runs as root, and
//! polkit reads no policy from inside an AppImage (its path changes as it is mounted); packaging says so (the
//! privileged library's `is_privileged_available` is false in the Flatpak; in the AppImage `run_privileged_helper`
//! finds no helper: `NotFound`). The Flatpak exports a service file of each name
//! of its own (`<id>.<one part>`: flatpak names a service file by its name, and rewrites its Exec to run the app),
//! and owns the others (`--own-name`) to serve them while it runs, never started for them; the AppImage has no
//! service file (no fixed path for the bus to start), as packaging says.
//!
//! - `<package>-<version>-linux-<arch>.tar.gz`: that layout in a folder of that name with a README.txt (copied into
//!   ~/.local or /usr/local it is installed: the program on PATH, the menu entry, the icon), and
//!   `lib/<package>/kompoz-installed-files.txt`: every file and link it installs, one path a line relative to the
//!   prefix, sorted, the list itself among them — what the app's updater replaces, and removes of an older version
//!   that the newer doesn't have (and what a user removes it by).
//! - `<package>-<version>-linux-<arch>.AppImage`: an AppDir of it (usr/ the layout; AppRun, the entry and the icon at
//!   its top) made into one file by appimagetool, with the AppImage type 2 runtime. Both are downloaded once into
//!   ~/.cache/kompoz/appimage, pinned (appimagetool 1.9.1, the runtime of 2025-11-08: their releases' SHA-256
//!   checked), so a build is the same on every machine. appimagetool runs extracted
//!   (`APPIMAGE_EXTRACT_AND_RUN`): no FUSE needed to build (CI's containers have none).
//!   An app whose manifest has `[package.metadata.kompoz.linux] appimage_update` (the AppImage specification's
//!   update information: `gh-releases-zsync|<owner>|<repo>|latest|<file>.zsync`, `zsync|<URL>`,
//!   `pling-v1-zsync|<id>|<file>.zsync`), or whose `[package.metadata.kompoz.updates] github` names the releases it
//!   updates itself from (then derived: `gh-releases-zsync|<owner>|<repo>|latest|<package>-*-linux-<arch>.AppImage.
//!   zsync`, `latest-all` with `prereleases = true`), gets it embedded (appimagetool's `--updateinformation`: the runtime's
//!   `.upd_info` section) and `<package>-<version>-linux-<arch>.AppImage.zsync` beside the AppImage (made by the
//!   zsyncmake appimagetool ships, run in --out), so AppImageUpdate and the launchers update it from the release
//!   with only the blocks that changed. A pattern naming another AppImage's `.zsync` (another arch's, another
//!   package's) stops packaging before the build; after it the section is read back and must be the manifest's,
//!   and the `.zsync` must be this AppImage's (its name and length; with `--check` its SHA-1 too).
//! - `<package>-<version>-linux-<arch>.flatpak`: a Flatpak manifest (JSON: flatpak-builder reads it as YAML's
//!   equal) installing the layout into /app on org.freedesktop.Platform 26.08, built by flatpak-builder into a
//!   repository and exported as a single-file bundle (`flatpak build-bundle`; `flatpak install --user <file>`).
//!   The program is the one built here, not built again in the SDK: the bundle is what the other packages ship,
//!   and the runtime's glibc (2.44) is newer than any the program is built against (CI's, this machine's 2.43),
//!   which is what a prebuilt program needs. Its sandbox: Wayland (X11 where there's none), the GPU (Vulkan through
//!   the runtime's Mesa), the network (images by URL), notifications and the tray's watcher.
//!   flatpak-builder: the system's (`flatpak-builder`) or Flathub's (`flatpak run org.flatpak.Builder`); the
//!   runtime and SDK installed from Flathub for the user (`--install-deps-from=flathub`) as it builds.
//! - the distributions' own packages of the layout under /usr: a .deb, an .rpm and an AUR package (system.rs),
//!   made where their tools are (dpkg-deb, rpmbuild; makepkg builds the AUR's, whose files are always written),
//!   said where they aren't, required with `--deb`, `--rpm`, `--aur`.
//!
//! A program of an optimized build (any profile but dev's and test's) is stripped of its symbol table where binutils'
//! `strip` is (said where it isn't), as the distributions ship programs; a debug build's is kept as built.
//! `--check` runs each package's program and, where they are installed, the distributions' linters on their packages:
//! lintian (Debian's profile) on the .deb, rpmlint on the .rpm (with its filters, system.rs), namcap on the AUR's;
//! their errors fail the check.
//!
//! An app that plays with libmpv (kompoz-mpv) ships it in the AppImage and the Flatpak, with the libraries it needs
//! that a desktop doesn't have (`lib/<package>/mpv/`, libraries.rs: kompoz-mpv loads it from beside the program);
//! the other packages ask the system for it (the .tar.gz's README says to install it). An app whose manifest says
//! `mpv = { codecs_left_out = ["hevc", "vvc"] }` ships the store's libmpv built without those codecs (their decoders and encoders)
//! (`libmpv-no-hevc-vvc`, prebuilt.rs), never the system's in its place (it may have them: packaging stops, saying
//! to install the package), its libavcodec checked to neither decode nor encode them first (libraries.rs'
//! `codecs_left_out`); the .deb, .rpm and AUR package still depend on the system's libmpv, whose codecs are the
//! distribution's.
//!
//! The prebuilt packages its KompozR crates need (GStreamer's for `media`, WPE WebKit for `webview`, libmpv for
//! `mpv`: the crates' own `[package.metadata.kompoz.prebuilt]`, prebuilt.rs), where they are installed in the store for the target (`kompoz add`,
//! `kompoz packages install`), are shipped in the .tar.gz, the AppImage and the Flatpak:
//!
//! ```text
//! lib/<package>/packages/<name>/             each package as the store has it (its lib/, libexec/, share/licenses/)
//! share/licenses/<package>/packages/<name>/  its licenses
//! bin/<program>                              a launcher (prebuilt.rs) that runs ../lib/<package>/<program> with
//!                                            them (LD_LIBRARY_PATH, GStreamer's plugins, scanner and registry)
//! ```
//!
//! (the AppImage's AppRun the same launcher). The .deb, the .rpm and the AUR's package ask the system for them, as
//! before; a package that isn't installed is said, and the app uses the system's.

use super::app::{App, Opens};
use super::desktop::{desktop_entry, metainfo, xml_escaped};
use super::libraries::{self, LIBMPV, MPV_FOLDER};
use super::system::{self, Needs};
use super::{Flatpak, Made, Options, copy, copy_tree, licenses, on_path, run_checked, symlink, write_file};
use crate::prebuilt::{self, Layout};
use kompoz_archive::write as archive;
use std::path::{Path, PathBuf};
use std::process::Command;

/// appimagetool's release and its files' SHA-256 (GitHub's digests of the release's assets).
const APPIMAGETOOL: &str = "1.9.1";
const APPIMAGETOOL_SHA256: [(&str, &str); 2] = [
    ("x86_64", "ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0"),
    ("aarch64", "f0837e7448a0c1e4e650a93bb3e85802546e60654ef287576f46c71c126a9158"),
];
/// The AppImage type 2 runtime (AppImage/type2-runtime's release) put before the image.
const RUNTIME: &str = "20251108";
const RUNTIME_SHA256: [(&str, &str); 2] = [
    ("x86_64", "2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d"),
    ("aarch64", "00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444"),
];
/// The Flatpak runtime: freedesktop's newest (supported two years), its glibc 2.44.
pub(crate) const FLATPAK_RUNTIME_VERSION: &str = "26.08";

/// The layout (above) at `dir` from the built `program`.
pub(crate) fn lay_out(root: &Path, app: &App, program: &Path, target: &str, dir: &Path) -> Result<(), String> {
    let lib = dir.join("lib").join(&app.package);
    copy(program, &lib.join(&app.bin))?;
    for include in &app.includes {
        let source = app.dir.join(include);
        let name = source.file_name().ok_or_else(|| format!("include {include}: no file name"))?;
        copy_tree(&source, &lib.join(name))?;
    }
    symlink(&format!("../lib/{}/{}", app.package, app.bin), &dir.join("bin").join(&app.bin))?;
    let share = dir.join("share");
    write_file(
        &share.join("applications").join(format!("{}.desktop", app.id)),
        desktop_entry(app, &app.bin).as_bytes(),
        0o644,
    )?;
    write_file(&share.join("metainfo").join(format!("{}.metainfo.xml", app.id)), metainfo(app).as_bytes(), 0o644)?;
    // (gzipped as the distributions' are: no name, no time)
    let man = archive::gzip_at(man_page(app).as_bytes(), 0);
    write_file(&share.join("man/man1").join(format!("{}.1.gz", app.bin)), &man, 0o644)?;
    if let Some(policy) = polkit_file(app, None) {
        write_file(&share.join("polkit-1/actions").join(format!("{}.policy", app.id)), policy.as_bytes(), 0o644)?;
    }
    for icon in &app.icons {
        let size = format!("{0}x{0}", icon.size);
        copy(&icon.path, &share.join("icons/hicolor").join(size).join("apps").join(format!("{}.png", app.id)))?;
    }
    licenses(root, app, target, &share.join("licenses").join(&app.package))
}

/// Text for a manual page's roff: its backslashes escaped, a line starting with a control character (`.`, `'`)
/// made text.
fn roff(text: &str) -> String {
    let text = text.replace('\\', "\\e");
    if text.starts_with(['.', '\'']) { format!("\\&{text}") } else { text }
}

/// The program's manual page (man(7)'s macros): its name and summary, how it is run, its description.
pub(crate) fn man_page(app: &App) -> String {
    let arguments = match app.opens {
        Opens::Nothing => "",
        Opens::Files => "[\\fIFILE\\fR]...\n",
        Opens::Uris => "[\\fIURI\\fR]...\n",
    };
    let description = if app.description.is_empty() { &app.summary } else { &app.description };
    let body: Vec<String> = system::wrapped(description, 79)
        .iter()
        .map(|l| if l.is_empty() { ".PP".to_string() } else { roff(l) })
        .collect();
    let opens = match app.opens {
        Opens::Nothing => String::new(),
        _ => format!(
            ".PP\nIt opens what it is given ({}): the desktop's \\(lqOpen with\\(rq gives it several at once.\n",
            roff(&app.mime_types.join(", "))
        ),
    };
    let quoted = |s: &str| roff(s).replace('"', "\\(dq");
    format!(
        ".TH \"{title}\" \"1\" \"{date}\" \"{name} {version}\" \"User Commands\"\n\
         .SH NAME\n{bin} \\- {summary}\n\
         .SH SYNOPSIS\n.B {bin}\n{arguments}\
         .SH DESCRIPTION\n{body}\n{opens}\
         .PP\nIt runs in a window of its own; the desktop's menus have it as {name} ({id}.desktop).\n\
         .SH SEE ALSO\n{see}",
        title = quoted(&app.bin.to_uppercase()),
        date = super::desktop::release_date(),
        name = quoted(&app.name),
        version = quoted(&app.version),
        bin = roff(&app.bin),
        summary = roff(&app.summary),
        body = body.join("\n"),
        id = app.id,
        see = if app.homepage.is_empty() { String::new() } else { format!("{}\n", roff(&app.homepage)) },
    )
}

/// The program in the layout stripped of its symbol table (binutils' `strip`; the target's own, `<arch>-linux-gnu-strip`,
/// for another architecture's), where it is: said where it isn't.
fn strip(program: &Path, arch: &str) -> Result<(), String> {
    let tool = if arch == std::env::consts::ARCH { "strip".to_string() } else { format!("{arch}-linux-gnu-strip") };
    match on_path(&tool) {
        Some(tool) => run_checked(Command::new(tool).arg("--strip-all").arg(program)),
        None => {
            println!("package: no {tool} here: the program is shipped with its symbol table");
            Ok(())
        }
    }
}

/// The app's id as polkit's ids are written (kompoz-authentication's linux::action_id).
fn polkit_id(id: &str) -> String {
    id.to_ascii_lowercase().replace('_', "-")
}

/// The polkit action LocalAuthenticator asks for on Linux: the user's own authentication, each time.
fn authentication_action(app: &App, message: &str) -> String {
    format!(
        "  <action id=\"{id}.authenticate\">\n    <description>{name}</description>\n    <message>{message}</message>\n    \
         <defaults>\n      <allow_any>no</allow_any>\n      <allow_inactive>no</allow_inactive>\n      \
         <allow_active>auth_self</allow_active>\n    </defaults>\n  </action>\n",
        id = polkit_id(&app.id),
        name = xml_escaped(&app.name),
        message = xml_escaped(message),
    )
}

/// The app's polkit policy (`share/polkit-1/actions/<id>.policy`), none where it has no action: (stage 21) with the
/// folder its helpers are installed in (`<prefix>/libexec/<id>`, the AUR's `/usr/lib/<id>`), an action of each of
/// `linux.privileged_helpers` (kompoz-api-index's `App::polkit_policy_in`: pkexec running `<folder>/<name>`); the
/// authentication prompt's action where it has one. Without a folder (the AppImage's and the Flatpak's tree, which
/// have no helper) the prompt's alone.
pub(crate) fn polkit_file(app: &App, helpers_in: Option<&str>) -> Option<String> {
    let authentication = app.authentication.as_ref().map(|m| authentication_action(app, m));
    let helpers = helpers_in.and_then(|dir| {
        // (the tool's id and developer: an id derived for KompozR's own apps, the developer its default)
        let mut table = app.kompoz.clone();
        table.id = Some(app.id.clone());
        table.developer = Some(app.developer.clone());
        table.polkit_policy_in(dir)
    });
    match (helpers, authentication) {
        (Some(policy), Some(action)) => {
            let end = policy.rfind("</policyconfig>")?;
            Some(format!("{}{action}{}", &policy[..end], &policy[end..]))
        }
        (Some(policy), None) => Some(policy),
        (None, Some(action)) => Some(format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <!DOCTYPE policyconfig PUBLIC \"-//freedesktop//DTD PolicyKit Policy Configuration 1.0//EN\"\n  \
             \"http://www.freedesktop.org/standards/PolicyKit/1/policyconfig.dtd\">\n\
             <policyconfig>\n  <vendor>{}</vendor>\n{action}</policyconfig>\n",
            xml_escaped(&app.developer)
        )),
        (None, None) => None,
    }
}

/// (stage 21) Each of `linux.privileged_helpers`' programs, as its packages install it: a program of the app's
/// package of its name, built as the app's is (stripped where the app's is), else a file of that name beside its
/// manifest; copied into `dir`.
fn helper_programs(
    app: &App,
    o: &Options,
    debug: bool,
    arch: &str,
    dir: &Path,
) -> Result<Vec<(String, PathBuf)>, String> {
    let mut helpers = Vec::new();
    for helper in &app.kompoz.linux_privileged_helpers {
        let name = &helper.name;
        let into = dir.join(name);
        if app.bins.contains(name) {
            copy(&super::build_bin(app, o, o.target.as_deref(), name)?, &into)?;
            if !debug {
                strip(&into, arch)?;
            }
        } else {
            let beside = app.dir.join(name);
            if !beside.is_file() {
                return Err(format!(
                    "[[package.metadata.kompoz.linux.privileged_helpers]] {name:?}: no program of that name in {} \
                     (its programs: {}) and no file {}",
                    app.package,
                    app.bins.join(", "),
                    beside.display()
                ));
            }
            copy(&beside, &into)?;
        }
        helpers.push((name.clone(), into));
    }
    Ok(helpers)
}

/// (stage 21) What a package installed under `prefix` (`/usr`, `/usr/local`) has that names it, in its layout at
/// `dir`: the privileged helpers' programs in `libexec/<id>/`, the polkit policy of their actions (and the
/// authentication prompt's), a D-Bus service file of each of `linux.dbus_services`' names starting
/// `<prefix>/bin/<program>`.
pub(crate) fn lay_out_prefixed(
    app: &App,
    helpers: &[(String, PathBuf)],
    prefix: &str,
    dir: &Path,
) -> Result<(), String> {
    for (name, program) in helpers {
        let bytes = std::fs::read(program).map_err(|e| format!("{}: {e}", program.display()))?;
        write_file(&dir.join("libexec").join(&app.id).join(name), &bytes, 0o755)?;
    }
    let prefix = prefix.trim_end_matches('/');
    if let Some(policy) = polkit_file(app, Some(&format!("{prefix}/libexec/{}", app.id))) {
        let file = dir.join("share/polkit-1/actions").join(format!("{}.policy", app.id));
        write_file(&file, policy.as_bytes(), 0o644)?;
    }
    let exec = format!("{prefix}/bin/{}", app.bin);
    for name in &app.kompoz.linux_dbus_services {
        let (file, text) = kompoz_api_index::manifest::dbus_service_file(&app.id, name, &exec);
        write_file(&dir.join("share/dbus-1/services").join(file), text.as_bytes(), 0o644)?;
    }
    Ok(())
}

/// (stage 21) The D-Bus names of `linux.dbus_services` a Flatpak can be started for: its own, whose service file
/// flatpak exports (the file named as the name, `<id>.<one part>`); the others it owns while it runs alone.
pub(crate) fn flatpak_services(app: &App) -> (Vec<&String>, Vec<&String>) {
    app.kompoz.linux_dbus_services.iter().partition(|name| {
        let (file, _) = kompoz_api_index::manifest::dbus_service_file(&app.id, name, "");
        file == format!("{name}.service")
    })
}

fn readme(app: &App, top: &str, mpv: bool, shipped: &[Layout]) -> String {
    let helpers: Vec<&str> = app.kompoz.linux_privileged_helpers.iter().map(|h| h.name.as_str()).collect();
    let what = match (app.authentication.is_some(), helpers.is_empty()) {
        (true, true) => Some("Its authentication prompt needs its polkit action"),
        (true, false) => Some("Its authentication prompt and its privileged helpers need their polkit actions"),
        (false, false) => Some("Its privileged helpers need their polkit actions"),
        (false, true) => None,
    };
    let mut polkit = match what {
        Some(what) => format!(
            "{what} where polkit looks for them:\n\
             \x20   sudo cp share/polkit-1/actions/{}.policy /usr/share/polkit-1/actions/\n\n",
            app.id
        ),
        None => String::new(),
    };
    if !helpers.is_empty() {
        polkit.push_str(&format!(
            "Its privileged helpers run as root through pkexec only when it is installed for everyone under\n\
             /usr/local, the place its policy names:\n\
             \x20   libexec/{id}/: {names}\n\n",
            id = app.id,
            names = helpers.join(", ")
        ));
    }
    let services = &app.kompoz.linux_dbus_services;
    if !services.is_empty() {
        polkit.push_str(&format!(
            "The session bus starts it for these names by its files in share/dbus-1/services/:\n\
             \x20   {names}\n\
             They are made for /usr/local; installed for yourself, point them at ~/.local:\n\
             \x20   sed -i \"s|^Exec=/usr/local/|Exec=$HOME/.local/|\" ~/.local/share/dbus-1/services/{id}.*.service\n\n",
            names = services.join(", "),
            id = app.id
        ));
    }
    let dirs = if helpers.is_empty() { "bin lib share" } else { "bin lib libexec share" };
    // (libmpv's package, or a build of it without codecs)
    let is_libmpv = |name: &str| name == prebuilt::LIBMPV_PACKAGE || !prebuilt::libmpv_left_out(name).is_empty();
    let mpv = if mpv && !shipped.iter().any(|l| is_libmpv(&l.name)) {
        "It plays media with mpv: it needs libmpv (libmpv.so.2: Debian's and Ubuntu's libmpv2, Fedora's mpv-libs,\n\
         Arch's mpv).\n\n"
    } else {
        ""
    };
    let mpv = if shipped.is_empty() {
        mpv.to_string()
    } else {
        let names: Vec<&str> = shipped.iter().map(|l| l.name.as_str()).collect();
        format!(
            "{mpv}It ships prebuilt libraries in lib/{package}/{folder}/ ({names}); bin/{bin} runs it with them.\n\n",
            package = app.package,
            folder = prebuilt::FOLDER,
            names = names.join(", "),
            bin = app.bin
        )
    };
    format!(
        "{name} {version} for Linux ({id})\n\n\
         Run it from here: ./bin/{bin}\n\n\
         Install it for yourself (the program on PATH, its menu entry and icon):\n\
         \x20   cp -r {dirs} ~/.local/\n\
         or for everyone:\n\
         \x20   sudo cp -r {dirs} /usr/local/\n\
         Remove it by deleting what was copied: every path lib/{package}/{list} lists, relative to\n\
         where it went (~/.local, /usr/local), then the folders lib/{package}/ and share/licenses/{package}/.\n\n{polkit}\
         It draws with Vulkan: the computer's driver (Mesa's on most; its lavapipe draws on the CPU where there is\n\
         no GPU). It needs glibc, the Vulkan loader (libvulkan.so.1), and for its windows Wayland's or X11's client\n\
         libraries and libxkbcommon, which desktops have.\n\n{mpv}\
         The licenses of what is in it: share/licenses/{package}/ ({top}).\n",
        name = app.name,
        version = app.version,
        id = app.id,
        bin = app.bin,
        package = app.package,
        list = INSTALLED_FILES,
    )
}

/// The .tar.gz's list of what it installs, in `lib/<package>/`.
pub(crate) const INSTALLED_FILES: &str = "kompoz-installed-files.txt";

/// The list of what the layout at `prefix` installs: every file and symbolic link under it (not its folders, not
/// the archive's README.txt), `/`-separated and relative to it, the list itself (`lib/<package>/`
/// [`INSTALLED_FILES`]) among them, sorted, one a line. The app's updater replaces a tar install by it, removing
/// the paths an older version's list has that the newer one lacks.
fn installed_files(prefix: &Path, package: &str) -> Result<String, String> {
    let own = format!("lib/{package}/{INSTALLED_FILES}");
    let mut paths: Vec<String> = archive::entries_of(prefix, "")?
        .into_iter()
        .filter(|e| e.kind != archive::Kind::Dir && e.path != "README.txt" && e.path != own)
        .map(|e| e.path)
        .collect();
    paths.push(own);
    paths.sort();
    if let Some(bad) = paths.iter().find(|p| p.contains('\n')) {
        return Err(format!("{bad:?}: a path with a line break can't be listed in {INSTALLED_FILES}"));
    }
    Ok(paths.iter().map(|p| format!("{p}\n")).collect())
}

/// The host's (or `--target`'s) triple and architecture.
fn target_of(o: &Options) -> Result<(String, String), String> {
    let target = match &o.target {
        Some(t) => t.clone(),
        None => super::macos::host_target()?,
    };
    if !target.contains("-linux-") {
        return Err(format!("{target}: not a Linux target"));
    }
    let arch = target.split('-').next().unwrap_or_default().to_string();
    Ok((target, arch))
}

pub(crate) fn run(root: &Path, app: &App, o: &Options, out: &Path) -> Result<Vec<PathBuf>, String> {
    if app.icons.is_empty() {
        return Err(format!("{}: no icon (icons/*.png, or [package.metadata.kompoz] icons)", app.package));
    }
    let (target, arch) = target_of(o)?;
    let top = format!("{}-{}-linux-{arch}", app.package, app.version);
    // (the AppImage's update information, the manifest's or derived from `updates.github`, finds this AppImage's
    // .zsync: said before anything is built)
    let update_information = app.appimage_update(&arch);
    if o.appimage
        && let Some(info) = &update_information
    {
        let pattern = format!("{}-*-linux-{arch}.AppImage.zsync", app.package);
        finds_zsync(info, &format!("{top}.AppImage.zsync"), &pattern)?;
    }
    // (the host's own build: --target only where asked, so the program is the one `cargo build` makes)
    let program = super::build_program(app, o, o.target.as_deref())?;
    let manifest = Some(app.manifest.as_path());
    let linked = crate::linked::linked(root, manifest, &app.package, &target)?;
    let needs = needs(app, &linked, &program)?;
    println!("package: the app's KompozR libraries: {}", linked.libraries().into_iter().collect::<Vec<_>>().join(", "));
    // (libmpv shipped in the AppImage and the Flatpak: found here first, so a package isn't made without it; the
    // store's, where it has it — the build the manifest chooses, where it chooses one)
    let left_out = &app.mpv_codecs_left_out;
    let mpv_package = chosen_mpv_package(mpv_package(&linked), left_out)?;
    let store_mpv = match &mpv_package {
        Some(name) => prebuilt::linux_packages(std::slice::from_ref(name), &target).0,
        None => Vec::new(),
    };
    let bundles = o.appimage || o.flatpak != Flatpak::No;
    let source = mpv_source(needs.mpv, bundles, !store_mpv.is_empty(), mpv_package.as_deref(), left_out, &target)?;
    let libmpv = match source {
        MpvSource::System => Some(libraries::find_library(LIBMPV).ok_or_else(|| {
            format!(
                "{}'s program plays with libmpv (kompoz-mpv), which the AppImage and the Flatpak ship: {LIBMPV} isn't \
                 installed here (Debian's and Ubuntu's libmpv2, Fedora's mpv-libs, Arch's mpv); or set \
                 [package.metadata.kompoz] mpv = false, or --no-appimage --no-flatpak",
                app.package
            )
        })?),
        MpvSource::Store | MpvSource::Nothing => None,
    };
    if needs.mpv {
        let which = match &mpv_package {
            Some(name) if !left_out.is_empty() => format!(" ({name}: without {})", left_out.join(", ")),
            _ => String::new(),
        };
        println!(
            "package: the app plays with libmpv{which}: shipped in the AppImage and the Flatpak, needed by the others"
        );
        if !left_out.is_empty() {
            println!(
                "package: the .deb, .rpm and AUR package depend on the system's libmpv, whose codecs are the \
                 distribution's (it may have {})",
                left_out.join(", ")
            );
        }
    }
    let (shipped, libmpv) = prebuilt_packages(&linked, &needs, &target, libmpv, mpv_package.as_deref(), left_out)?;
    // (the build without the codecs checked to have none of them before it is shipped)
    if needs.mpv
        && !left_out.is_empty()
        && let Some((name, dir)) = shipped.iter().find(|(n, _)| Some(n.as_str()) == mpv_package.as_deref())
    {
        let said = libraries::codecs_left_out(&dir.join("lib"), &prebuilt::libmpv_left_out(name), &target)?;
        println!("package: {name}: {said}");
    }
    let packager = system::maintainer(app);
    if (o.deb != Made::No || o.rpm != Made::No) && !system::has_address(packager) {
        println!(
            "package: the .deb's and .rpm's maintainer {packager:?} has no address, which Debian's tools want: set \
             [package.metadata.kompoz] maintainer = \"Name <mail@example.com>\" (or the crate's authors)"
        );
    }
    let staging = out.join(format!("{}-linux", app.package));
    if staging.exists() {
        std::fs::remove_dir_all(&staging).map_err(|e| format!("{}: {e}", staging.display()))?;
    }
    let mut made = Vec::new();
    let debug = matches!(o.profile.as_str(), "dev" | "test");
    // (stage 21: the privileged helpers' programs, for the packages installed at a prefix)
    let helpers = helper_programs(app, o, debug, &arch, &staging.join("helpers"))?;
    let services = &app.kompoz.linux_dbus_services;

    // The archive.
    let tree = staging.join("tree");
    lay_out(root, app, &program, &target, &tree)?;
    if !debug {
        strip(&tree.join("lib").join(&app.package).join(&app.bin), &arch)?;
    }
    validate(&tree, app)?;
    // (the prebuilt packages in a copy of the layout: the distributions' packages ask the system for them)
    let shipped_tree = if shipped.is_empty() {
        tree.clone()
    } else {
        let with = staging.join("shipped-tree");
        copy_tree_links(&tree, &with)?;
        ship_packages(app, &shipped, &with)?;
        with
    };
    let layout: Vec<Layout> = shipped.iter().map(|(n, d)| Layout::of(n, d)).collect();
    let tar_dir = staging.join("tar");
    copy_tree_links(&shipped_tree, &tar_dir)?;
    // (installed for everyone, /usr/local: its README says how)
    lay_out_prefixed(app, &helpers, "/usr/local", &tar_dir)?;
    let list = installed_files(&tar_dir, &app.package)?;
    write_file(&tar_dir.join("lib").join(&app.package).join(INSTALLED_FILES), list.as_bytes(), 0o644)?;
    write_file(&tar_dir.join("README.txt"), readme(app, &top, needs.mpv, &layout).as_bytes(), 0o644)?;
    let tar_gz = out.join(format!("{top}.tar.gz"));
    archive::write_tar_gz(&tar_dir, &top, &tar_gz)?;
    made.push(tar_gz.clone());

    // The AppImage.
    let mut appimage = None;
    if o.appimage {
        if !helpers.is_empty() {
            println!(
                "package: the AppImage has no privileged helper ({}): polkit reads no policy from inside an AppImage \
                 (run_privileged_helper finds none there); the .deb, .rpm, AUR package and .tar.gz have them",
                app.kompoz.linux_privileged_helpers.iter().map(|h| h.name.as_str()).collect::<Vec<_>>().join(", ")
            );
        }
        if !services.is_empty() {
            println!(
                "package: the AppImage has no D-Bus service file ({}): it has no fixed path for the bus to start; the \
                 bus starts the app for them from its other packages",
                services.join(", ")
            );
        }
        let path = out.join(format!("{top}.AppImage"));
        let appdir = staging.join("AppDir");
        let information = update_information.as_deref();
        let zsync = make_appimage(app, &shipped_tree, libmpv.as_deref(), &layout, information, &appdir, &arch, &path)?;
        made.push(path.clone());
        made.extend(zsync.clone());
        appimage = Some((path, zsync));
    }

    // The Flatpak.
    let mut flatpak = None;
    if o.flatpak != Flatpak::No {
        match builder() {
            Some(builder) => {
                let path = out.join(format!("{top}.flatpak"));
                // (libmpv and the D-Bus service files of its own names in a copy of the layout: the other packages
                // ask the system for libmpv, and start the program at their own prefix)
                let (own, others) = flatpak_services(app);
                if !helpers.is_empty() {
                    println!(
                        "package: the Flatpak has no privileged helper ({}): nothing in a sandbox runs as root \
                         (is_privileged_available is false there)",
                        app.kompoz
                            .linux_privileged_helpers
                            .iter()
                            .map(|h| h.name.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    );
                }
                if !others.is_empty() {
                    let names: Vec<&str> = others.iter().map(|n| n.as_str()).collect();
                    println!(
                        "package: the Flatpak owns {} while it runs (--own-name), but the bus doesn't start it for that: \
                         flatpak exports a service file only of a name of the app id's ({}.<name>)",
                        names.join(", "),
                        app.id
                    );
                }
                let flatpak_tree = if libmpv.is_some() || !own.is_empty() {
                    let with = staging.join("flatpak-tree");
                    let _ = std::fs::remove_dir_all(&with);
                    copy_tree_links(&shipped_tree, &with)?;
                    if let Some(libmpv) = &libmpv {
                        libraries::ship_with(libmpv, &with.join("lib").join(&app.package).join(MPV_FOLDER))?;
                    }
                    // (flatpak rewrites Exec as it exports the file: `flatpak run` of the app)
                    for name in own {
                        let exec = format!("/app/bin/{}", app.bin);
                        let (file, text) = kompoz_api_index::manifest::dbus_service_file(&app.id, name, &exec);
                        write_file(&with.join("share/dbus-1/services").join(file), text.as_bytes(), 0o644)?;
                    }
                    with
                } else {
                    shipped_tree.clone()
                };
                let build =
                    make_flatpak(app, &needs.sandbox, &builder, &flatpak_tree, &staging.join("flatpak"), &arch, &path)?;
                made.push(path.clone());
                flatpak = Some((builder, build));
            }
            None if o.flatpak == Flatpak::Required => {
                return Err("no flatpak-builder (the system's, or Flathub's org.flatpak.Builder)".into());
            }
            None => println!(
                "package: no flatpak-builder here (the system's, or `flatpak install --user flathub org.flatpak.Builder`): \
                 the Flatpak isn't made"
            ),
        }
    }

    // The distributions' packages (their layout under /usr, with what names it: stage 21).
    let system_tree = if helpers.is_empty() && services.is_empty() {
        tree.clone()
    } else {
        let with = staging.join("system-tree");
        copy_tree_links(&tree, &with)?;
        lay_out_prefixed(app, &helpers, "/usr", &with)?;
        with
    };
    let tree = system_tree;
    let deb = made_where(o.deb, "dpkg-deb", "the .deb", on_path("dpkg-deb").is_some())?.then(|| {
        let path = out.join(format!("{top}.deb"));
        system::make_deb(app, &tree, &staging.join("deb"), &arch, &needs, &path).map(|()| path)
    });
    let deb = deb.transpose()?;
    made.extend(deb.clone());
    let rpm = made_where(o.rpm, "rpmbuild", "the .rpm", on_path("rpmbuild").is_some())?.then(|| {
        let path = out.join(format!("{top}.rpm"));
        system::make_rpm(app, &tree, &staging.join("rpm"), &arch, &needs, &path).map(|()| path)
    });
    let rpm = rpm.transpose()?;
    made.extend(rpm.clone());
    let mut arch_package = None;
    if o.aur != Made::No {
        let dir = out.join(format!("{top}-aur"));
        let build = made_where(o.aur, "makepkg (not as root)", "the AUR's package", system::makepkg_here())?;
        let build_dir = staging.join("aur-build");
        arch_package = system::make_aur(app, &tar_gz, &top, &arch, &needs, &dir, build.then_some(build_dir.as_path()))?;
        made.push(dir);
        if let Some(built) = &arch_package {
            let path = out.join(built.file_name().ok_or("no package name")?);
            std::fs::rename(built, &path).map_err(|e| format!("{}: {e}", path.display()))?;
            arch_package = Some(path.clone());
            made.push(path);
        }
    }

    if o.check {
        let checks = staging.join("check");
        // (unpacked by the system's tar, run from where it lands, as a user would)
        let unpacked = checks.join("tar");
        let _ = std::fs::remove_dir_all(&unpacked);
        std::fs::create_dir_all(&unpacked).map_err(|e| format!("{}: {e}", unpacked.display()))?;
        run_checked(Command::new("tar").arg("-xzf").arg(&tar_gz).arg("-C").arg(&unpacked))?;
        // (its list what the system's tar unpacked)
        let prefix = unpacked.join(&top);
        let list = prefix.join("lib").join(&app.package).join(INSTALLED_FILES);
        let listed = std::fs::read_to_string(&list).map_err(|e| format!("{}: {e}", list.display()))?;
        if listed != installed_files(&prefix, &app.package)? {
            return Err(format!("{}: not what the archive unpacks", list.display()));
        }
        println!("package: {INSTALLED_FILES}: the {} paths the archive installs", listed.lines().count());
        super::run_headless(&unpacked.join(&top).join("bin").join(&app.bin), &[], &checks.join("tar-run"))?;
        if let Some((appimage, zsync)) = &appimage {
            if let Some(zsync) = zsync {
                check_zsync(appimage, zsync, true)?;
                println!("package: {}: the AppImage's (its SHA-1)", zsync.display());
            }
            // (without FUSE, as CI's runners and containers are: the runtime extracts itself and runs that)
            let fuse = Path::new("/dev/fuse").exists()
                && (on_path("fusermount3").is_some() || on_path("fusermount").is_some());
            let env: &[(&str, &str)] = if fuse { &[] } else { &[("APPIMAGE_EXTRACT_AND_RUN", "1")] };
            println!("package: the AppImage run {}", if fuse { "mounted (FUSE)" } else { "extracted (no FUSE)" });
            super::run_headless(appimage, env, &checks.join("appimage-run"))?;
        }
        if let Some((builder, (manifest, build_dir))) = &flatpak {
            check_flatpak(app, builder, manifest, build_dir, &checks.join("flatpak-run"))?;
        }
        // (each package unpacked by its own tools, or bsdtar, its /usr's program run from there)
        let unpacked_run = |name: &str, unpack: &mut dyn FnMut(&Path) -> Result<(), String>| -> Result<(), String> {
            let into = checks.join(name);
            let _ = std::fs::remove_dir_all(&into);
            std::fs::create_dir_all(&into).map_err(|e| format!("{}: {e}", into.display()))?;
            unpack(&into)?;
            super::run_headless(&into.join("usr/bin").join(&app.bin), &[], &checks.join(format!("{name}-run")))
        };
        if let Some(deb) = &deb {
            run_checked(Command::new("dpkg-deb").arg("--info").arg(deb))?;
            unpacked_run("deb", &mut |into| run_checked(Command::new("dpkg-deb").arg("-x").arg(deb).arg(into)))?;
            lint(app, Linter::Lintian, debug, deb, None, &checks)?;
        }
        if let Some(rpm) = &rpm {
            run_checked(Command::new("rpm").args(["-qp", "--requires"]).arg(rpm))?;
            unpacked_run("rpm", &mut |into| unpack_rpm(rpm, into))?;
            let filters = system::rpmlintrc(&staging.join("rpm"), app);
            lint(app, Linter::Rpmlint, debug, rpm, Some(&filters), &checks)?;
        }
        if let Some(package) = &arch_package {
            unpacked_run("arch", &mut |into| unpack_archive(package, into))?;
            if let Some(namcap) = on_path("namcap") {
                // (its errors failing, its warnings shown: the dependencies it guesses from links aren't ours,
                // the libraries being loaded at run time)
                let output = Command::new(namcap).arg(package).output().map_err(|e| format!("namcap: {e}"))?;
                let text = String::from_utf8_lossy(&output.stdout);
                print!("{text}");
                if text.lines().any(|l| l.contains(" E: ")) {
                    return Err(format!("{}: namcap found errors (above)", package.display()));
                }
            }
        }
    }
    Ok(made)
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Linter {
    Lintian,
    Rpmlint,
}

/// A package linted by its distribution's linter where it is installed (said where it isn't): lintian with Debian's
/// profile (what Debian asks of a package; the one there is on other systems too), rpmlint with the package's
/// filters. Its findings shown, its errors failing (but a maintainer without an address, which the packager said
/// above, a debug build's program not stripped, as it is built, and a filter left unused); it unpacks the package into `dir`, not /tmp
/// (which may be memory).
fn lint(
    app: &App,
    linter: Linter,
    debug: bool,
    package: &Path,
    filters: Option<&Path>,
    dir: &Path,
) -> Result<(), String> {
    let name = match linter {
        Linter::Lintian => "lintian",
        Linter::Rpmlint => "rpmlint",
    };
    let Some(tool) = on_path(name) else {
        println!("package: no {name} here: {} isn't linted", package.display());
        return Ok(());
    };
    let tmp = dir.join(format!("{name}-tmp"));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
    let mut command = Command::new(tool);
    match linter {
        Linter::Lintian => command.args(["--profile", "debian"]),
        Linter::Rpmlint => command.args(filters.map(|f| vec!["-r".as_ref(), f.as_os_str()]).unwrap_or_default()),
    };
    println!("package: {name} {}", package.display());
    let output =
        command.arg(package).env("TMPDIR", &tmp).env("LC_ALL", "C").output().map_err(|e| format!("{name}: {e}"))?;
    let _ = std::fs::remove_dir_all(&tmp);
    let text = String::from_utf8_lossy(&output.stdout);
    print!("{text}");
    // (rpmlint's spelling dictionaries' and libraries' complaints left out)
    let errors: Vec<&str> = text
        .lines()
        .filter(|l| l.contains(" E: ") || l.starts_with("E: "))
        .filter(|l| !(l.contains(" malformed-contact ") && !system::has_address(system::maintainer(app))))
        .filter(|l| !(debug && l.contains(" unstripped-binary-or-object ")))
        // (rpmlint's error for a filter an app doesn't need, as one without duplicate files: shown, not failing)
        .filter(|l| !l.contains(" unused-rpmlintrc-filter "))
        .collect();
    // (lintian's status 1, rpmlint's 2 and 3: it didn't run through; their others say what they found)
    let failed = match linter {
        Linter::Lintian => output.status.code() == Some(1),
        Linter::Rpmlint => matches!(output.status.code(), Some(2 | 3)),
    };
    if failed {
        eprint!("{}", String::from_utf8_lossy(&output.stderr));
        return Err(format!("{name} {}: {}", package.display(), output.status));
    }
    if !errors.is_empty() {
        return Err(format!("{}: {name} found {} error(s) (above)", package.display(), errors.len()));
    }
    Ok(())
}

/// Whether a package that needs `tool` is made: where it is (said where it isn't), required, or not asked for.
fn made_where(made: Made, tool: &str, what: &str, there: bool) -> Result<bool, String> {
    match made {
        Made::No => Ok(false),
        _ if there => Ok(true),
        Made::Required => Err(format!("{what} needs {tool}, which isn't here")),
        Made::WhereThere => {
            println!("package: no {tool} here: {what} isn't made");
            Ok(false)
        }
    }
}

/// A package (pacman's .tar.zst) unpacked by bsdtar.
fn unpack_archive(package: &Path, into: &Path) -> Result<(), String> {
    let tar = on_path("bsdtar").ok_or("bsdtar (libarchive) unpacks the package for its check: it isn't here")?;
    run_checked(Command::new(tar).arg("-xf").arg(package).arg("-C").arg(into))
}

/// An .rpm unpacked: its payload as a cpio archive by rpm2cpio (which decompresses what rpmbuild compressed with
/// zstd: bsdtar alone doesn't read such an rpm), unpacked by bsdtar.
fn unpack_rpm(package: &Path, into: &Path) -> Result<(), String> {
    let rpm2cpio = on_path("rpm2cpio").ok_or("rpm2cpio (rpm's) unpacks the .rpm for its check: it isn't here")?;
    let tar = on_path("bsdtar").ok_or("bsdtar (libarchive) unpacks the .rpm for its check: it isn't here")?;
    let mut payload = Command::new(rpm2cpio)
        .arg(package)
        .stdout(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("rpm2cpio: {e}"))?;
    let cpio = payload.stdout.take().ok_or("rpm2cpio: no output")?;
    let unpacked = Command::new(tar).args(["-xf", "-", "-C"]).arg(into).stdin(cpio).status();
    let read = payload.wait().map_err(|e| format!("rpm2cpio: {e}"))?;
    let unpacked = unpacked.map_err(|e| format!("bsdtar: {e}"))?;
    if !read.success() || !unpacked.success() {
        return Err(format!("{}: not unpacked (rpm2cpio {read}, bsdtar {unpacked})", package.display()));
    }
    Ok(())
}

/// The layout's tree copied, its links kept links.
pub(crate) fn copy_tree_links(from: &Path, to: &Path) -> Result<(), String> {
    let meta = std::fs::symlink_metadata(from).map_err(|e| format!("{}: {e}", from.display()))?;
    if meta.file_type().is_symlink() {
        let target = std::fs::read_link(from).map_err(|e| format!("{}: {e}", from.display()))?;
        symlink(&target.to_string_lossy(), to)
    } else if meta.is_dir() {
        std::fs::create_dir_all(to).map_err(|e| format!("{}: {e}", to.display()))?;
        for entry in std::fs::read_dir(from).map_err(|e| format!("{}: {e}", from.display()))?.flatten() {
            copy_tree_links(&entry.path(), &to.join(entry.file_name()))?;
        }
        Ok(())
    } else {
        copy(from, to)?;
        let mode = std::fs::metadata(from).map_err(|e| e.to_string())?.permissions();
        std::fs::set_permissions(to, mode).map_err(|e| format!("{}: {e}", to.display()))
    }
}

/// The desktop entry and the AppStream metadata validated by freedesktop's tools where they are installed
/// (desktop-file-validate; appstreamcli without the network): their errors fail the package.
fn validate(tree: &Path, app: &App) -> Result<(), String> {
    let entry = tree.join("share/applications").join(format!("{}.desktop", app.id));
    match on_path("desktop-file-validate") {
        Some(tool) => run_checked(Command::new(tool).arg(&entry))?,
        None => println!("package: no desktop-file-validate: the desktop entry isn't validated"),
    }
    let info = tree.join("share/metainfo").join(format!("{}.metainfo.xml", app.id));
    match on_path("appstreamcli") {
        Some(tool) => {
            // (its warnings and hints shown — an app without a homepage, say, which a store would want — its
            // errors failing; its exit status counts warnings too, so its lines are read, in English)
            let output = Command::new(tool)
                .args(["validate", "--no-net", "--no-color"])
                .arg(&info)
                .env("LC_ALL", "C")
                .output()
                .map_err(|e| format!("appstreamcli: {e}"))?;
            let text = String::from_utf8_lossy(&output.stdout);
            print!("{text}");
            if text.lines().any(|l| l.starts_with("E:")) {
                return Err(format!("{}: AppStream's validator found errors (above)", info.display()));
            }
        }
        None => println!("package: no appstreamcli: the AppStream metadata isn't validated"),
    }
    Ok(())
}

fn pinned(list: &[(&str, &'static str)], arch: &str) -> Result<&'static str, String> {
    list.iter().find(|(a, _)| *a == arch).map(|(_, sha)| *sha).ok_or_else(|| format!("no AppImage tools for {arch}"))
}

/// Whether `info`, the app's AppImage update information (the manifest standard's, checked as it was read), finds
/// the `.zsync` file named `zsync`, this AppImage's: gh-releases-zsync's and pling-v1-zsync's file pattern (`*` any
/// text, `?` one character, as AppImageUpdate matches it) must match it, or the AppImage would update itself from
/// another one's (another arch's, another package's). A zsync URL is the publisher's to serve. `hint`: the pattern
/// the error suggests.
fn finds_zsync(info: &str, zsync: &str, hint: &str) -> Result<(), String> {
    let fields: Vec<&str> = info.split('|').collect();
    let pattern = match fields[..] {
        ["gh-releases-zsync", _, _, _, file] | ["pling-v1-zsync", _, file] => file,
        _ => return Ok(()),
    };
    if matches_pattern(pattern.as_bytes(), zsync.as_bytes()) {
        Ok(())
    } else {
        Err(format!(
            "[package.metadata.kompoz.linux] appimage_update = {info:?}: its file {pattern:?} doesn't match this \
             AppImage's .zsync, {zsync}: the AppImage would update itself from another one (its file: {hint:?})"
        ))
    }
}

/// A shell-like pattern of `*` (any text) and `?` (one character) matched against the whole of `text`.
fn matches_pattern(pattern: &[u8], text: &[u8]) -> bool {
    match pattern.split_first() {
        None => text.is_empty(),
        Some((b'*', rest)) => (0..=text.len()).any(|i| matches_pattern(rest, &text[i..])),
        Some((b'?', rest)) => !text.is_empty() && matches_pattern(rest, &text[1..]),
        Some((c, rest)) => text.first() == Some(c) && matches_pattern(rest, &text[1..]),
    }
}

/// The contents of the ELF section `name` of the file at `path` (ELF64, little-endian: x86_64's and aarch64's; an
/// AppImage's is its runtime's), read up to its section headers only; none where it hasn't the section.
fn elf_section(path: &Path, name: &str) -> Result<Option<Vec<u8>>, String> {
    use std::io::Read;
    let what = |e: std::io::Error| format!("{}: {e}", path.display());
    let mut file = std::fs::File::open(path).map_err(what)?;
    let mut header = [0u8; 64];
    file.read_exact(&mut header).map_err(what)?;
    if header[..4] != *b"\x7fELF" || header[4] != 2 || header[5] != 1 {
        return Err(format!("{}: not a 64-bit little-endian ELF file", path.display()));
    }
    let u16_at = |b: &[u8], o: usize| b.get(o..o + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize);
    let u32_at = |b: &[u8], o: usize| b.get(o..o + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize);
    let u64_at = |b: &[u8], o: usize| b.get(o..o + 8).map(|b| u64::from_le_bytes(b.try_into().unwrap()) as usize);
    let bad = || format!("{}: a broken ELF file", path.display());
    let (shoff, shentsize, shnum, shstrndx) = (
        u64_at(&header, 0x28).ok_or_else(bad)?,
        u16_at(&header, 0x3a).ok_or_else(bad)?,
        u16_at(&header, 0x3c).ok_or_else(bad)?,
        u16_at(&header, 0x3e).ok_or_else(bad)?,
    );
    let end = shoff.checked_add(shentsize * shnum).ok_or_else(bad)?;
    let mut bytes = header.to_vec();
    file.take((end.saturating_sub(64)) as u64).read_to_end(&mut bytes).map_err(what)?;
    // (each section: its name's offset in the names' section, its offset, its size)
    let section = |i: usize| -> Option<(usize, usize, usize)> {
        let h = shoff + i * shentsize;
        Some((u32_at(&bytes, h)?, u64_at(&bytes, h + 0x18)?, u64_at(&bytes, h + 0x20)?))
    };
    let (_, names, names_size) = section(shstrndx).ok_or_else(bad)?;
    let names = bytes.get(names..names + names_size).ok_or_else(bad)?;
    for i in 0..shnum {
        let (at, offset, size) = section(i).ok_or_else(bad)?;
        let rest = names.get(at..).ok_or_else(bad)?;
        if rest.split(|b| *b == 0).next() == Some(name.as_bytes()) {
            return Ok(Some(bytes.get(offset..offset + size).ok_or_else(bad)?.to_vec()));
        }
    }
    Ok(None)
}

/// The update information the AppImage at `path` carries (its `.upd_info` section up to its NUL; empty: none).
fn embedded_update_information(path: &Path) -> Result<String, String> {
    let section = elf_section(path, ".upd_info")?
        .ok_or_else(|| format!("{}: no .upd_info section (not a type 2 AppImage)", path.display()))?;
    let text = section.split(|b| *b == 0).next().unwrap_or_default();
    Ok(String::from_utf8_lossy(text).into_owned())
}

/// The `.zsync` file at `zsync` checked to be the AppImage's at `appimage`: not empty, its header's `Filename` the
/// AppImage's name, its `Length` the AppImage's size and (`sha1`) its `SHA-1` the AppImage's.
fn check_zsync(appimage: &Path, zsync: &Path, sha1: bool) -> Result<(), String> {
    let text = std::fs::read(zsync).map_err(|e| format!("{}: {e} (the AppImage's .zsync)", zsync.display()))?;
    let end =
        text.windows(2).position(|w| w == b"\n\n").ok_or_else(|| format!("{}: no zsync header", zsync.display()))?;
    let header = String::from_utf8_lossy(&text[..end]);
    let field = |key: &str| header.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix(": ")).unwrap_or_default();
    let name = appimage.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    let size = std::fs::metadata(appimage).map_err(|e| format!("{}: {e}", appimage.display()))?.len();
    let wrong = |what: &str, is: &str, wanted: &str| {
        Err(format!("{}: its {what} is {is:?}, not the AppImage's {wanted:?}", zsync.display()))
    };
    if !header.starts_with("zsync: ") {
        return Err(format!("{}: not a zsync file", zsync.display()));
    }
    if field("Filename") != name {
        return wrong("Filename", field("Filename"), name);
    }
    if field("Length") != size.to_string() {
        return wrong("Length", field("Length"), &size.to_string());
    }
    if sha1 {
        let bytes = std::fs::read(appimage).map_err(|e| format!("{}: {e}", appimage.display()))?;
        let digest: String = crate::android::crypto::sha1(&bytes).iter().map(|b| format!("{b:02x}")).collect();
        if field("SHA-1") != digest {
            return wrong("SHA-1", field("SHA-1"), &digest);
        }
    }
    Ok(())
}

/// The AppDir of the layout at `dir` (with libmpv where the app plays with it), made into `out` by appimagetool;
/// with the app's update information, `out`'s `.zsync` beside it (returned).
#[allow(clippy::too_many_arguments)]
fn make_appimage(
    app: &App,
    tree: &Path,
    libmpv: Option<&Path>,
    shipped: &[Layout],
    update_information: Option<&str>,
    dir: &Path,
    arch: &str,
    out: &Path,
) -> Result<Option<PathBuf>, String> {
    let host_arch = std::env::consts::ARCH;
    let cache = super::cache_dir().join("appimage");
    let tool = super::download_pinned(
        &format!(
            "https://github.com/AppImage/appimagetool/releases/download/{APPIMAGETOOL}/appimagetool-{host_arch}.AppImage"
        ),
        pinned(&APPIMAGETOOL_SHA256, host_arch)?,
        &cache,
        &format!("appimagetool-{APPIMAGETOOL}-{host_arch}.AppImage"),
    )?;
    write_file(&tool, &std::fs::read(&tool).map_err(|e| e.to_string())?, 0o755)?;
    let runtime = super::download_pinned(
        &format!("https://github.com/AppImage/type2-runtime/releases/download/{RUNTIME}/runtime-{arch}"),
        pinned(&RUNTIME_SHA256, arch)?,
        &cache,
        &format!("runtime-{RUNTIME}-{arch}"),
    )?;
    let _ = std::fs::remove_dir_all(dir);
    copy_tree_links(tree, &dir.join("usr"))?;
    if let Some(libmpv) = libmpv {
        libraries::ship_with(libmpv, &dir.join("usr/lib").join(&app.package).join(MPV_FOLDER))?;
    }
    // (AppStream's older name, `.appdata.xml`, which AppImage tools still look for)
    symlink(
        &format!("{}.metainfo.xml", app.id),
        &dir.join("usr/share/metainfo").join(format!("{}.appdata.xml", app.id)),
    )?;
    let launcher = if shipped.is_empty() {
        format!(
            "#!/bin/sh\n# {name}: the program in the AppImage, run with what it was given.\n\
             HERE=\"$(dirname \"$(readlink -f \"$0\")\")\"\nexec \"$HERE/usr/lib/{package}/{bin}\" \"$@\"\n",
            name = app.name,
            package = app.package,
            bin = app.bin
        )
    } else {
        let lib = format!("usr/lib/{}", app.package);
        prebuilt::linux_launcher(
            &app.name,
            &app.id,
            &format!("{lib}/{}", prebuilt::FOLDER),
            &format!("{lib}/{}", app.bin),
            shipped,
        )
    };
    write_file(&dir.join("AppRun"), launcher.as_bytes(), 0o755)?;
    write_file(&dir.join(format!("{}.desktop", app.id)), desktop_entry(app, &app.bin).as_bytes(), 0o644)?;
    let icon = app.largest_icon().ok_or("no icon")?;
    copy(&icon.path, &dir.join(format!("{}.png", app.id)))?;
    symlink(&format!("{}.png", app.id), &dir.join(".DirIcon"))?;
    // (absolute: appimagetool runs in the AppImage's folder, where it writes the .zsync)
    let absolute = |p: &Path| std::path::absolute(p).map_err(|e| format!("{}: {e}", p.display()));
    let (dir, out, runtime) = (absolute(dir)?, absolute(out)?, absolute(&runtime)?);
    let folder = out.parent().ok_or("the AppImage has no folder")?;
    let zsync = folder.join(format!("{}.zsync", out.file_name().and_then(|n| n.to_str()).unwrap_or_default()));
    let _ = std::fs::remove_file(&out);
    // (an earlier build's, which a release would ship beside an AppImage it isn't of)
    let _ = std::fs::remove_file(&zsync);
    let mut command = Command::new(&tool);
    command
        .current_dir(folder)
        .env("APPIMAGE_EXTRACT_AND_RUN", "1")
        .env("ARCH", arch)
        // (its own extracted copy in a folder of its own, not the current one's)
        .env("TMPDIR", dir.parent().unwrap_or(dir.as_path()))
        // (the AppStream metadata was validated already (`validate`: its errors fail, its warnings shown);
        // appimagetool's own check would fail on a warning too, an app without a homepage, say)
        .arg("--no-appstream")
        .arg("--runtime-file")
        .arg(&runtime);
    // (appimagetool embeds it and runs zsyncmake, which its AppImage ships and puts on its PATH, in its current
    // folder: `<AppImage>.zsync` there, its URL the AppImage's name, beside it)
    if let Some(info) = update_information {
        command.arg("--updateinformation").arg(info);
    }
    run_checked(command.arg(&dir).arg(&out))?;
    let embedded = embedded_update_information(&out)?;
    let wanted = update_information.unwrap_or_default();
    if embedded != wanted {
        return Err(format!(
            "{}: its update information (.upd_info) is {embedded:?}, not the manifest's {wanted:?}",
            out.display()
        ));
    }
    let Some(info) = update_information else { return Ok(None) };
    if std::fs::metadata(&zsync).map(|m| m.len()).unwrap_or(0) == 0 {
        return Err(format!(
            "{}: appimagetool made no .zsync of the AppImage (its zsyncmake), which its update information \
             {info:?} needs",
            zsync.display()
        ));
    }
    check_zsync(&out, &zsync, false)?;
    println!("package: the AppImage's update information: {info}; its .zsync: {}", zsync.display());
    Ok(Some(zsync))
}

/// The prebuilt package that has libmpv (kompoz-mpv's system library loaded as `libmpv.so.2`: its `shipped`), where
/// the app links it.
fn mpv_package(linked: &crate::linked::Linked) -> Option<String> {
    linked
        .system_libraries("linux")
        .into_iter()
        .find(|(s, _)| s.files.iter().any(|f| f == LIBMPV))
        .and_then(|(s, _)| s.shipped.clone())
}

/// The libmpv package an app ships: kompoz-mpv's (`kompoz_mpv`), else none; where its manifest's
/// `mpv.codecs_left_out` names codecs, the build without them in its place (prebuilt.rs: refused where
/// that set isn't offered).
fn chosen_mpv_package(kompoz_mpv: Option<String>, left_out: &[String]) -> Result<Option<String>, String> {
    if left_out.is_empty() {
        return Ok(kompoz_mpv);
    }
    let build = prebuilt::libmpv_package(left_out)?;
    Ok(Some(match kompoz_mpv {
        Some(name) if name != prebuilt::LIBMPV_PACKAGE => name,
        _ => build,
    }))
}

/// Where the AppImage's and the Flatpak's libmpv comes from.
#[derive(Debug, Clone, Copy, PartialEq)]
enum MpvSource {
    /// None shipped (the app doesn't play with libmpv, or neither is made).
    Nothing,
    /// The store's package (`chosen_mpv_package`'s), shipped as the other prebuilt packages are.
    Store,
    /// The system's libmpv.so.2, with what it needs (libraries.rs' `ship_with`).
    System,
}

/// The AppImage's and Flatpak's libmpv (`needs_mpv`: the app plays with it; `bundles`: either is made): the store's
/// package where installed, else the system's — but for a build without codecs (`left_out`), whose package must
/// be installed: the system's libmpv may have them.
fn mpv_source(
    needs_mpv: bool,
    bundles: bool,
    in_store: bool,
    package: Option<&str>,
    left_out: &[String],
    target: &str,
) -> Result<MpvSource, String> {
    Ok(match (needs_mpv, in_store, bundles) {
        (false, _, _) => MpvSource::Nothing,
        (true, true, _) => MpvSource::Store,
        (true, false, false) => MpvSource::Nothing,
        (true, false, true) if left_out.is_empty() => MpvSource::System,
        (true, false, true) => {
            let name = package.unwrap_or(prebuilt::LIBMPV_PACKAGE);
            return Err(format!(
                "[package.metadata.kompoz] mpv.codecs_left_out = [{codecs}]: the AppImage and the Flatpak ship \
                 {name}, libmpv built without those codecs, which isn't installed for {target}: `kompoz packages \
                 install {name} --target {target}` (the system's libmpv, which may have {codecs}, isn't shipped \
                 in its place); or --no-appimage --no-flatpak",
                codecs = left_out.join(", ")
            ));
        }
    })
}

/// The prebuilt packages shipped with the app (module docs): those of its KompozR libraries installed in the store
/// for `target` (libmpv only where it plays with it: `mpv`, the build of the manifest's `left_out`), the missing
/// said; and libmpv to ship from the system, none where the store's is shipped.
fn prebuilt_packages(
    linked: &crate::linked::Linked,
    needs: &Needs,
    target: &str,
    libmpv: Option<PathBuf>,
    mpv: Option<&str>,
    left_out: &[String],
) -> Result<(Vec<(String, PathBuf)>, Option<PathBuf>), String> {
    let mut names = prebuilt::needed_by_app(linked, target, left_out)?;
    if needs.mpv
        && let Some(mpv) = mpv
        && !left_out.is_empty()
        && !names.iter().any(|n| n == mpv)
    {
        names.push(mpv.to_string());
    }
    let (mut found, missing) = prebuilt::linux_packages(&names, target);
    let wanted = |n: &String| needs.mpv || mpv != Some(n.as_str());
    found.retain(|(n, _)| wanted(n));
    for name in missing.iter().filter(|n| wanted(n)) {
        println!(
            "package: the prebuilt package {name} isn't installed for {target} (`kompoz packages install {name} \
             --target {target}`): not shipped, the app uses the system's"
        );
    }
    if !found.is_empty() {
        let names: Vec<&str> = found.iter().map(|(n, _)| n.as_str()).collect();
        println!(
            "package: prebuilt packages shipped in the .tar.gz, the AppImage and the Flatpak: {}",
            names.join(", ")
        );
    }
    let libmpv = if found.iter().any(|(n, _)| Some(n.as_str()) == mpv) { None } else { libmpv };
    Ok((found, libmpv))
}

/// The prebuilt `packages` put into the layout at `tree` (module docs): each package's folder beside the program,
/// its licenses with the app's, and `bin/<program>` a launcher running the program with them.
pub(crate) fn ship_packages(app: &App, packages: &[(String, PathBuf)], tree: &Path) -> Result<(), String> {
    let lib = tree.join("lib").join(&app.package);
    let mut layout = Vec::new();
    for (name, dir) in packages {
        let into = lib.join(prebuilt::FOLDER).join(name);
        let _ = std::fs::remove_dir_all(&into);
        copy_tree_links(dir, &into)?;
        // (the store's own record of where it was installed from isn't the package's)
        let _ = std::fs::remove_file(into.join(crate::repository::INSTALLED_FILE));
        let texts = dir.join("share/licenses").join(name);
        if texts.is_dir() {
            copy_tree_links(&texts, &tree.join("share/licenses").join(&app.package).join(prebuilt::FOLDER).join(name))?;
        }
        layout.push(Layout::of(name, dir));
    }
    let bin = tree.join("bin").join(&app.bin);
    let _ = std::fs::remove_file(&bin);
    let up = format!("../lib/{}", app.package);
    let text = prebuilt::linux_launcher(
        &app.name,
        &app.id,
        &format!("{up}/{}", prebuilt::FOLDER),
        &format!("{up}/{}", app.bin),
        &layout,
    );
    write_file(&bin, text.as_bytes(), 0o755)
}

/// flatpak-builder as it can be run here: the system's, or Flathub's app.
fn builder() -> Option<Vec<String>> {
    if on_path("flatpak-builder").is_some() {
        return Some(vec!["flatpak-builder".into()]);
    }
    let installed = Command::new("flatpak").args(["info", "org.flatpak.Builder"]).output().ok()?;
    installed.status.success().then(|| ["flatpak", "run", "org.flatpak.Builder"].map(String::from).to_vec())
}

fn command_of(parts: &[String]) -> Command {
    let mut command = Command::new(&parts[0]);
    command.args(&parts[1..]);
    command
}

/// What the app's packages ask of the system (system.rs): each by the KompozR library of its build that needs it
/// (stage 20: an app without the library asks for none of it). libmpv as the manifest says, else where the app has
/// the mpv library and its program loads libmpv; polkit where it has the authentication library and the manifest's
/// prompt text (the action installed with it); GStreamer with media; WPE WebKit with the WebView; the Flatpak's
/// permissions ([`sandbox`]).
fn needs(app: &App, linked: &crate::linked::Linked, program: &Path) -> Result<Needs, String> {
    if app.authentication.is_some() && !linked.has_library("authentication") {
        println!(
            "package: [package.metadata.kompoz] authentication is set, but the app hasn't the authentication library: \
             its polkit action is installed, polkit isn't asked for"
        );
    }
    let helpers = !app.kompoz.linux_privileged_helpers.is_empty();
    if helpers && !linked.has_library("privileged") {
        println!(
            "package: [package.metadata.kompoz.linux] privileged_helpers are named, but the app hasn't the privileged \
             library (kompoz-privileged): the helpers and their polkit actions are installed, pkexec isn't asked for"
        );
    }
    Ok(Needs {
        mpv: match app.mpv {
            Some(said) => said,
            None => linked.has_library("mpv") && libraries::uses_mpv(None, program)?,
        },
        polkit: app.authentication.is_some() && linked.has_library("authentication"),
        pkexec: helpers && linked.has_library("privileged"),
        glibc: libraries::glibc_needed(program)?,
        gstreamer: linked.has_library("media"),
        wpe: linked.has_library("webview"),
        sandbox: sandbox(app, &linked.libraries()),
    })
}

/// The Flatpak's permissions the app's KompozR libraries need beyond a window's, the GPU's and the network's (what
/// docs/limits.md says each needs in a Flatpak): the tray's StatusNotifierWatcher and notification server; the
/// secret store's Secret Service; the media controls' MPRIS name (`org.mpris.MediaPlayer2.<id>`); feedbackd for
/// haptics; every device for the camera (V4L2's); (stage 21) the sound server for the audio library's output and
/// devices (kompoz-audio: PulseAudio's protocol, PipeWire's pulse server too; the media library's players and
/// libmpv's output play through it); UDisks2 on the system bus and the folders it mounts disks in for the storage
/// volumes; the file manager's name for the file manager service (`org.freedesktop.FileManager1`) and each of
/// `linux.dbus_services`' names outside the app id's (a Flatpak owns its id's own). The notifications', open with's,
/// wallpaper's, wake lock's and icon theme's go through the portals (nothing to ask); the privileged library and the
/// terminal have none in a sandbox (nothing in it runs as root; the host's terminals aren't seen), nor does a
/// grant give the trash, the recent files and the thumbnails the desktop's own (they keep the sandbox's: limits).
pub(crate) fn sandbox(app: &App, libraries: &std::collections::BTreeSet<&str>) -> Vec<String> {
    let mut args = Vec::new();
    let mut add = |library: &str, these: &[&str]| {
        if libraries.contains(library) {
            for a in these {
                if !args.iter().any(|had| had == a) {
                    args.push(a.to_string());
                }
            }
        }
    };
    add("tray", &["--talk-name=org.kde.StatusNotifierWatcher", "--talk-name=org.freedesktop.Notifications"]);
    add("secrets", &["--talk-name=org.freedesktop.secrets"]);
    add("haptics", &["--talk-name=org.sigxcpu.Feedback"]);
    add("camera", &["--device=all"]);
    add("audio", &["--socket=pulseaudio"]);
    add("media", &["--socket=pulseaudio"]);
    add("mpv", &["--socket=pulseaudio"]);
    add(
        "storage-volumes",
        &["--system-talk-name=org.freedesktop.UDisks2", "--filesystem=/run/media", "--filesystem=/media"],
    );
    add("file-manager-service", &["--own-name=org.freedesktop.FileManager1"]);
    let (_, others) = flatpak_services(app);
    for name in others {
        let own = format!("--own-name={name}");
        if !args.contains(&own) {
            args.push(own);
        }
    }
    if libraries.contains("media-control") {
        // (kompoz-media-control's default name: the id's elements made legal, as its `sanitize_mpris_suffix`)
        let id: Vec<String> = app
            .id
            .split('.')
            .map(|e| e.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).collect())
            .collect();
        args.push(format!("--own-name=org.mpris.MediaPlayer2.{}", id.join(".")));
    }
    args
}

/// The Flatpak manifest: the layout (a `dir` source) installed into /app on the runtime, with the libraries' own
/// permissions (`sandbox`).
pub(crate) fn flatpak_manifest(app: &App, tree: &str, sandbox: &[String]) -> String {
    let mut finish: Vec<&str> =
        vec!["--share=ipc", "--socket=wayland", "--socket=fallback-x11", "--device=dri", "--share=network"];
    finish.extend(sandbox.iter().map(String::as_str));
    let quoted = |items: &[&str]| items.iter().map(|s| format!("\"{s}\"")).collect::<Vec<_>>().join(", ");
    let json = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
    format!(
        "{{\n  \"id\": \"{id}\",\n  \"runtime\": \"org.freedesktop.Platform\",\n  \"runtime-version\": \
         \"{FLATPAK_RUNTIME_VERSION}\",\n  \"sdk\": \"org.freedesktop.Sdk\",\n  \"command\": \"{bin}\",\n  \
         \"finish-args\": [{finish}],\n  \"modules\": [\n    {{\n      \"name\": \"{package}\",\n      \
         \"buildsystem\": \"simple\",\n      \"build-commands\": [\"cp -a bin lib share /app/\"],\n      \
         \"sources\": [{{ \"type\": \"dir\", \"path\": \"{tree}\" }}]\n    }}\n  ]\n}}\n",
        id = app.id,
        bin = json(&app.bin),
        finish = quoted(&finish),
        package = json(&app.package),
        tree = json(tree),
    )
}

/// The Flatpak built from the layout at `tree` and exported as `out`; its manifest and build folder.
fn make_flatpak(
    app: &App,
    sandbox: &[String],
    builder: &[String],
    tree: &Path,
    dir: &Path,
    arch: &str,
    out: &Path,
) -> Result<(PathBuf, PathBuf), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let manifest = dir.join(format!("{}.json", app.id));
    write_file(&manifest, flatpak_manifest(app, &tree.to_string_lossy(), sandbox).as_bytes(), 0o644)?;
    let (build, repo) = (dir.join("build"), dir.join("repo"));
    let flatpak_arch = if arch == "aarch64" { "aarch64" } else { "x86_64" };
    run_checked(
        command_of(builder)
            .current_dir(dir)
            .args(["--user", "--install-deps-from=flathub", "--force-clean", "--disable-rofiles-fuse"])
            .arg(format!("--arch={flatpak_arch}"))
            .arg(format!("--state-dir={}", dir.join(".flatpak-builder").display()))
            .arg(format!("--repo={}", repo.display()))
            .arg(&build)
            .arg(&manifest),
    )?;
    let _ = std::fs::remove_file(out);
    run_checked(
        Command::new("flatpak")
            .args(["build-bundle", &format!("--arch={flatpak_arch}")])
            .arg(&repo)
            .arg(out)
            .arg(&app.id),
    )?;
    Ok((manifest, build))
}

/// The built Flatpak's program run in its sandbox (`flatpak-builder --run`: the build's /app on the runtime, its
/// GL extension's Mesa) by the check's script.
fn check_flatpak(app: &App, builder: &[String], manifest: &Path, build: &Path, dir: &Path) -> Result<(), String> {
    let mut command = command_of(builder);
    // (the sandbox's environment its own: what the program reads given through `env` in it)
    command.arg("--run").arg(build).arg(manifest).args(["env", "KOMPOZ_HEADLESS=1"]);
    // (Mesa's lavapipe from the runtime's GL extension, mounted at /usr/lib/<triple>/GL/default: as the other checks)
    let arch = std::env::consts::ARCH;
    command.arg(format!("VK_DRIVER_FILES=/usr/lib/{arch}-linux-gnu/GL/default/lib/vulkan/icd.d/lvp_icd.{arch}.json"));
    // (the shot into /app, the build's own folder and the one the sandbox may write: build/files/ outside; taken
    // out again after, so it isn't in a later export)
    command.arg(format!("KOMPOZ_SCRIPT={}", super::CHECK_SCRIPT.replace("check.png", "/app/kompoz-check.png")));
    // (its status said by a shell after it: Flathub's flatpak-builder passes none on)
    command.args(["sh", "-c", &format!("{}; echo {}$?", app.bin, super::EXIT_MARKER)]);
    let shot = build.join("files/kompoz-check.png");
    let result = super::run_by_script_shot(command, &[], dir, &shot, true);
    let _ = std::fs::rename(&shot, dir.join("check.png"));
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::package::desktop::tests::sample_app;

    /// The tar's list: its files and links (not folders, not its README), relative to the prefix, the list itself
    /// among them; an earlier list in the tree isn't listed twice.
    #[test]
    fn the_tar_lists_what_it_installs() {
        let place = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/tmp")
            .join(format!("kompoz-installed-files-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&place);
        write_file(&place.join("lib/showcase/showcase"), b"program", 0o755).unwrap();
        write_file(&place.join("lib/showcase/data/a.txt"), b"a", 0o644).unwrap();
        write_file(&place.join("share/applications/dev.kompozr.showcase.desktop"), b"", 0o644).unwrap();
        write_file(&place.join("README.txt"), b"readme", 0o644).unwrap();
        std::fs::create_dir_all(place.join("share/empty")).unwrap();
        let listed = [
            "bin/showcase",
            "lib/showcase/data/a.txt",
            "lib/showcase/kompoz-installed-files.txt",
            "lib/showcase/showcase",
            "share/applications/dev.kompozr.showcase.desktop",
        ];
        let want: String = listed.iter().map(|p| format!("{p}\n")).collect();
        #[cfg(unix)]
        {
            symlink("../lib/showcase/showcase", &place.join("bin/showcase")).unwrap();
            assert_eq!(installed_files(&place, "showcase").unwrap(), want);
            write_file(&place.join("lib/showcase").join(INSTALLED_FILES), want.as_bytes(), 0o644).unwrap();
            assert_eq!(installed_files(&place, "showcase").unwrap(), want);
        }
        #[cfg(not(unix))]
        assert_eq!(installed_files(&place, "showcase").unwrap(), want.replacen("bin/showcase\n", "", 1));
        let _ = std::fs::remove_dir_all(&place);
    }

    #[test]
    fn the_manifest_installs_the_layout() {
        let text = flatpak_manifest(&sample_app(), "/w/tree", &[]);
        let manifest = kompoz_api_index::json::parse(&text).expect("JSON");
        assert_eq!(manifest.get("id").as_str(), Some("dev.kompozr.showcase"));
        assert_eq!(manifest.get("runtime-version").as_str(), Some(FLATPAK_RUNTIME_VERSION));
        assert_eq!(manifest.get("command").as_str(), Some("showcase"));
        assert!(manifest.get("finish-args").strings().contains(&"--device=dri".to_string()));
        // (a core app's Flatpak talks to no service; each library adds its own)
        assert!(!text.contains("--talk-name") && !text.contains("--own-name"), "{text}");
        let app = sample_app();
        assert!(sandbox(&app, &["core", "material3", "notifications"].into()).is_empty());
        let all = sandbox(&app, &["camera", "core", "haptics", "media-control", "secrets", "tray"].into());
        assert_eq!(
            all,
            [
                "--talk-name=org.kde.StatusNotifierWatcher",
                "--talk-name=org.freedesktop.Notifications",
                "--talk-name=org.freedesktop.secrets",
                "--talk-name=org.sigxcpu.Feedback",
                "--device=all",
                "--own-name=org.mpris.MediaPlayer2.dev.kompozr.showcase",
            ]
        );
        let text = flatpak_manifest(&app, "/w/tree", &all);
        let manifest = kompoz_api_index::json::parse(&text).expect("JSON");
        assert!(manifest.get("finish-args").strings().ends_with(&all));
        let module = &manifest.get("modules").as_array()[0];
        assert_eq!(module.get("sources").as_array()[0].get("path").as_str(), Some("/w/tree"));
    }

    #[test]
    fn the_libmpv_shipped_is_the_build_the_manifest_chooses() {
        let hevc_vvc = vec!["hevc".to_string(), "vvc".into()];
        let kompoz_mpv = || Some("libmpv".to_string());
        // The package: kompoz-mpv's, else the build without the codecs (an offered set only).
        assert_eq!(chosen_mpv_package(kompoz_mpv(), &[]).unwrap().as_deref(), Some("libmpv"));
        assert_eq!(chosen_mpv_package(None, &[]).unwrap(), None);
        assert_eq!(chosen_mpv_package(kompoz_mpv(), &hevc_vvc).unwrap().as_deref(), Some("libmpv-no-hevc-vvc"));
        assert_eq!(chosen_mpv_package(None, &hevc_vvc).unwrap().as_deref(), Some("libmpv-no-hevc-vvc"));
        assert!(chosen_mpv_package(kompoz_mpv(), &["av1".to_string()]).is_err());
        // Where it comes from: the store's package where installed, else the system's — but never the system's in
        // place of a build without codecs.
        let t = "x86_64-unknown-linux-gnu";
        let source = |needs, bundles, in_store, left_out: &[String]| {
            mpv_source(needs, bundles, in_store, Some("libmpv-no-hevc-vvc"), left_out, t)
        };
        assert_eq!(source(false, true, false, &hevc_vvc), Ok(MpvSource::Nothing));
        assert_eq!(source(true, true, true, &[]), Ok(MpvSource::Store));
        assert_eq!(source(true, true, true, &hevc_vvc), Ok(MpvSource::Store));
        assert_eq!(source(true, true, false, &[]), Ok(MpvSource::System));
        assert_eq!(source(true, false, false, &hevc_vvc), Ok(MpvSource::Nothing));
        let e = source(true, true, false, &hevc_vvc).unwrap_err();
        assert!(e.contains("`kompoz packages install libmpv-no-hevc-vvc --target x86_64-unknown-linux-gnu`"), "{e}");
        assert!(e.contains("the system's libmpv, which may have hevc, vvc, isn't shipped"), "{e}");
    }

    #[test]
    fn the_readme_says_how_to_install() {
        let text = readme(&sample_app(), "top", false, &[]);
        assert!(text.contains("cp -r bin lib share ~/.local/"));
        assert!(text.contains("./bin/showcase"));
        assert!(!text.contains("polkit") && !text.contains("libmpv"));
        assert!(readme(&sample_app(), "top", true, &[]).contains("libmpv2"));
        let shipped = [Layout { name: "libmpv".into(), lib: true, plugins: false, scanner: false }];
        let text = readme(&sample_app(), "top", true, &shipped);
        assert!(!text.contains("libmpv2") && text.contains("ships prebuilt libraries"), "{text}");
        // (a build without codecs is libmpv shipped too)
        let shipped = [Layout { name: "libmpv-no-hevc-vvc".into(), lib: true, plugins: false, scanner: false }];
        let text = readme(&sample_app(), "top", true, &shipped);
        assert!(!text.contains("libmpv2") && text.contains("(libmpv-no-hevc-vvc)"), "{text}");
    }

    /// The store's packages put into the layout: beside the program, their licenses with the app's, the program
    /// run by a launcher at bin/ that has them.
    #[cfg(unix)]
    #[test]
    fn the_prebuilt_packages_are_shipped_beside_the_program() {
        let app = sample_app();
        let root = std::env::temp_dir().join(format!("kompoz-ship-packages-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = root.join("store/gstreamer-core");
        write_file(&store.join("lib/libgstreamer-1.0.so.0.2810.0"), b"elf", 0o644).unwrap();
        symlink("libgstreamer-1.0.so.0.2810.0", &store.join("lib/libgstreamer-1.0.so.0")).unwrap();
        write_file(&store.join("lib/gstreamer-1.0/libgstcoreelements.so"), b"elf", 0o644).unwrap();
        write_file(&store.join("libexec/gstreamer-1.0/gst-plugin-scanner"), b"elf", 0o755).unwrap();
        write_file(&store.join("share/licenses/gstreamer-core/COPYING"), b"LGPL", 0o644).unwrap();
        write_file(&store.join(crate::repository::INSTALLED_FILE), b"{}", 0o644).unwrap();
        let tree = root.join("tree");
        write_file(&tree.join("lib").join(&app.package).join(&app.bin), b"program", 0o755).unwrap();
        symlink(&format!("../lib/{}/{}", app.package, app.bin), &tree.join("bin").join(&app.bin)).unwrap();
        ship_packages(&app, &[("gstreamer-core".to_string(), store.clone())], &tree).unwrap();
        let shipped = tree.join("lib").join(&app.package).join("packages/gstreamer-core");
        assert!(std::fs::symlink_metadata(shipped.join("lib/libgstreamer-1.0.so.0")).unwrap().file_type().is_symlink());
        assert!(shipped.join("lib/gstreamer-1.0/libgstcoreelements.so").is_file());
        assert!(shipped.join("libexec/gstreamer-1.0/gst-plugin-scanner").is_file());
        assert!(!shipped.join(crate::repository::INSTALLED_FILE).exists());
        let licenses = tree.join("share/licenses").join(&app.package).join("packages/gstreamer-core/COPYING");
        assert_eq!(std::fs::read_to_string(licenses).unwrap(), "LGPL");
        let bin = tree.join("bin").join(&app.bin);
        assert!(!std::fs::symlink_metadata(&bin).unwrap().file_type().is_symlink());
        let launcher = std::fs::read_to_string(&bin).unwrap();
        assert!(launcher.contains(&format!("p=\"$here/../lib/{}/packages\"", app.package)), "{launcher}");
        assert!(launcher.contains("GST_PLUGIN_SCANNER_1_0") && launcher.contains("$p/gstreamer-core/lib"));
        assert!(launcher.ends_with(&format!("exec \"$here/../lib/{}/{}\" \"$@\"\n", app.package, app.bin)));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_update_information_finds_this_appimages_zsync() {
        let zsync = "raf-1.2.0-linux-x86_64.AppImage.zsync";
        let hint = "raf-*-linux-x86_64.AppImage.zsync";
        for info in [
            "gh-releases-zsync|kasimtmc|Raf|latest|raf-*-linux-x86_64.AppImage.zsync",
            "gh-releases-zsync|kasimtmc|Raf|latest|raf-?.?.?-linux-*.AppImage.zsync",
            "gh-releases-zsync|kasimtmc|Raf|v1.2.0|raf-1.2.0-linux-x86_64.AppImage.zsync",
            "pling-v1-zsync|1234|raf-*.zsync",
            // (a URL: the publisher's to serve)
            "zsync|https://example.com/raf/latest.zsync",
        ] {
            assert_eq!(finds_zsync(info, zsync, hint), Ok(()), "{info}");
        }
        for info in [
            "gh-releases-zsync|kasimtmc|Raf|latest|raf-*-linux-aarch64.AppImage.zsync",
            "gh-releases-zsync|kasimtmc|Raf|latest|sergi-*-linux-x86_64.AppImage.zsync",
            "gh-releases-zsync|kasimtmc|Raf|latest|raf-*-linux-x86_64.AppImage",
            "pling-v1-zsync|1234|raf-?-linux-x86_64.AppImage.zsync",
        ] {
            let e = finds_zsync(info, zsync, hint).unwrap_err();
            assert!(e.contains("doesn't match this AppImage's .zsync") && e.ends_with(&format!("{hint:?})")), "{e}");
        }
        assert!(matches_pattern(b"*", b"") && matches_pattern(b"a*b*c", b"aXbYc") && !matches_pattern(b"a*b", b"ab_"));
    }

    /// An ELF64 file of the sections given (a null one first, the names' last), as an AppImage's runtime has them.
    fn elf_with(sections: &[(&str, &[u8])]) -> Vec<u8> {
        let mut names = vec![0u8];
        let mut name_at = Vec::new();
        for (name, _) in sections.iter().map(|(n, d)| (*n, *d)).chain([(".shstrtab", &[][..])]) {
            name_at.push(names.len());
            names.extend(name.as_bytes());
            names.push(0);
        }
        let mut bytes = vec![0u8; 64];
        bytes[..6].copy_from_slice(b"\x7fELF\x02\x01");
        let mut placed = Vec::new();
        for (_, data) in sections {
            placed.push((bytes.len(), data.len()));
            bytes.extend(*data);
        }
        placed.push((bytes.len(), names.len()));
        bytes.extend(&names);
        let shoff = bytes.len();
        bytes.extend([0u8; 64]);
        for (i, (offset, size)) in placed.iter().enumerate() {
            let mut h = [0u8; 64];
            h[..4].copy_from_slice(&(name_at[i] as u32).to_le_bytes());
            h[0x18..0x20].copy_from_slice(&(*offset as u64).to_le_bytes());
            h[0x20..0x28].copy_from_slice(&(*size as u64).to_le_bytes());
            bytes.extend(h);
        }
        bytes[0x28..0x30].copy_from_slice(&(shoff as u64).to_le_bytes());
        bytes[0x3a..0x3c].copy_from_slice(&64u16.to_le_bytes());
        bytes[0x3c..0x3e].copy_from_slice(&(placed.len() as u16 + 1).to_le_bytes());
        bytes[0x3e..0x40].copy_from_slice(&(placed.len() as u16).to_le_bytes());
        bytes
    }

    #[test]
    fn an_appimages_update_information_and_zsync_are_read_back() {
        let dir = std::env::temp_dir().join(format!("kompoz-upd-info-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let info = b"gh-releases-zsync|kasimtmc|Raf|latest|raf-*-linux-x86_64.AppImage.zsync";
        let mut section = info.to_vec();
        section.resize(1024, 0);
        let appimage = dir.join("raf-1.2.0-linux-x86_64.AppImage");
        let mut bytes = elf_with(&[(".text", b"runtime"), (".upd_info", &section), (".digest_md5", &[0; 16])]);
        bytes.extend(b"the image after the runtime");
        std::fs::write(&appimage, &bytes).unwrap();
        assert_eq!(embedded_update_information(&appimage).unwrap().as_bytes(), info);
        assert_eq!(elf_section(&appimage, ".sha256_sig").unwrap(), None);
        std::fs::write(appimage.with_extension("none"), elf_with(&[(".upd_info", &[0; 1024])])).unwrap();
        assert_eq!(embedded_update_information(&appimage.with_extension("none")).unwrap(), "");
        std::fs::write(dir.join("text"), "not an AppImage").unwrap();
        assert!(embedded_update_information(&dir.join("text")).is_err());
        std::fs::write(dir.join("other"), elf_with(&[(".text", b"x")])).unwrap();
        assert!(embedded_update_information(&dir.join("other")).unwrap_err().contains("no .upd_info section"));

        // Its .zsync: zsyncmake's header, then the checksums.
        let sha1: String = crate::android::crypto::sha1(&bytes).iter().map(|b| format!("{b:02x}")).collect();
        let zsync = dir.join("raf-1.2.0-linux-x86_64.AppImage.zsync");
        let header = |name: &str, length: usize, sha1: &str| {
            format!(
                "zsync: 0.6.2\nFilename: {name}\nMTime: Tue, 29 Dec 2026 00:49:01 +0000\nBlocksize: 2048\n\
                 Length: {length}\nHash-Lengths: 2,2,5\nURL: {name}\nSHA-1: {sha1}\n\n\x01\x02"
            )
        };
        let name = "raf-1.2.0-linux-x86_64.AppImage";
        std::fs::write(&zsync, header(name, bytes.len(), &sha1)).unwrap();
        assert_eq!(check_zsync(&appimage, &zsync, true), Ok(()));
        for (wrong, what) in [
            (header("raf-1.1.0-linux-x86_64.AppImage", bytes.len(), &sha1), "its Filename"),
            (header(name, bytes.len() + 1, &sha1), "its Length"),
            (header(name, bytes.len(), &"0".repeat(40)), "its SHA-1"),
            (String::new(), "no zsync header"),
            ("Filename: x\n\n".into(), "not a zsync file"),
        ] {
            std::fs::write(&zsync, wrong).unwrap();
            let e = check_zsync(&appimage, &zsync, true).unwrap_err();
            assert!(e.contains(what), "{e}");
        }
        // (its SHA-1 only with --check: the rest every time)
        std::fs::write(&zsync, header(name, bytes.len(), &"0".repeat(40))).unwrap();
        assert_eq!(check_zsync(&appimage, &zsync, false), Ok(()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An AppImage made for real with update information: the cached appimagetool and runtime (a test downloads
    /// nothing: not run where `kompoz package linux` hasn't cached them), an AppDir of a program that is a script.
    #[test]
    fn an_appimage_is_made_with_its_update_information_and_zsync() {
        let host = std::env::consts::ARCH;
        let cache = crate::package::cache_dir().join("appimage");
        let cached = [format!("appimagetool-{APPIMAGETOOL}-{host}.AppImage"), format!("runtime-{RUNTIME}-{host}")];
        if !cached.iter().all(|f| cache.join(f).is_file()) || !cfg!(target_os = "linux") {
            eprintln!(
                "appimagetool {APPIMAGETOOL} and runtime {RUNTIME} aren't cached in {}: not run",
                cache.display()
            );
            return;
        }
        // (in the target directory: appimagetool extracts itself beside the AppDir, and /tmp may be memory)
        let place = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/tmp")
            .join(format!("kompoz-appimage-update-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&place);
        let tree = place.join("tree");
        let mut app = sample_app();
        let picture = kompoz_api_index::png::Picture { width: 64, height: 64, rgba: vec![255; 64 * 64 * 4] };
        std::fs::create_dir_all(&tree).unwrap();
        std::fs::write(place.join("icon-64.png"), kompoz_api_index::png::encode(&picture)).unwrap();
        app.icons = vec![crate::package::app::Icon { size: 64, path: place.join("icon-64.png") }];
        write_file(&tree.join("lib/showcase/showcase"), b"#!/bin/sh\necho showcase\n", 0o755).unwrap();
        write_file(&tree.join("share/metainfo/dev.kompozr.showcase.metainfo.xml"), b"<component/>", 0o644).unwrap();
        let info = format!("gh-releases-zsync|kasimtmc|KompozR|latest|showcase-*-linux-{host}.AppImage.zsync");
        let out = place.join("out/showcase-0.1.0-linux-x86_64.AppImage".replace("x86_64", host));
        std::fs::create_dir_all(out.parent().unwrap()).unwrap();
        let appdir = place.join("AppDir");
        let zsync = make_appimage(&app, &tree, None, &[], Some(info.as_str()), &appdir, host, &out).unwrap().unwrap();
        assert_eq!(zsync, out.with_extension("AppImage.zsync"));
        assert_eq!(embedded_update_information(&out).unwrap(), info);
        check_zsync(&out, &zsync, true).unwrap();
        // (its URL the AppImage's name: beside it in the release)
        let bytes = std::fs::read(&zsync).unwrap();
        let header = String::from_utf8_lossy(&bytes[..bytes.windows(2).position(|w| w == b"\n\n").unwrap()]);
        let name = out.file_name().unwrap().to_string_lossy();
        assert!(header.lines().any(|l| l == format!("URL: {name}")), "{header}");
        // Without it: none embedded, and an earlier build's .zsync isn't left beside the AppImage.
        assert_eq!(make_appimage(&app, &tree, None, &[], None, &appdir, host, &out), Ok(None));
        assert_eq!(embedded_update_information(&out).unwrap(), "");
        assert!(!zsync.exists());
        let _ = std::fs::remove_dir_all(&place);
    }

    #[test]
    fn the_manual_page_says_what_the_program_is() {
        let mut app = sample_app();
        app.description = ".dotted \\ start\n\nSecond paragraph".into();
        let page = man_page(&app);
        assert!(page.starts_with(".TH \"SHOWCASE\" \"1\" \""), "{page}");
        assert!(page.contains("\n.SH NAME\nshowcase \\- Every KompozR component\n"));
        assert!(page.contains("\n.SH SYNOPSIS\n.B showcase\n.SH DESCRIPTION\n"));
        assert!(page.contains("\n.SH DESCRIPTION\n\\&.dotted \\e start\n.PP\nSecond paragraph\n"));
        assert!(page.ends_with("\n.SH SEE ALSO\nhttps://github.com/someone/KompozR\n"));
        app.opens = Opens::Files;
        app.mime_types = vec!["image/png".into()];
        let page = man_page(&app);
        assert!(page.contains("\n.B showcase\n[\\fIFILE\\fR]...\n") && page.contains("(image/png)"));
    }

    #[test]
    fn the_authentication_prompt_has_its_action() {
        let mut app = sample_app();
        app.id = "dev.kompozr.My_App".into();
        app.authentication = Some("Show <your> notes".into());
        let policy = polkit_file(&app, None).unwrap();
        assert!(policy.contains("<action id=\"dev.kompozr.my-app.authenticate\">"));
        assert!(policy.contains("<message>Show &lt;your&gt; notes</message>"));
        assert!(policy.contains("<allow_active>auth_self</allow_active>"));
        // (a folder changes nothing without helpers)
        assert_eq!(polkit_file(&app, Some("/usr/libexec/dev.kompozr.My_App")), Some(policy));
        assert!(readme(&app, "top", false, &[]).contains("polkit-1/actions/dev.kompozr.My_App.policy"));
        assert_eq!(polkit_file(&sample_app(), Some("/usr/libexec/dev.kompozr.showcase")), None);
    }

    /// An app of the manifest standard's table `kompoz` (JSON), as `kompoz package` reads it.
    fn app_with(kompoz: &str) -> App {
        let mut app = sample_app();
        app.kompoz =
            kompoz_api_index::manifest::App::read("showcase", &kompoz_api_index::json::parse(kompoz).unwrap()).unwrap();
        app
    }

    fn helpers_app() -> App {
        app_with(
            r#"{"linux":{"privileged_helpers":[{"name":"chown-helper","message":"Change a file's owner"},
                {"name":"mount2","message":"Mount","allow":"auth_self"}],
                "dbus_services":["org.freedesktop.FileManager1","dev.kompozr.showcase.Notes"]}}"#,
        )
    }

    /// (stage 21) One policy: the helpers' actions at the prefix (App::polkit_policy) and the prompt's.
    #[test]
    fn the_helpers_policy_names_their_programs_at_the_prefix() {
        let mut app = helpers_app();
        app.authentication = Some("Show your notes".into());
        let policy = polkit_file(&app, Some("/usr/libexec/dev.kompozr.showcase")).unwrap();
        let parsed = kompoz_api_index::xml::parse(&policy).unwrap();
        let actions: Vec<_> = parsed.elements().filter(|e| e.name == "action").collect();
        let ids: Vec<&str> = actions.iter().filter_map(|a| a.attribute("id")).collect();
        assert_eq!(
            ids,
            ["dev.kompozr.showcase.chown-helper", "dev.kompozr.showcase.mount2", "dev.kompozr.showcase.authenticate"]
        );
        let path = actions[0].elements().find(|e| e.name == "annotate").unwrap().text();
        assert_eq!(path, "/usr/libexec/dev.kompozr.showcase/chown-helper");
        assert_eq!(parsed.elements().find(|e| e.name == "vendor").unwrap().text(), "KompozR");
        let arch = polkit_file(&app, Some("/usr/lib/dev.kompozr.showcase")).unwrap();
        assert!(arch.contains(">/usr/lib/dev.kompozr.showcase/mount2</annotate>") && arch.contains(".authenticate"));
        // (the AppImage's and the Flatpak's tree: the prompt's alone)
        let alone = polkit_file(&app, None).unwrap();
        assert!(alone.contains(".authenticate") && !alone.contains("chown-helper"));
    }

    /// (stage 21) What a package at a prefix has that names it: the helpers in libexec/<id>/ (0755), their policy,
    /// a service file of each D-Bus name starting the program there.
    #[test]
    fn a_package_at_a_prefix_installs_helpers_policy_and_services() {
        let place = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/tmp")
            .join(format!("kompoz-prefixed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&place);
        let app = helpers_app();
        let programs = place.join("helpers");
        write_file(&programs.join("chown-helper"), b"elf 1", 0o700).unwrap();
        write_file(&programs.join("mount2"), b"#!/bin/sh\n", 0o600).unwrap();
        let helpers = vec![
            ("chown-helper".to_string(), programs.join("chown-helper")),
            ("mount2".to_string(), programs.join("mount2")),
        ];
        let tree = place.join("usr");
        lay_out_prefixed(&app, &helpers, "/usr", &tree).unwrap();
        let helper = tree.join("libexec/dev.kompozr.showcase/chown-helper");
        assert_eq!(std::fs::read(&helper).unwrap(), b"elf 1");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode =
                std::fs::metadata(tree.join("libexec/dev.kompozr.showcase/mount2")).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o755);
        }
        let policy = std::fs::read_to_string(tree.join("share/polkit-1/actions/dev.kompozr.showcase.policy")).unwrap();
        assert!(policy.contains(">/usr/libexec/dev.kompozr.showcase/mount2</annotate>"), "{policy}");
        let services = tree.join("share/dbus-1/services");
        assert_eq!(
            std::fs::read_to_string(services.join("dev.kompozr.showcase.FileManager1.service")).unwrap(),
            "[D-BUS Service]\nName=org.freedesktop.FileManager1\nExec=/usr/bin/showcase\n"
        );
        assert!(services.join("dev.kompozr.showcase.Notes.service").is_file());
        // (the .tar.gz's, for everyone under /usr/local)
        let local = place.join("local");
        lay_out_prefixed(&app, &helpers, "/usr/local/", &local).unwrap();
        let file = local.join("share/dbus-1/services/dev.kompozr.showcase.Notes.service");
        assert!(std::fs::read_to_string(file).unwrap().ends_with("\nExec=/usr/local/bin/showcase\n"));
        // (nothing named, nothing written)
        let none = place.join("none");
        lay_out_prefixed(&sample_app(), &[], "/usr", &none).unwrap();
        assert!(!none.exists());
        let _ = std::fs::remove_dir_all(&place);
    }

    /// (stage 21) A helper is the package's program of its name, else a file beside the manifest; neither: said.
    #[test]
    fn a_helper_is_a_program_or_a_file_beside_the_manifest() {
        let place = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/tmp")
            .join(format!("kompoz-helpers-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&place);
        let mut app = app_with(r#"{"linux":{"privileged_helpers":[{"name":"chown-helper","message":"m"}]}}"#);
        app.dir = place.join("app");
        let o = crate::package::parse_options(&["linux"]).unwrap();
        let e = helper_programs(&app, &o, true, "x86_64", &place.join("out")).unwrap_err();
        assert!(e.contains("\"chown-helper\": no program of that name in showcase (its programs: showcase)"), "{e}");
        write_file(&app.dir.join("chown-helper"), b"#!/bin/sh\n", 0o755).unwrap();
        let helpers = helper_programs(&app, &o, true, "x86_64", &place.join("out")).unwrap();
        assert_eq!(helpers, [("chown-helper".to_string(), place.join("out/chown-helper"))]);
        assert_eq!(std::fs::read(&helpers[0].1).unwrap(), b"#!/bin/sh\n");
        let _ = std::fs::remove_dir_all(&place);
    }

    /// (stage 21) The Flatpak exports a service file of each name of its id's own; the others it owns alone; the
    /// sandbox asks for what each stage 21 library needs.
    #[test]
    fn the_flatpak_serves_its_names_and_asks_for_its_libraries() {
        let app = helpers_app();
        let (own, others) = flatpak_services(&app);
        assert_eq!(own, ["dev.kompozr.showcase.Notes"]);
        assert_eq!(others, ["org.freedesktop.FileManager1"]);
        let args = sandbox(&app, &["file-manager-service", "core"].into());
        assert_eq!(args, ["--own-name=org.freedesktop.FileManager1"]);
        let args = sandbox(&sample_app(), &["audio", "media", "mpv", "storage-volumes"].into());
        assert_eq!(
            args,
            [
                "--socket=pulseaudio",
                "--system-talk-name=org.freedesktop.UDisks2",
                "--filesystem=/run/media",
                "--filesystem=/media",
            ]
        );
        // (the portals' and the sandbox-less libraries ask for nothing)
        let quiet = [
            "open-with",
            "share",
            "trash",
            "archive",
            "wallpaper",
            "wake-lock",
            "terminal",
            "privileged",
            "recent-files",
            "thumbnails",
            "icon-theme",
        ];
        assert!(sandbox(&sample_app(), &quiet.into()).is_empty());
    }

    #[test]
    fn the_readme_says_where_helpers_and_services_go() {
        let text = readme(&helpers_app(), "top", false, &[]);
        assert!(text.contains("sudo cp -r bin lib libexec share /usr/local/"), "{text}");
        assert!(text.contains("Its privileged helpers need their polkit actions"), "{text}");
        assert!(text.contains("\n    libexec/dev.kompozr.showcase/: chown-helper, mount2\n"), "{text}");
        assert!(text.contains("org.freedesktop.FileManager1, dev.kompozr.showcase.Notes"), "{text}");
        assert!(text.contains("~/.local/share/dbus-1/services/dev.kompozr.showcase.*.service"), "{text}");
    }
}
