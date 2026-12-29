//! What Linux's desktops read of an app: its desktop entry (freedesktop's Desktop Entry Specification 1.5), its
//! AppStream metadata (`<id>.metainfo.xml`: what software centers, Flathub and appimagetool's check show and
//! validate) and its icons in the hicolor theme (`share/icons/hicolor/<n>x<n>/apps/<id>.png`).

use super::app::App;

/// XML's escapes for text and attribute values.
pub(crate) fn xml_escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// A desktop entry's string value (its escapes: `\n`, `\t`, `\\`; `;` in lists).
fn entry_value(text: &str) -> String {
    text.replace('\\', "\\\\").replace('\n', "\\n").replace('\t', "\\t")
}

/// `<id>.desktop`: the app in the desktop's menus, launched as `exec` (the program's name, found on PATH; a path in
/// an AppImage's or Flatpak's) with what it opens (its MIME types: the desktop's "Open with", several files given
/// at once by `%F`, or as URIs by `%U`). StartupWMClass is the app's id, as the entry's name: what KompozR gives its windows
/// (Wayland's app_id, X11's WM_CLASS class: `App::id(kompoz::app_id!())`, the manifest's id; a Flatpak's sandbox
/// gives it to every app), so the desktop shows the entry's name and icon for them.
pub(crate) fn desktop_entry(app: &App, exec: &str) -> String {
    let mut categories = app.categories.join(";");
    categories.push(';');
    let mime_types =
        if app.mime_types.is_empty() { String::new() } else { format!("MimeType={};\n", app.mime_types.join(";")) };
    format!(
        "[Desktop Entry]\nType=Application\nVersion=1.5\nName={}\nComment={}\nExec={}{}\nIcon={}\nTerminal=false\n\
         Categories={categories}\n{mime_types}StartupWMClass={}\nStartupNotify=true\n",
        entry_value(&app.name),
        entry_value(&app.summary),
        exec_value(exec),
        super::app::field_code(app.opens),
        app.id,
        app.id,
    )
}

/// The Exec key's program (quoted where it has what the spec reserves; `%` doubled).
fn exec_value(program: &str) -> String {
    let reserved = |c: char| c.is_whitespace() || "\"'\\><~|&;$*?#()`".contains(c);
    let program = program.replace('%', "%%");
    if program.contains(reserved) {
        let quoted = program.replace('\\', "\\\\").replace('"', "\\\"").replace('`', "\\`").replace('$', "\\$");
        // (and the string's own escape of the backslash: a desktop entry's value is unescaped first)
        format!("\"{}\"", quoted.replace('\\', "\\\\"))
    } else {
        program
    }
}

/// The date of today (UTC) as `YYYY-MM-DD` (`SOURCE_DATE_EPOCH`'s where it is set).
pub(crate) fn release_date() -> String {
    let (y, m, d) = super::archive::civil_from_days((super::archive::mtime() / 86_400) as i64);
    format!("{y:04}-{m:02}-{d:02}")
}

/// `<id>.metainfo.xml` (AppStream 1.0): the app's id, names, description, license, launcher, its release, the
/// program it provides.
pub(crate) fn metainfo(app: &App) -> String {
    let license = if app.license.is_empty() { "LicenseRef-proprietary".to_string() } else { app.license.clone() };
    let description = if app.description.is_empty() { &app.summary } else { &app.description };
    let mut urls = String::new();
    if !app.homepage.is_empty() {
        urls.push_str(&format!("  <url type=\"homepage\">{}</url>\n", xml_escaped(&app.homepage)));
    }
    if app.repository.contains("github.com/") {
        let repository = app.repository.trim_end_matches('/').trim_end_matches(".git");
        urls.push_str(&format!("  <url type=\"bugtracker\">{}/issues</url>\n", xml_escaped(repository)));
        urls.push_str(&format!("  <url type=\"vcs-browser\">{}</url>\n", xml_escaped(repository)));
    }
    let developer_id = app.id.rsplit_once('.').map_or(app.id.as_str(), |(domain, _)| domain);
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <component type=\"desktop-application\">\n\
         \x20 <id>{id}</id>\n\
         \x20 <metadata_license>CC0-1.0</metadata_license>\n\
         \x20 <project_license>{license}</project_license>\n\
         \x20 <name>{name}</name>\n\
         \x20 <summary>{summary}</summary>\n\
         \x20 <developer id=\"{developer_id}\">\n\
         \x20   <name>{developer}</name>\n\
         \x20 </developer>\n\
         \x20 <description>\n\
         \x20   <p>{description}</p>\n\
         \x20 </description>\n\
         \x20 <launchable type=\"desktop-id\">{id}.desktop</launchable>\n\
         {urls}\
         \x20 <content_rating type=\"oars-1.1\"/>\n\
         \x20 <provides>\n\
         \x20   <binary>{bin}</binary>\n\
         \x20 </provides>\n\
         \x20 <releases>\n\
         \x20   <release version=\"{version}\" date=\"{date}\"/>\n\
         \x20 </releases>\n\
         </component>\n",
        id = app.id,
        license = xml_escaped(&license),
        name = xml_escaped(&app.name),
        summary = xml_escaped(&app.summary),
        developer = xml_escaped(&app.developer),
        description = xml_escaped(description),
        bin = xml_escaped(&app.bin),
        version = xml_escaped(&app.version),
        date = release_date(),
    )
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::package::app::Icon;
    use std::path::PathBuf;

    pub(crate) fn sample_app() -> App {
        App {
            package: "showcase".into(),
            version: "0.1.0".into(),
            description: "KompozR's showcase: every component & <more>".into(),
            license: "Apache-2.0".into(),
            repository: "https://github.com/someone/KompozR".into(),
            homepage: "https://github.com/someone/KompozR".into(),
            manifest: PathBuf::from("/w/examples/showcase/Cargo.toml"),
            dir: PathBuf::from("/w/examples/showcase"),
            target_dir: PathBuf::from("/w/target"),
            workspace: PathBuf::from("/w"),
            bin: "showcase".into(),
            name: "KompozR Showcase".into(),
            id: "dev.kompozr.showcase".into(),
            summary: "Every KompozR component".into(),
            developer: "KompozR".into(),
            icons: vec![Icon { size: 256, path: PathBuf::from("/w/icon-256.png") }],
            categories: vec!["Development".into(), "GUIDesigner".into()],
            includes: vec![],
            licenses: vec![],
            authentication: None,
            mime_types: vec![],
            opens: crate::package::app::Opens::Nothing,
            mpv: Some(false),
            mpv_codecs_left_out: Vec::new(),
            maintainer: None,
            android_manifest: None,
            appimage_update: None,
        }
    }

    #[test]
    fn the_desktop_entry_names_the_app() {
        let entry = desktop_entry(&sample_app(), "showcase");
        assert!(entry.starts_with("[Desktop Entry]\nType=Application\n"));
        assert!(entry.contains("\nName=KompozR Showcase\n"));
        assert!(entry.contains("\nIcon=dev.kompozr.showcase\n"));
        assert!(entry.contains("\nCategories=Development;GUIDesigner;\n"));
        assert!(entry.contains("\nStartupWMClass=dev.kompozr.showcase\n"));
        assert!(entry.contains("\nExec=showcase\n") && !entry.contains("MimeType"));
    }

    #[test]
    fn the_desktop_entry_says_what_it_opens() {
        let mut app = sample_app();
        app.mime_types = vec!["image/png".into(), "image/jpeg".into()];
        app.opens = crate::package::app::Opens::Files;
        let entry = desktop_entry(&app, "/app/bin/showcase");
        assert!(entry.contains("\nExec=/app/bin/showcase %F\n"), "{entry}");
        assert!(entry.contains("\nMimeType=image/png;image/jpeg;\n"));
        app.opens = crate::package::app::Opens::Uris;
        assert!(desktop_entry(&app, "showcase").contains("\nExec=showcase %U\n"));
        // (a path with a space quoted, its backslashes the value's and the quoting's)
        assert_eq!(exec_value("/opt/my app/run"), "\"/opt/my app/run\"");
        assert_eq!(exec_value("50%"), "50%%");
    }

    #[test]
    fn the_metainfo_is_xml_with_the_apps_facts() {
        let text = metainfo(&sample_app());
        let root = kompoz_api_index::xml::parse(&text).expect("well-formed");
        assert_eq!(root.name, "component");
        assert_eq!(root.element("id").map(|e| e.text()).as_deref(), Some("dev.kompozr.showcase"));
        assert_eq!(
            root.element("description").and_then(|d| d.element("p")).map(|p| p.text()).as_deref(),
            Some("KompozR's showcase: every component & <more>")
        );
        assert!(text.contains("<url type=\"bugtracker\">https://github.com/someone/KompozR/issues</url>"));
        assert!(text.contains("<release version=\"0.1.0\" date=\""));
    }
}
