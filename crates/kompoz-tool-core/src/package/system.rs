//! The app as the distributions' own packages, from the Linux layout (linux.rs) installed under /usr:
//!
//! - `<package>-<version>-linux-<arch>.deb` (Debian, Ubuntu): built by `dpkg-deb --root-owner-group` from a folder
//!   of the layout and its DEBIAN/control.
//! - `<package>-<version>-linux-<arch>.rpm` (Fedora, openSUSE, …): built by `rpmbuild -bb` from a spec whose
//!   `%install` copies the layout (no build of its own, nothing stripped: the program is the one built here).
//! - `<package>-<version>-linux-<arch>-aur/`: an AUR package of the prebuilt app, `<package>-bin` (PKGBUILD,
//!   .SRCINFO, and the .tar.gz it installs: put that where its `source` says before publishing), built by
//!   `makepkg` into `<package>-bin-<pkgver>-1-<arch>.pkg.tar.zst` where makepkg is (Arch; never as root).
//!
//! Each says what it needs of the system, which the layout's program loads (the Vulkan loader, the display's client
//! libraries, libxkbcommon; libcurl for images from the network and a Vulkan driver recommended), libmpv where the
//! app plays with kompoz-mpv (libraries.rs), polkit where it has an authentication prompt, GStreamer where it has
//! the media library and WPE WebKit where it has the WebView (both recommended: loaded at run time) — each only
//! where the app's build has the KompozR library (stage 20, linked.rs: a counter asks for none of it); the program's own
//! libraries (glibc's, its version from the program's symbols) as each distribution's tools find them. The deb's
//! and the AUR's description's first line is the app's name (what package managers list) with its summary; the
//! rpm's Summary is the summary alone (rpm lists the name beside it).
//!
//! What the distributions' linters (lintian, rpmlint) ask of a package is there: the deb's copyright in Debian's
//! machine-readable format (pointing at /usr/share/common-licenses where Debian keeps the license's text) and its
//! changelog, the rpm's Group and %changelog, descriptions wrapped at 80 columns, the program's manual page (in the
//! layout). What they flag that is a choice, not a fault, is said where they read it: the deb's lintian overrides
//! (`/usr/share/lintian/overrides/<name>`) and the rpm's rpmlint filters (`<name>.rpmlintrc` beside its spec, which
//! `--check` passes to rpmlint).

use super::app::App;
use super::{run_checked, write_file};
use std::path::{Path, PathBuf};
use std::process::Command;

/// What a package needs of the system beyond the program's own linked libraries, by kind: each only where the app's
/// build has the KompozR library that needs it (linux.rs's `needs`).
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Needs {
    pub mpv: bool,
    pub polkit: bool,
    /// (stage 21) pkexec: the app has privileged helpers (`linux.privileged_helpers`), which it runs through it.
    pub pkexec: bool,
    /// The newest glibc the program asks for (2, x).
    pub glibc: Option<(u32, u32)>,
    /// GStreamer and its base and good plugins: the media library's player (kompoz-media, `playbin3`, loaded at run
    /// time).
    pub gstreamer: bool,
    /// WPE WebKit 2.0: the WebView's engine (kompoz-webview, loaded at run time).
    pub wpe: bool,
    /// The Flatpak's permissions beyond the window's, the GPU's and the network's: the libraries' D-Bus names and
    /// devices (linux.rs's `sandbox`).
    pub sandbox: Vec<String>,
}

/// The deb's architecture for a Linux one.
fn deb_arch(arch: &str) -> &str {
    match arch {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        other => other,
    }
}

/// A package name as Debian's and RPM's are written (lowercase; `-` for `_`).
pub(crate) fn package_name(package: &str) -> String {
    package.to_ascii_lowercase().replace('_', "-")
}

/// A crate's version as Debian's and RPM's order them: a pre-release (`-alpha.1`) before its release (`~`).
pub(crate) fn deb_version(version: &str) -> String {
    version.replacen('-', "~", 1)
}

/// A crate's version as pacman takes it (no `-`; a pre-release as letters after the numbers, which pacman orders
/// before the release).
pub(crate) fn arch_version(version: &str) -> String {
    version.replacen('-', "", 1).replace('-', ".").replace('+', "_")
}

/// The description's lines: the first the app's name and summary, then its longer description.
fn synopsis(app: &App) -> String {
    format!("{} - {}", app.name, app.summary)
}

/// The app's longer description (its summary where it has none).
fn description_of(app: &App) -> &str {
    if app.description.is_empty() { &app.summary } else { &app.description }
}

/// `text` wrapped at `width` columns (a word longer than that on a line of its own), its paragraphs (parted by a
/// blank line) parted by an empty line.
pub(crate) fn wrapped(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.split("\n\n").map(str::trim).filter(|p| !p.is_empty()) {
        if !lines.is_empty() {
            lines.push(String::new());
        }
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > width {
                lines.push(std::mem::take(&mut line));
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
        lines.push(line);
    }
    lines
}

/// The packager the deb and the rpm name: the manifest's maintainer, else the developer.
pub(crate) fn maintainer(app: &App) -> &str {
    app.maintainer.as_deref().unwrap_or(&app.developer)
}

/// Whether a packager is written as Debian's tools want it: `Name <mail@example.com>`.
pub(crate) fn has_address(maintainer: &str) -> bool {
    maintainer.trim_end().ends_with('>')
        && maintainer.split_once('<').is_some_and(|(name, mail)| !name.trim().is_empty() && mail.contains('@'))
}

const WEEKDAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// A time (seconds since 1970, UTC) as Debian's changelog writes it (RFC 5322's): `Thu, 17 Dec 2026 06:00:00 +0000`.
fn changelog_time(secs: u64) -> String {
    let days = secs / 86_400;
    let (y, m, d) = crate::date::civil_from_days(days as i64);
    let s = secs % 86_400;
    format!(
        "{}, {d:02} {} {y:04} {:02}:{:02}:{:02} +0000",
        WEEKDAYS[(days % 7) as usize],
        MONTHS[m as usize - 1],
        s / 3600,
        s / 60 % 60,
        s % 60
    )
}

/// A day as an rpm's %changelog writes it: `Thu Dec 17 2026`.
fn rpm_changelog_day(secs: u64) -> String {
    let days = secs / 86_400;
    let (y, m, d) = crate::date::civil_from_days(days as i64);
    format!("{} {} {d:02} {y:04}", WEEKDAYS[(days % 7) as usize], MONTHS[m as usize - 1])
}

/// The file in /usr/share/common-licenses (Debian's copies of the common licenses' texts) of an SPDX license id.
fn common_license(id: &str) -> Option<&'static str> {
    let base = id.trim_end_matches('+').trim_end_matches("-only").trim_end_matches("-or-later");
    Some(match base {
        "Apache-2.0" => "Apache-2.0",
        "GPL-1.0" => "GPL-1",
        "GPL-2.0" => "GPL-2",
        "GPL-3.0" => "GPL-3",
        "LGPL-2.0" => "LGPL-2",
        "LGPL-2.1" => "LGPL-2.1",
        "LGPL-3.0" => "LGPL-3",
        "MPL-1.1" => "MPL-1.1",
        "MPL-2.0" => "MPL-2.0",
        "CC0-1.0" => "CC0-1.0",
        "GFDL-1.2" => "GFDL-1.2",
        "GFDL-1.3" => "GFDL-1.3",
        "Artistic-1.0" | "Artistic-1.0-Perl" => "Artistic",
        _ => return None,
    })
}

/// The license ids of an SPDX expression (`MIT OR Apache-2.0` → MIT, Apache-2.0), each once.
fn license_ids(expression: &str) -> Vec<&str> {
    let mut ids = Vec::new();
    for id in expression.split(|c: char| c.is_whitespace() || c == '(' || c == ')' || c == '/') {
        if !id.is_empty() && !matches!(id, "OR" | "AND" | "WITH" | "or" | "and" | "with") && !ids.contains(&id) {
            ids.push(id);
        }
    }
    ids
}

/// The deb's /usr/share/doc/<name>/copyright in Debian's machine-readable format: the app's license (the program's
/// files the developer's), each license's text where Debian keeps it, else where the package has it; the licenses of
/// what is in it (KompozR's, the crates') in /usr/share/licenses/<package>/.
pub(crate) fn deb_copyright(app: &App) -> String {
    let license = license_of(app);
    let source = if app.repository.is_empty() { &app.homepage } else { &app.repository };
    let source = if source.is_empty() { String::new() } else { format!("Source: {source}\n") };
    let comment = format!(
        "{} {} ({}). The license files of what is in it (KompozR's, the app's own, the crates'): \
         /usr/share/licenses/{}/.",
        app.name, app.version, app.id, app.package
    );
    let mut text = format!(
        "Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/\nUpstream-Name: {name}\n{source}\
         Comment: {comment}\n\nFiles: *\nCopyright: {year} {developer}\nLicense: {expression}\n",
        name = app.name,
        // (the year of this release)
        year = &super::desktop::release_date()[..4],
        comment = wrapped(&comment, 70).join("\n "),
        developer = app.developer,
        expression = license.replace(" OR ", " or ").replace(" AND ", " and ").replace(" WITH ", " with "),
    );
    for id in license_ids(license) {
        let where_ = match common_license(id) {
            Some(file) => format!("On Debian systems its full text is in /usr/share/common-licenses/{file}."),
            None => format!("Its text is in /usr/share/licenses/{}/.", app.package),
        };
        text.push_str(&format!("\nLicense: {id}\n {where_}\n"));
    }
    text
}

/// The deb's changelog (a package of its own version: Debian's `changelog.gz`, not `changelog.Debian.gz`): one
/// entry, the release packaged.
pub(crate) fn deb_changelog(app: &App, time: u64) -> String {
    format!(
        "{package} ({version}) unstable; urgency=medium\n\n  * {name} {app_version}.\n\n -- {maintainer}  {time}\n",
        package = package_name(&app.package),
        version = deb_version(&app.version),
        name = app.name,
        app_version = app.version,
        maintainer = maintainer(app),
        time = changelog_time(time),
    )
}

/// The deb's lintian overrides: what lintian reads in the program that isn't what it takes it for. The program's font
/// reader (read-fonts, Rust's fontations) carries FreeType's list of the fonts that need its hinting, which lintian
/// takes for an embedded FreeType: FreeType itself isn't in it.
pub(crate) fn lintian_overrides(app: &App, program: &[u8]) -> Option<String> {
    let freetype = program.windows(13).any(|w| w == b"HuaTianSongTi");
    freetype.then(|| {
        format!(
            "# The program's font reader (read-fonts, of Rust's fontations) has FreeType's list of fonts that need its\n\
             # hinting, lintian's sign of an embedded FreeType: FreeType itself isn't in the program.\n\
             {name}: embedded-library freetype [usr/lib/{package}/{bin}]\n",
            name = package_name(&app.package),
            package = app.package,
            bin = app.bin,
        )
    })
}

fn license_of(app: &App) -> &str {
    if app.license.is_empty() { "LicenseRef-proprietary" } else { &app.license }
}

/// Debian's section for the app's first main category.
fn deb_section(app: &App) -> &'static str {
    let first = app.categories.first().map(String::as_str).unwrap_or("Utility");
    match first {
        "Development" => "devel",
        "Game" => "games",
        "Graphics" => "graphics",
        "AudioVideo" | "Audio" | "Video" => "video",
        "Network" => "net",
        "Office" => "editors",
        "Education" | "Science" => "science",
        "System" | "Settings" => "admin",
        _ => "misc",
    }
}

/// DEBIAN/control.
pub(crate) fn deb_control(app: &App, arch: &str, installed_kib: u64, needs: &Needs) -> String {
    let mut depends = Vec::new();
    if let Some((major, minor)) = needs.glibc {
        depends.push(format!("libc6 (>= {major}.{minor})"));
    } else {
        depends.push("libc6".to_string());
    }
    depends.extend(
        [
            "libgcc-s1",
            "libvulkan1",
            "libxkbcommon0",
            "libwayland-client0",
            "libwayland-cursor0",
            "libx11-6",
            "libx11-xcb1",
            "libxcursor1",
            "libxi6",
            "libxrandr2",
            "libxfixes3",
            "libxext6",
            "libxkbcommon-x11-0",
        ]
        .map(String::from),
    );
    if needs.mpv {
        depends.extend(["libmpv2", "libegl1", "libwayland-egl1"].map(String::from));
    }
    let mut recommends = vec!["mesa-vulkan-drivers | vulkan-icd", "libcurl4t64 | libcurl4"];
    if needs.polkit {
        recommends.push("polkitd | policykit-1");
    }
    if needs.pkexec {
        // (Debian's pkexec its own package from bookworm on, policykit-1's before)
        recommends.push("pkexec | policykit-1");
    }
    if needs.gstreamer {
        recommends.extend([
            "libgstreamer1.0-0",
            "libgstreamer-plugins-base1.0-0",
            "gstreamer1.0-plugins-base",
            "gstreamer1.0-plugins-good",
        ]);
    }
    if needs.wpe {
        // (2.50 or later: KompozR's WebView reads 2.5x's platform API; Debian trixie's 2.48 is too old)
        recommends.push("libwpewebkit-2.0-1 (>= 2.50)");
    }
    // (lines of at most 80 columns with their leading space)
    let body: String = wrapped(description_of(app), 79)
        .iter()
        .map(|l| if l.is_empty() { " .\n".to_string() } else { format!(" {l}\n") })
        .collect();
    let homepage = if app.homepage.is_empty() { String::new() } else { format!("Homepage: {}\n", app.homepage) };
    format!(
        "Package: {name}\nVersion: {version}\nArchitecture: {arch}\nMaintainer: {maintainer}\nInstalled-Size: \
         {installed_kib}\nDepends: {depends}\nRecommends: {recommends}\nSection: {section}\nPriority: optional\n\
         {homepage}Description: {synopsis}\n{body}",
        name = package_name(&app.package),
        version = deb_version(&app.version),
        arch = deb_arch(arch),
        maintainer = maintainer(app),
        depends = depends.join(", "),
        recommends = recommends.join(", "),
        section = deb_section(app),
        synopsis = synopsis(app),
    )
}

/// The size of a folder's files in KiB (Installed-Size), links as their own small size.
fn size_kib(dir: &Path) -> u64 {
    fn walk(p: &Path) -> u64 {
        let Ok(meta) = std::fs::symlink_metadata(p) else { return 0 };
        if meta.is_dir() {
            std::fs::read_dir(p).map(|r| r.flatten().map(|e| walk(&e.path())).sum()).unwrap_or(0)
        } else {
            meta.len()
        }
    }
    walk(dir).div_ceil(1024)
}

/// The .deb of the layout at `tree` (its /usr).
pub(crate) fn make_deb(
    app: &App,
    tree: &Path,
    dir: &Path,
    arch: &str,
    needs: &Needs,
    out: &Path,
) -> Result<(), String> {
    let _ = std::fs::remove_dir_all(dir);
    super::linux::copy_tree_links(tree, &dir.join("usr"))?;
    // (Debian's place for the copyright: the licenses beside it)
    let doc = dir.join("usr/share/doc").join(package_name(&app.package));
    write_file(&doc.join("copyright"), deb_copyright(app).as_bytes(), 0o644)?;
    // (gzipped as Debian's tools do: the best compression, no name, no time)
    let changelog =
        kompoz_archive::write::gzip_at(deb_changelog(app, kompoz_archive::write::source_date_epoch()).as_bytes(), 0);
    write_file(&doc.join("changelog.gz"), &changelog, 0o644)?;
    let program = tree.join("lib").join(&app.package).join(&app.bin);
    let program = std::fs::read(&program).map_err(|e| format!("{}: {e}", program.display()))?;
    if let Some(overrides) = lintian_overrides(app, &program) {
        let file = dir.join("usr/share/lintian/overrides").join(package_name(&app.package));
        write_file(&file, overrides.as_bytes(), 0o644)?;
    }
    let control = deb_control(app, arch, size_kib(&dir.join("usr")), needs);
    write_file(&dir.join("DEBIAN/control"), control.as_bytes(), 0o644)?;
    let _ = std::fs::remove_file(out);
    run_checked(Command::new("dpkg-deb").args(["--root-owner-group", "-Zxz", "--build"]).arg(dir).arg(out))
}

/// The files a package of the layout installs (under /usr), as the spec's %files lists them.
fn installed(tree: &Path, app: &App) -> Vec<String> {
    let mut files = vec![format!("/usr/bin/{}", app.bin), format!("/usr/lib/{}", app.package)];
    // (stage 21: the privileged helpers' folder)
    if tree.join("libexec").join(&app.id).is_dir() {
        files.push(format!("/usr/libexec/{}", app.id));
    }
    for entry in walk_files(&tree.join("share")) {
        if let Ok(rel) = entry.strip_prefix(tree) {
            files.push(format!("/usr/{}", rel.to_string_lossy()));
        }
    }
    files.sort();
    files
}

/// The files (not folders) under `dir`.
fn walk_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() && !p.is_symlink() {
                out.extend(walk_files(&p));
            } else {
                out.push(p);
            }
        }
    }
    out
}

/// The rpm's Group (openSUSE's groups, which its tools still show; Fedora's ignore it) for the app's first category.
fn rpm_group(app: &App) -> &'static str {
    match app.categories.first().map(String::as_str).unwrap_or("Utility") {
        "Development" => "Development/Tools/Other",
        "Game" => "Amusements/Games/Other",
        "Graphics" => "Productivity/Graphics/Other",
        "AudioVideo" | "Audio" | "Video" => "Productivity/Multimedia/Other",
        "Network" => "Productivity/Networking/Other",
        "Office" => "Productivity/Office/Other",
        "Education" | "Science" => "Productivity/Scientific/Other",
        "System" | "Settings" => "System/GUI/Other",
        _ => "Productivity/Other",
    }
}

/// rpmlint's filters for the rpm (`<name>.rpmlintrc`): what it flags that is the packager's choice, not a fault.
pub(crate) fn rpmlint_filters(app: &App) -> String {
    // (a filter is a regular expression)
    let escaped = |s: &str| {
        s.chars().fold(String::new(), |mut out, c| {
            if !c.is_ascii_alphanumeric() && c != '-' && c != '_' {
                out.push('\\');
            }
            out.push(c);
            out
        })
    };
    let licenses: String = license_ids(license_of(app))
        .iter()
        .map(|id| format!("addFilter(\"invalid-license {}$\")\n", escaped(id)))
        .collect();
    format!(
        "# rpmlint's filters for the app's .rpm (cargo xtask package linux): the packager's choices, not faults.\n\
         # The file is named as every package of the app is (<package>-<version>-linux-<arch>), not as rpm's N-V-R.A.\n\
         addFilter(\"non-coherent-filename\")\n\
         # The License tag is SPDX's expression: rpmlint's own configuration lists no licenses (each distribution's\n\
         # adds its own: Fedora's and openSUSE's take SPDX's ids), so it calls every license invalid.\n\
         {licenses}\
         # The manual page gzipped, as man reads it everywhere and Fedora's rpm compresses them: rpmlint's own\n\
         # configuration wants bzip2 (openSUSE's old choice).\n\
         addFilter(\"manpage-not-compressed bz2 \")\n\
         # Each crate's license files are kept by its name (share/licenses/<package>/crates/<crate>-<version>/), as\n\
         # in the app's other packages: many are the same text (this also filters files-duplicated-waste).\n\
         addFilter(\"files-duplicate\")\n"
    )
}

/// The RPM's spec: the layout at `tree` copied into the build root.
pub(crate) fn rpm_spec(app: &App, tree: &Path, files: &[String], needs: &Needs) -> String {
    let soname = |s: &str| format!("{s}()(64bit)");
    let mut requires: Vec<String> = [
        "libvulkan.so.1",
        "libxkbcommon.so.0",
        "libxkbcommon-x11.so.0",
        "libwayland-client.so.0",
        "libwayland-cursor.so.0",
        "libX11.so.6",
        "libX11-xcb.so.1",
        "libXcursor.so.1",
        "libXi.so.6",
        "libXrandr.so.2",
        "libXfixes.so.3",
        "libXext.so.6",
    ]
    .iter()
    .map(|s| soname(s))
    .collect();
    if needs.mpv {
        requires.extend(["libmpv.so.2", "libEGL.so.1", "libwayland-egl.so.1"].iter().map(|s| soname(s)));
    }
    let mut recommends = vec![soname("libcurl.so.4"), "mesa-vulkan-drivers".to_string()];
    if needs.polkit || needs.pkexec {
        // (Fedora's and openSUSE's polkit has pkexec)
        recommends.push("polkit".to_string());
    }
    if needs.gstreamer {
        // (GStreamer's libraries the player opens, base's with its plugins, playbin3 among them; good's demuxers)
        recommends.extend(
            ["libgstreamer-1.0.so.0", "libgstapp-1.0.so.0", "libgstvideo-1.0.so.0", "libgstpbutils-1.0.so.0"]
                .iter()
                .map(|s| soname(s)),
        );
        recommends.push("gstreamer1-plugins-good".to_string());
    }
    if needs.wpe {
        recommends.push(soname("libWPEWebKit-2.0.so.1"));
    }
    let url = if app.homepage.is_empty() { String::new() } else { format!("URL: {}\n", app.homepage) };
    let lines = |key: &str, items: &[String]| items.iter().map(|i| format!("{key}: {i}\n")).collect::<String>();
    // (`%` is a macro's sign in a spec: doubled in what the app says)
    let text = |s: &str| s.replace('%', "%%");
    format!(
        "# {name}: the prebuilt app (cargo xtask package linux): nothing built, stripped or compressed here.\n\
         %global debug_package %{{nil}}\n%global __os_install_post %{{nil}}\n%global _build_id_links none\n\
         Name: {package}\nVersion: {version}\nRelease: 1\nSummary: {summary}\nLicense: {license}\nGroup: {group}\n\
         {url}Packager: {packager}\n{requires}{recommends}\n%description\n{description}\n\n\
         %install\nmkdir -p %{{buildroot}}/usr\ncp -a '{tree}/.' %{{buildroot}}/usr/\n\n%files\n{files}\n\n\
         %changelog\n* {day} {packager} - {version}-1\n- {name} {app_version}\n",
        name = text(&app.name),
        package = package_name(&app.package),
        version = deb_version(&app.version),
        app_version = text(&app.version),
        summary = text(&app.summary),
        license = license_of(app),
        group = rpm_group(app),
        packager = text(maintainer(app)),
        requires = lines("Requires", &requires),
        recommends = lines("Recommends", &recommends),
        description = text(&wrapped(description_of(app), 79).join("\n")),
        tree = tree.display(),
        files = files.join("\n"),
        day = rpm_changelog_day(kompoz_archive::write::source_date_epoch()),
    )
}

/// The rpm's rpmlint filters, beside its spec in `dir`.
pub(crate) fn rpmlintrc(dir: &Path, app: &App) -> PathBuf {
    dir.join(format!("{}.rpmlintrc", package_name(&app.package)))
}

/// The .rpm of the layout at `tree`.
pub(crate) fn make_rpm(
    app: &App,
    tree: &Path,
    dir: &Path,
    arch: &str,
    needs: &Needs,
    out: &Path,
) -> Result<(), String> {
    let _ = std::fs::remove_dir_all(dir);
    let spec = dir.join(format!("{}.spec", package_name(&app.package)));
    write_file(&spec, rpm_spec(app, tree, &installed(tree, app), needs).as_bytes(), 0o644)?;
    write_file(&rpmlintrc(dir, app), rpmlint_filters(app).as_bytes(), 0o644)?;
    let rpms = dir.join("rpms");
    run_checked(
        Command::new("rpmbuild")
            .arg("-bb")
            .arg(format!("--target={arch}"))
            .arg("--define")
            .arg(format!("_topdir {}", dir.join("top").display()))
            .arg("--define")
            .arg(format!("_rpmdir {}", rpms.display()))
            .arg("--define")
            .arg("_build_name_fmt %%{NAME}.rpm")
            .arg(&spec),
    )?;
    let built = rpms.join(format!("{}.rpm", package_name(&app.package)));
    std::fs::rename(&built, out).map_err(|e| format!("{} → {}: {e}", built.display(), out.display()))
}

/// The AUR package's name: the prebuilt app's (`-bin`, as the AUR names packages of prebuilt programs).
pub(crate) fn aur_name(app: &App) -> String {
    format!("{}-bin", package_name(&app.package))
}

/// What the AUR package says of itself (PKGBUILD's variables; .SRCINFO's lines).
struct Aur {
    pkgver: String,
    pkgdesc: String,
    arch: String,
    url: String,
    license: String,
    depends: Vec<String>,
    optdepends: Vec<String>,
    /// The .tar.gz and (stage 21) [`AurUsr`]'s files, each with its SHA-256.
    sources: Vec<(String, String)>,
    usr: AurUsr,
}

/// (stage 21) What the AUR package installs under /usr beside its .tar.gz's layout, whose own are made for
/// /usr/local (linux.rs' `lay_out_prefixed`): the privileged helpers' programs moved from the archive's
/// `libexec/<id>/` to `/usr/lib/<id>/` (Arch has no libexec: namcap refuses a program there; the privileged
/// library's `helper_path` finds them there), the polkit policy naming them there and the D-Bus service files made
/// for /usr, each file a source of its own (its name, its path under /usr, its text).
#[derive(Clone, Debug, Default)]
pub(crate) struct AurUsr {
    files: Vec<(String, String, String)>,
    /// The app's id and its helpers' names (none: no libexec/ in the archive).
    helpers: Option<(String, Vec<String>)>,
}

impl AurUsr {
    pub(crate) fn of(app: &App) -> Result<AurUsr, String> {
        let mut files = Vec::new();
        let helpers = &app.kompoz.linux_privileged_helpers;
        if !helpers.is_empty() {
            let dir = format!("/usr/lib/{}", app.id);
            let policy = super::linux::polkit_file(app, Some(&dir)).ok_or("no polkit policy of the helpers")?;
            let name = format!("{}.policy", app.id);
            files.push((name.clone(), format!("share/polkit-1/actions/{name}"), policy));
        }
        for service in &app.kompoz.linux_dbus_services {
            let exec = format!("/usr/bin/{}", app.bin);
            let (name, text) = kompoz_api_index::manifest::dbus_service_file(&app.id, service, &exec);
            files.push((name.clone(), format!("share/dbus-1/services/{name}"), text));
        }
        let names = helpers.iter().map(|h| h.name.clone()).collect::<Vec<_>>();
        Ok(AurUsr { files, helpers: (!names.is_empty()).then(|| (app.id.clone(), names)) })
    }
}

fn aur(app: &App, arch: &str, tarball: &str, sha256: &str, needs: &Needs, usr: &AurUsr) -> Aur {
    let mut depends: Vec<String> = [
        "glibc",
        "gcc-libs",
        "vulkan-icd-loader",
        "libxkbcommon",
        "libxkbcommon-x11",
        "wayland",
        "libx11",
        "libxcursor",
        "libxi",
        "libxrandr",
        "libxfixes",
        "libxext",
    ]
    .map(String::from)
    .to_vec();
    if needs.mpv {
        depends.extend(["mpv", "libglvnd"].map(String::from));
    }
    let mut optdepends = vec![
        "curl: images from the network".to_string(),
        "vulkan-driver: drawing on the GPU (Mesa's lavapipe draws on the CPU)".to_string(),
    ];
    if needs.polkit {
        optdepends.push("polkit: the authentication prompt".to_string());
    }
    if needs.pkexec {
        optdepends.push("polkit: the privileged helpers (pkexec)".to_string());
    }
    if needs.gstreamer {
        optdepends.push("gst-plugins-base: playing media (GStreamer's playbin3)".to_string());
        optdepends.push("gst-plugins-good: playing media (MP4, WebM, …)".to_string());
    }
    if needs.wpe {
        optdepends.push("wpewebkit: the WebView".to_string());
    }
    Aur {
        pkgver: arch_version(&app.version),
        pkgdesc: synopsis(app),
        arch: arch.to_string(),
        url: app.homepage.clone(),
        license: license_of(app).to_string(),
        depends,
        optdepends,
        sources: std::iter::once((tarball.to_string(), sha256.to_string()))
            .chain(usr.files.iter().map(|(name, _, text)| (name.clone(), super::sha256_hex(text.as_bytes()))))
            .collect(),
        usr: usr.clone(),
    }
}

/// A value in a PKGBUILD's single quotes.
fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

fn pkgbuild(app: &App, a: &Aur, top: &str) -> String {
    let list = |items: &[String]| items.iter().map(|i| quoted(i)).collect::<Vec<_>>().join(" ");
    format!(
        "# Maintainer: {maintainer}\n# {name}, prebuilt (cargo xtask package linux): its .tar.gz installed under /usr.\n\
         pkgname={pkgname}\npkgver={pkgver}\npkgrel=1\npkgdesc={pkgdesc}\narch=({arch})\nurl={url}\nlicense=({license})\n\
         depends=({depends})\noptdepends=({optdepends})\nprovides=({package})\nconflicts=({package})\n\
         options=('!strip' '!debug')\nsource=({source})\nsha256sums=({sha256})\n\n\
         package() {{\n  cd {top}\n  install -d \"$pkgdir/usr\"\n  cp -a bin lib share \"$pkgdir/usr/\"\n  \
         mv \"$pkgdir/usr/share/licenses/{crate}\" \"$pkgdir/usr/share/licenses/$pkgname\"\n{helpers}{usr}}}\n",
        maintainer = maintainer(app),
        name = app.name,
        pkgname = aur_name(app),
        pkgver = a.pkgver,
        pkgdesc = quoted(&a.pkgdesc),
        arch = quoted(&a.arch),
        url = quoted(&a.url),
        license = quoted(&a.license),
        depends = list(&a.depends),
        optdepends = list(&a.optdepends),
        package = quoted(&package_name(&app.package)),
        source = list(&a.sources.iter().map(|(s, _)| s.clone()).collect::<Vec<_>>()),
        sha256 = list(&a.sources.iter().map(|(_, h)| h.clone()).collect::<Vec<_>>()),
        top = quoted(top),
        crate = app.package,
        // (Arch's place of a package's own programs: /usr/lib/<id>/)
        helpers = match &a.usr.helpers {
            Some((id, names)) => names
                .iter()
                .map(|n| format!("  install -Dm755 \"libexec/{id}/{n}\" \"$pkgdir/usr/lib/{id}/{n}\"\n"))
                .collect::<String>(),
            None => String::new(),
        },
        // (the .tar.gz's own made for /usr/local: these, made for /usr, in their place)
        usr = a
            .usr
            .files
            .iter()
            .map(|(name, path, _)| format!("  install -Dm644 \"$srcdir/{name}\" \"$pkgdir/usr/{path}\"\n"))
            .collect::<String>(),
    )
}

/// .SRCINFO, as `makepkg --printsrcinfo` writes it of the PKGBUILD.
fn srcinfo(app: &App, a: &Aur) -> String {
    let mut s = format!("pkgbase = {}\n", aur_name(app));
    let mut line = |key: &str, value: &str| s.push_str(&format!("\t{key} = {value}\n"));
    line("pkgdesc", &a.pkgdesc);
    line("pkgver", &a.pkgver);
    line("pkgrel", "1");
    line("url", &a.url);
    line("arch", &a.arch);
    line("license", &a.license);
    for d in &a.depends {
        line("depends", d);
    }
    for d in &a.optdepends {
        line("optdepends", d);
    }
    line("provides", &package_name(&app.package));
    line("conflicts", &package_name(&app.package));
    line("options", "!strip");
    line("options", "!debug");
    for (source, _) in &a.sources {
        line("source", source);
    }
    for (_, sha256) in &a.sources {
        line("sha256sums", sha256);
    }
    s.push_str(&format!("\npkgname = {}\n", aur_name(app)));
    s
}

/// The AUR package's folder (PKGBUILD, .SRCINFO, the .tar.gz beside them); its built package where makepkg is.
pub(crate) fn make_aur(
    app: &App,
    tar_gz: &Path,
    top: &str,
    arch: &str,
    needs: &Needs,
    dir: &Path,
    build: Option<&Path>,
) -> Result<Option<PathBuf>, String> {
    let usr = &AurUsr::of(app)?;
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let tarball = tar_gz.file_name().ok_or("no .tar.gz")?.to_string_lossy().into_owned();
    let bytes = std::fs::read(tar_gz).map_err(|e| format!("{}: {e}", tar_gz.display()))?;
    let a = aur(app, arch, &tarball, &super::sha256_hex(&bytes), needs, usr);
    write_file(&dir.join("PKGBUILD"), pkgbuild(app, &a, top).as_bytes(), 0o644)?;
    for (name, _, text) in &usr.files {
        write_file(&dir.join(name), text.as_bytes(), 0o644)?;
    }
    write_file(&dir.join(".SRCINFO"), srcinfo(app, &a).as_bytes(), 0o644)?;
    super::copy(tar_gz, &dir.join(&tarball))?;
    let Some(build) = build else { return Ok(None) };
    // (makepkg's own check of what was written: its .SRCINFO of the PKGBUILD is ours)
    let printed =
        Command::new("makepkg").arg("--printsrcinfo").current_dir(dir).output().map_err(|e| format!("makepkg: {e}"))?;
    let ours = srcinfo(app, &a);
    if String::from_utf8_lossy(&printed.stdout) != ours {
        return Err(format!(
            "makepkg --printsrcinfo differs from the .SRCINFO written:\n{}\n---\n{ours}",
            String::from_utf8_lossy(&printed.stdout)
        ));
    }
    let _ = std::fs::remove_dir_all(build);
    std::fs::create_dir_all(build).map_err(|e| format!("{}: {e}", build.display()))?;
    // (its dependencies not asked for here (-d): they're the user's to install; its own folders under `build`)
    run_checked(
        Command::new("makepkg")
            .args(["-f", "-d", "--noconfirm", "--noprogressbar"])
            .current_dir(dir)
            .env("PKGDEST", build)
            .env("BUILDDIR", build.join("work"))
            .env("SRCDEST", dir)
            .env("PKGEXT", ".pkg.tar.zst"),
    )?;
    let name = format!("{}-{}-1-{arch}.pkg.tar.zst", aur_name(app), a.pkgver);
    let built = build.join(&name);
    if built.is_file() { Ok(Some(built)) } else { Err(format!("makepkg left no {}", built.display())) }
}

/// Whether makepkg can build here (it is, and this isn't root: makepkg refuses root).
pub(crate) fn makepkg_here() -> bool {
    let root = std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| s.lines().find(|l| l.starts_with("Uid:")).map(|l| l.split_whitespace().nth(1) == Some("0")))
        .unwrap_or(false);
    super::on_path("makepkg").is_some() && !root
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::package::desktop::tests::sample_app;

    fn needs() -> Needs {
        Needs { mpv: true, glibc: Some((2, 34)), ..Default::default() }
    }

    #[test]
    fn versions_and_names_as_the_distributions_take_them() {
        assert_eq!(deb_version("0.2.0-alpha.1"), "0.2.0~alpha.1");
        assert_eq!(deb_version("1.0.0+build"), "1.0.0+build");
        assert_eq!(arch_version("0.2.0-alpha.1"), "0.2.0alpha.1");
        assert_eq!(arch_version("1.0.0+b-2"), "1.0.0_b2");
        assert_eq!(package_name("My_App"), "my-app");
    }

    #[test]
    fn the_deb_says_what_it_needs() {
        let control = deb_control(&sample_app(), "x86_64", 1234, &needs());
        assert!(control.starts_with("Package: showcase\nVersion: 0.1.0\nArchitecture: amd64\n"));
        assert!(control.contains("\nDepends: libc6 (>= 2.34), libgcc-s1, libvulkan1,"));
        assert!(control.contains(", libmpv2, libegl1, libwayland-egl1\n"));
        assert!(control.contains("\nInstalled-Size: 1234\n"));
        assert!(control.contains("\nSection: devel\n"));
        assert!(control.contains("\nDescription: KompozR Showcase - Every KompozR component\n KompozR's showcase"));
        assert!(!control.contains("polkit") && !control.contains("gstreamer") && !control.contains("wpewebkit"));
        // (the media library's GStreamer, the WebView's WPE WebKit: only where the app has them)
        let both = Needs { gstreamer: true, wpe: true, ..needs() };
        let control = deb_control(&sample_app(), "x86_64", 1234, &both);
        assert!(control.contains(", gstreamer1.0-plugins-good, libwpewebkit-2.0-1 (>= 2.50)\n"), "{control}");
        let spec = rpm_spec(&sample_app(), Path::new("/w/tree"), &[], &both);
        assert!(spec.contains("\nRecommends: libgstreamer-1.0.so.0()(64bit)\n"), "{spec}");
        assert!(spec.contains("\nRecommends: libWPEWebKit-2.0.so.1()(64bit)\n"), "{spec}");
        let text =
            pkgbuild(&sample_app(), &aur(&sample_app(), "x86_64", "t.tar.gz", "abc", &both, &AurUsr::default()), "top");
        assert!(text.contains("'wpewebkit: the WebView'") && text.contains("'gst-plugins-good: "), "{text}");
        let spec = rpm_spec(&sample_app(), Path::new("/w/tree"), &[], &needs());
        assert!(!spec.contains("gst") && !spec.contains("WPE"));
    }

    #[test]
    fn what_the_linters_ask_of_the_deb() {
        let app = sample_app();
        let copyright = deb_copyright(&app);
        assert!(copyright.starts_with("Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/\n"));
        let year = &crate::package::desktop::release_date()[..4];
        assert!(copyright.contains(&format!("\nFiles: *\nCopyright: {year} KompozR\nLicense: Apache-2.0\n")));
        assert!(copyright.contains(
            "\nLicense: Apache-2.0\n On Debian systems its full text is in /usr/share/common-licenses/Apache-2.0.\n"
        ));
        let mut dual = sample_app();
        dual.license = "MIT OR Apache-2.0".into();
        let copyright = deb_copyright(&dual);
        assert!(copyright.contains("\nLicense: MIT or Apache-2.0\n"));
        assert!(copyright.contains("\nLicense: MIT\n Its text is in /usr/share/licenses/showcase/.\n"));
        assert_eq!(license_ids("(MIT OR Apache-2.0) AND GPL-2.0-or-later"), ["MIT", "Apache-2.0", "GPL-2.0-or-later"]);
        assert_eq!(common_license("GPL-2.0-or-later"), Some("GPL-2"));
        let changelog = deb_changelog(&app, 1_797_487_509);
        assert_eq!(
            changelog,
            "showcase (0.1.0) unstable; urgency=medium\n\n  * KompozR Showcase 0.1.0.\n\n -- KompozR  \
             Thu, 17 Dec 2026 06:05:09 +0000\n"
        );
        assert_eq!(changelog_time(0), "Thu, 01 Jan 1970 00:00:00 +0000");
        assert!(has_address("Some One <one@example.com>"));
        assert!(!has_address("KompozR") && !has_address("<one@example.com>") && !has_address("One <none>"));
        assert!(lintian_overrides(&app, b"\x7fELF...").is_none());
        let overrides = lintian_overrides(&app, b"..HuaTianSongTi?..").expect("the font reader's names");
        assert!(overrides.ends_with("\nshowcase: embedded-library freetype [usr/lib/showcase/showcase]\n"));
    }

    #[test]
    fn descriptions_are_wrapped() {
        let text = "one two three four five six\n\nseven eight";
        assert_eq!(wrapped(text, 9), ["one two", "three", "four five", "six", "", "seven", "eight"]);
        assert_eq!(wrapped("a-word-longer-than-the-width x", 5), ["a-word-longer-than-the-width", "x"]);
        let mut app = sample_app();
        app.description = "word ".repeat(40);
        let control = deb_control(&app, "x86_64", 1, &needs());
        assert!(control.lines().filter(|l| l.starts_with(' ')).all(|l| l.chars().count() <= 80), "{control}");
        let spec = rpm_spec(&app, Path::new("/w/tree"), &[], &needs());
        let description = spec.split_once("%description\n").and_then(|(_, d)| d.split_once("\n\n")).unwrap().0;
        assert!(description.lines().count() > 1 && description.lines().all(|l| l.chars().count() <= 79), "{spec}");
    }

    #[test]
    fn the_rpm_spec_copies_the_layout() {
        let spec = rpm_spec(&sample_app(), Path::new("/w/tree"), &["/usr/bin/showcase".into()], &needs());
        assert!(spec.contains("\nName: showcase\nVersion: 0.1.0\nRelease: 1\n"));
        // (the summary without the name, which rpm lists beside it)
        assert!(
            spec.contains("\nSummary: Every KompozR component\nLicense: Apache-2.0\nGroup: Development/Tools/Other\n")
        );
        assert!(spec.contains("\n%changelog\n* ") && spec.ends_with(" KompozR - 0.1.0-1\n- KompozR Showcase 0.1.0\n"));
        assert!(rpmlint_filters(&sample_app()).contains("\naddFilter(\"invalid-license Apache-2\\.0$\")\n"));
        assert!(spec.contains("\nRequires: libvulkan.so.1()(64bit)\n"));
        assert!(spec.contains("\nRequires: libmpv.so.2()(64bit)\n"));
        assert!(spec.contains("\ncp -a '/w/tree/.' %{buildroot}/usr/\n"));
        assert!(spec.contains("\n%files\n/usr/bin/showcase\n"));
    }

    #[test]
    fn the_aur_package_installs_the_archive() {
        let app = sample_app();
        let a = aur(&app, "x86_64", "showcase-0.1.0-linux-x86_64.tar.gz", "abc", &needs(), &AurUsr::default());
        let text = pkgbuild(&app, &a, "showcase-0.1.0-linux-x86_64");
        assert!(text.contains("\npkgname=showcase-bin\npkgver=0.1.0\npkgrel=1\n"));
        assert!(text.contains("\npkgdesc='KompozR Showcase - Every KompozR component'\n"));
        assert!(text.contains(" 'mpv' 'libglvnd')\n"));
        assert!(text.contains("\nsha256sums=('abc')\n"));
        assert!(text.contains("\n  cd 'showcase-0.1.0-linux-x86_64'\n"));
        let info = srcinfo(&app, &a);
        assert!(info.starts_with("pkgbase = showcase-bin\n\tpkgdesc = KompozR Showcase - Every KompozR component\n"));
        assert!(info.ends_with("\tsha256sums = abc\n\npkgname = showcase-bin\n"));
        assert_eq!(quoted("it's"), "'it'\\''s'");
    }

    /// (stage 21) The AUR package installs the helpers' policy and the service files made for /usr in place of the
    /// .tar.gz's (made for /usr/local), each a source with its digest; the helpers' programs from its libexec/.
    #[test]
    fn the_aur_package_installs_what_names_usr() {
        let mut app = sample_app();
        app.kompoz = kompoz_api_index::manifest::App::read(
            "showcase",
            &kompoz_api_index::json::parse(
                r#"{"linux":{"privileged_helpers":[{"name":"chown-helper","message":"m"}],
                    "dbus_services":["org.freedesktop.FileManager1"]}}"#,
            )
            .unwrap(),
        )
        .unwrap();
        let usr = AurUsr::of(&app).unwrap();
        let a = aur(&app, "x86_64", "t.tar.gz", "abc", &Needs { pkexec: true, ..needs() }, &usr);
        let text = pkgbuild(&app, &a, "top");
        assert!(
            text.contains(
                "\nsource=('t.tar.gz' 'dev.kompozr.showcase.policy' 'dev.kompozr.showcase.FileManager1.service')\n"
            ),
            "{text}"
        );
        assert!(text.contains("\n  cp -a bin lib share \"$pkgdir/usr/\"\n"), "{text}");
        assert!(text.contains(
            "\n  install -Dm755 \"libexec/dev.kompozr.showcase/chown-helper\" \
             \"$pkgdir/usr/lib/dev.kompozr.showcase/chown-helper\"\n"
        ));
        assert!(text.contains(
            "\n  install -Dm644 \"$srcdir/dev.kompozr.showcase.policy\" \
             \"$pkgdir/usr/share/polkit-1/actions/dev.kompozr.showcase.policy\"\n"
        ));
        assert!(text.contains(
            "\n  install -Dm644 \"$srcdir/dev.kompozr.showcase.FileManager1.service\" \
             \"$pkgdir/usr/share/dbus-1/services/dev.kompozr.showcase.FileManager1.service\"\n}\n"
        ));
        assert!(text.contains("'polkit: the privileged helpers (pkexec)'"));
        let (_, path, policy) = &usr.files[0];
        assert_eq!(path, "share/polkit-1/actions/dev.kompozr.showcase.policy");
        assert!(policy.contains(">/usr/lib/dev.kompozr.showcase/chown-helper</annotate>"));
        assert!(usr.files[1].2.contains("\nExec=/usr/bin/showcase\n"));
        let info = srcinfo(&app, &a);
        let digest = super::super::sha256_hex(usr.files[1].2.as_bytes());
        assert!(info.contains("\tsource = dev.kompozr.showcase.FileManager1.service\n\tsha256sums = abc\n"), "{info}");
        assert!(info.ends_with(&format!("\tsha256sums = {digest}\n\npkgname = showcase-bin\n")), "{info}");
        // (no helpers, no services: the archive alone)
        assert!(AurUsr::of(&sample_app()).unwrap().files.is_empty());
    }

    /// (stage 21) The deb and rpm recommend pkexec for the helpers; the rpm's %files has their folder.
    #[test]
    fn the_distributions_packages_take_the_helpers() {
        let with = Needs { pkexec: true, ..needs() };
        let control = deb_control(&sample_app(), "x86_64", 1, &with);
        assert!(control.contains("pkexec | policykit-1"), "{control}");
        assert!(rpm_spec(&sample_app(), Path::new("/w/tree"), &[], &with).contains("\nRecommends: polkit\n"));
        let place = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/tmp")
            .join(format!("kompoz-rpm-files-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&place);
        write_file(&place.join("libexec/dev.kompozr.showcase/chown-helper"), b"elf", 0o755).unwrap();
        write_file(&place.join("share/dbus-1/services/dev.kompozr.showcase.FileManager1.service"), b"", 0o644).unwrap();
        let files = installed(&place, &sample_app());
        assert!(files.contains(&"/usr/libexec/dev.kompozr.showcase".to_string()), "{files:?}");
        assert!(files.contains(&"/usr/share/dbus-1/services/dev.kompozr.showcase.FileManager1.service".to_string()));
        let _ = std::fs::remove_dir_all(&place);
    }
}
