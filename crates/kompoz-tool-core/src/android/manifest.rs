//! The app's merged manifest without Gradle: the app's own (its project's `app/src/main/AndroidManifest.xml`) with
//! the manifests of the bridges it ships merged in, as Android's manifest merger does it for what KompozR's modules
//! and the AndroidX libraries they use declare:
//!
//! - the manifest's own children (`uses-permission`, `permission`, `uses-feature`, `queries`, …) once each, by their
//!   `android:name` (the app's first, then the bridges' in order);
//! - the application's attributes the app doesn't set (AndroidX core's `appComponentFactory`);
//! - the application's components (`activity`, `service`, `receiver`, `provider`, `meta-data`, …) by their name: one
//!   declared twice is one element, its attributes the first's where both set one, its children the union (the
//!   startup provider every AndroidX library adds its `meta-data` to);
//! - a library's class names made whole (`.Foo` → `<its package>.Foo`); its `uses-sdk` dropped (the app's build
//!   gives the app's);
//! - the app's `tools:node="remove"` (and `removeAll`) taking a library's element out, `tools:node="replace"` putting
//!   its own in its place; every `tools:` attribute and the namespace dropped from what aapt2 is given;
//! - placeholders filled: `${applicationId}` and the ones the app's Gradle build fills (`${kompozrLabel}`,
//!   `${kompozrLibrary}`), any other an error (as Gradle's merger makes it).

use kompoz_api_index::xml::{Element, Node};

/// Elements a manifest has once by name.
const KEYED: &[&str] = &[
    "uses-permission",
    "uses-permission-sdk-23",
    "permission",
    "permission-group",
    "permission-tree",
    "uses-feature",
    "uses-library",
    "uses-native-library",
    "activity",
    "activity-alias",
    "service",
    "receiver",
    "provider",
    "meta-data",
    "property",
    "instrumentation",
];

/// Attributes naming a class, made whole in a library's manifest.
const CLASS_ATTRIBUTES: &[(&str, &str)] = &[
    ("activity", "android:name"),
    ("activity-alias", "android:name"),
    ("activity-alias", "android:targetActivity"),
    ("service", "android:name"),
    ("receiver", "android:name"),
    ("provider", "android:name"),
    ("application", "android:name"),
    ("application", "android:appComponentFactory"),
    ("application", "android:backupAgent"),
    ("instrumentation", "android:name"),
];

/// A library's manifest and the package its relative names are in.
pub struct Library {
    pub package: String,
    pub manifest: Element,
}

fn key(e: &Element) -> Option<(String, String)> {
    if !KEYED.contains(&e.name.as_str()) {
        return None;
    }
    e.attribute("android:name").map(|n| (e.name.clone(), n.to_string()))
}

fn tools_node(e: &Element) -> Option<&str> {
    e.attribute("tools:node")
}

/// The manifest merged: the app's with the libraries' (in order), placeholders filled with `values`
/// (`applicationId` among them), `package` set to the app's id.
pub fn merge(app: &Element, libraries: &[Library], values: &[(&str, &str)]) -> Result<Element, String> {
    let mut merged = app.clone();
    let id = values.iter().find(|(n, _)| *n == "applicationId").map(|(_, v)| *v).ok_or("no applicationId")?;
    // (the app's own relative names are its namespace's: its id, as `kompoz new` makes it)
    whole_names(&mut merged, id);
    // what the app takes out or replaces, by key
    let mut removed = Vec::new();
    collect_marks(&merged, &mut removed);
    for library in libraries {
        let mut m = library.manifest.clone();
        whole_names(&mut m, &library.package);
        for node in m.children {
            let Node::Element(child) = node else { continue };
            match child.name.as_str() {
                "uses-sdk" => {}
                "application" => {
                    let application = application_of(&mut merged);
                    for (name, value) in &child.attributes {
                        if !name.starts_with("tools:") && application.attribute(name).is_none() {
                            application.attributes.push((name.clone(), value.clone()));
                        }
                    }
                    for node in child.children {
                        if let Node::Element(component) = node {
                            add(application, component, &removed);
                        }
                    }
                }
                _ => add(&mut merged, child, &removed),
            }
        }
    }
    drop_removed(&mut merged, &removed);
    strip_tools(&mut merged);
    fill(&mut merged, values)?;
    merged.attributes.retain(|(n, _)| n != "package");
    merged.attributes.insert(0, ("package".into(), id.to_string()));
    Ok(merged)
}

fn application_of(manifest: &mut Element) -> &mut Element {
    if !manifest.elements().any(|e| e.name == "application") {
        manifest.children.push(Node::Element(Element { name: "application".into(), ..Element::default() }));
    }
    manifest
        .children
        .iter_mut()
        .find_map(|n| match n {
            Node::Element(e) if e.name == "application" => Some(e),
            _ => None,
        })
        .unwrap()
}

/// `child` added under `parent`: merged into the element of its key there, else appended (an unkeyed one only where
/// no equal one is there).
fn add(parent: &mut Element, child: Element, removed: &[(String, String, String)]) {
    if let Some(k) = key(&child) {
        if removed.iter().any(|(t, n, how)| (t, n) == (&k.0, &k.1) && how == "replace") {
            return;
        }
        for node in parent.children.iter_mut() {
            if let Node::Element(existing) = node
                && key(existing).as_ref() == Some(&k)
            {
                for (name, value) in &child.attributes {
                    if !name.starts_with("tools:") && existing.attribute(name).is_none() {
                        existing.attributes.push((name.clone(), value.clone()));
                    }
                }
                for n in child.children {
                    if let Node::Element(grandchild) = n {
                        add(existing, grandchild, removed);
                    }
                }
                return;
            }
        }
        parent.children.push(Node::Element(child));
    } else if !parent.elements().any(|e| same(e, &child)) {
        parent.children.push(Node::Element(child));
    }
}

/// Equal but for whitespace and comments.
fn same(a: &Element, b: &Element) -> bool {
    let elements = |e: &Element| e.elements().cloned().collect::<Vec<_>>();
    a.name == b.name && a.attributes == b.attributes && {
        let (x, y) = (elements(a), elements(b));
        x.len() == y.len() && x.iter().zip(&y).all(|(p, q)| same(p, q))
    }
}

fn collect_marks(e: &Element, out: &mut Vec<(String, String, String)>) {
    for child in e.elements() {
        if let (Some(how), Some((tag, name))) = (tools_node(child), key(child))
            && matches!(how, "remove" | "removeAll" | "replace")
        {
            out.push((tag, name, how.to_string()));
        }
        if let (Some("removeAll"), None) = (tools_node(child), key(child)) {
            out.push((child.name.clone(), String::new(), "removeAll".into()));
        }
        collect_marks(child, out);
    }
}

fn drop_removed(e: &mut Element, removed: &[(String, String, String)]) {
    e.children.retain(|n| match n {
        Node::Element(c) => !removed.iter().any(|(tag, name, how)| {
            c.name == *tag && (how == "removeAll" || (how == "remove" && key(c).is_some_and(|k| k.1 == *name)))
        }),
        Node::Text(_) => true,
    });
    for n in e.children.iter_mut() {
        if let Node::Element(c) = n {
            drop_removed(c, removed);
        }
    }
}

fn strip_tools(e: &mut Element) {
    e.attributes.retain(|(n, _)| !n.starts_with("tools:") && n != "xmlns:tools");
    for n in e.children.iter_mut() {
        if let Node::Element(c) = n {
            strip_tools(c);
        }
    }
}

fn whole_names(e: &mut Element, package: &str) {
    for (tag, attribute) in CLASS_ATTRIBUTES {
        if e.name == *tag
            && let Some((_, value)) = e.attributes.iter_mut().find(|(n, _)| n == attribute)
        {
            if value.starts_with('.') {
                *value = format!("{package}{value}");
            } else if !value.contains('.') && !value.contains('$') && !value.starts_with("${") {
                *value = format!("{package}.{value}");
            }
        }
    }
    for n in e.children.iter_mut() {
        if let Node::Element(c) = n {
            whole_names(c, package);
        }
    }
}

fn fill(e: &mut Element, values: &[(&str, &str)]) -> Result<(), String> {
    for (_, value) in e.attributes.iter_mut() {
        while let Some(start) = value.find("${") {
            let end = value[start..].find('}').ok_or_else(|| format!("`{value}`: a placeholder without its end"))?;
            let name = &value[start + 2..start + end];
            let with = values
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, v)| *v)
                .ok_or_else(|| format!("the manifest's placeholder ${{{name}}} has no value"))?;
            *value = format!("{}{with}{}", &value[..start], &value[start + end + 1..]);
        }
    }
    for n in e.children.iter_mut() {
        if let Node::Element(c) = n {
            fill(c, values)?;
        }
    }
    Ok(())
}

/// The element as an XML document (indented, comments and blank text gone).
pub fn to_xml(e: &Element) -> String {
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n");
    write_element(e, 0, &mut out);
    out
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn write_element(e: &Element, depth: usize, out: &mut String) {
    let pad = "    ".repeat(depth);
    out.push_str(&format!("{pad}<{}", e.name));
    for (name, value) in &e.attributes {
        out.push_str(&format!("\n{pad}    {name}=\"{}\"", escape(value)));
    }
    let children: Vec<&Node> =
        e.children.iter().filter(|n| !matches!(n, Node::Text(t) if t.trim().is_empty())).collect();
    if children.is_empty() {
        out.push_str(" />\n");
        return;
    }
    out.push_str(">\n");
    for n in children {
        match n {
            Node::Element(c) => write_element(c, depth + 1, out),
            Node::Text(t) => out.push_str(&format!("{pad}    {}\n", escape(t.trim()))),
        }
    }
    out.push_str(&format!("{pad}</{}>\n", e.name));
}

/// The permissions a manifest asks for.
pub fn permissions(e: &Element) -> Vec<String> {
    e.elements()
        .filter(|c| c.name == "uses-permission" || c.name == "uses-permission-sdk-23")
        .filter_map(|c| c.attribute("android:name").map(String::from))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use kompoz_api_index::xml::parse;

    #[test]
    fn libraries_merge_into_the_app() {
        let app = parse(
            r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android" xmlns:tools="http://schemas.android.com/tools">
  <uses-permission android:name="android.permission.INTERNET" />
  <application android:label="${kompozrLabel}">
    <activity android:name=".MainActivity"><meta-data android:name="dev.kompozr.library" android:value="${kompozrLibrary}" /></activity>
    <service android:name="dev.kompozr.notifications.KompozNotifications$JobService" tools:node="remove" />
  </application>
</manifest>"#,
        )
        .unwrap();
        let core = parse(
            r#"<manifest package="androidx.core"><uses-sdk android:minSdkVersion="14" />
  <uses-permission android:name="${applicationId}.DYNAMIC" /><uses-permission android:name="android.permission.INTERNET" />
  <application android:appComponentFactory="androidx.core.app.CoreComponentFactory" />
</manifest>"#,
        )
        .unwrap();
        let notifications = parse(
            r#"<manifest package="dev.kompozr.notifications"><application>
  <receiver android:name=".KompozNotifications$Receiver" android:exported="false" />
  <service android:name="dev.kompozr.notifications.KompozNotifications$JobService" />
  <provider android:name="androidx.startup.InitializationProvider" android:authorities="${applicationId}.androidx-startup" tools:node="merge">
    <meta-data android:name="a" android:value="androidx.startup" />
  </provider>
</application></manifest>"#,
        )
        .unwrap();
        let startup = parse(
            r#"<manifest package="androidx.startup"><application>
  <provider android:name="androidx.startup.InitializationProvider" android:authorities="${applicationId}.androidx-startup">
    <meta-data android:name="b" android:value="androidx.startup" />
  </provider>
</application></manifest>"#,
        )
        .unwrap();
        let libraries = vec![
            Library { package: "androidx.core".into(), manifest: core },
            Library { package: "dev.kompozr.notifications".into(), manifest: notifications },
            Library { package: "androidx.startup".into(), manifest: startup },
        ];
        let values = [("applicationId", "dev.app"), ("kompozrLabel", "App"), ("kompozrLibrary", "app")];
        let m = merge(&app, &libraries, &values).unwrap();
        let xml = to_xml(&m);
        assert_eq!(m.attribute("package"), Some("dev.app"));
        assert_eq!(permissions(&m), ["android.permission.INTERNET", "dev.app.DYNAMIC"]);
        assert!(xml.contains("android:name=\"dev.app.MainActivity\""));
        assert!(xml.contains("dev.kompozr.notifications.KompozNotifications$Receiver"));
        assert!(!xml.contains("JobService"));
        assert!(!xml.contains("tools:") && !xml.contains("uses-sdk") && !xml.contains("${"));
        assert!(xml.contains("android:appComponentFactory=\"androidx.core.app.CoreComponentFactory\""));
        assert_eq!(xml.matches("InitializationProvider").count(), 1);
        assert!(xml.contains("android:name=\"a\"") && xml.contains("android:name=\"b\""));
        assert!(xml.contains("android:label=\"App\""));
        assert!(
            merge(&parse("<manifest><application android:x=\"${nope}\" /></manifest>").unwrap(), &[], &values).is_err()
        );
        // (what it writes reads back the same)
        assert_eq!(to_xml(&parse(&xml).unwrap()), xml);
    }
}
