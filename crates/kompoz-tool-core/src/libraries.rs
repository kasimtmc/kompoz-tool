//! The umbrella crate's table of libraries (`libraries.txt` beside `kompoz`'s manifest: which library and feature
//! each of KompozR's crates is, the prelude's picks of the names several crates have), as the tool reads it from the
//! app's own `kompoz` (where cargo put it: a path, a Git checkout, the registry). KompozR's `cargo xtask
//! kotlin-index` writes and checks the table; this is the reader of its format.
//!
//! ```text
//! library <name> <feature | -> <crate>…      a library: its umbrella feature (`-`: the core's) and its crates
//! pick <name> <crate> <path>                 the prelude's pick of a name several crates have
//! none <name>                                a name of the catalogs that is no prelude's item
//! only <name> <crate>                        a name only one crate's prelude has as an item
//! icon-theme <Theme> <feature> [core]        a Material icon theme, its feature, whether `icons` has its core set
//! ```

use std::collections::BTreeSet;
use std::path::Path;

/// The table's file, beside the umbrella's manifest.
pub const FILE: &str = "libraries.txt";
/// Its place in a KompozR checkout.
pub const TABLE: &str = "crates/core/kompoz/libraries.txt";

/// A library of the table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Library {
    pub name: String,
    /// The umbrella's feature enabling it; `None` for the core.
    pub feature: Option<String>,
    pub crates: Vec<String>,
}

/// A pick of the prelude.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pick {
    pub name: String,
    pub krate: String,
    /// Its path in the crate (`draw::Canvas`).
    pub path: String,
}

/// An icon theme of the table: its Kotlin name (`Outlined`), the umbrella's feature having every icon of it, and
/// whether the `icons` library has the core set's icons of it (`Filled`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IconTheme {
    pub theme: String,
    pub feature: String,
    pub core: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Table {
    pub libraries: Vec<Library>,
    /// Material's icon themes (`icon-theme` lines).
    pub icon_themes: Vec<IconTheme>,
    pub picks: Vec<Pick>,
    /// The names the packages' catalogs have that no crate's prelude has as an item (a method's, a variant's, a
    /// private module's): never the prelude's.
    pub nones: Vec<String>,
    /// The names several crates' packages have that only one crate's prelude has as a Rust item of that name (the
    /// others' Kotlin name is another Rust one's: Material 3's `WindowSizeClass` is `Material3WindowSizeClass`):
    /// (name, crate). Not a pick: Kotlin's files go on naming theirs by their imports.
    pub onlys: Vec<(String, String)>,
}

impl Table {
    pub fn parse(text: &str) -> Result<Table, String> {
        let mut t = Table::default();
        for (n, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let words: Vec<&str> = line.split_whitespace().collect();
            match words[..] {
                ["library", name, feature, ref crates @ ..] if !crates.is_empty() => t.libraries.push(Library {
                    name: name.to_string(),
                    feature: (feature != "-").then(|| feature.to_string()),
                    crates: crates.iter().map(|c| c.to_string()).collect(),
                }),
                ["pick", name, krate, path] => {
                    t.picks.push(Pick { name: name.to_string(), krate: krate.to_string(), path: path.to_string() })
                }
                ["none", name] => t.nones.push(name.to_string()),
                ["only", name, krate] => t.onlys.push((name.to_string(), krate.to_string())),
                ["icon-theme", theme, feature, ref rest @ ..] if matches!(rest, [] | ["core"]) => t
                    .icon_themes
                    .push(IconTheme { theme: theme.to_string(), feature: feature.to_string(), core: !rest.is_empty() }),
                _ => {
                    return Err(format!(
                        "{TABLE}:{}: neither `library …`, `pick …`, `none …`, `only …` nor `icon-theme …`: {line}",
                        n + 1
                    ));
                }
            }
        }
        let mut seen = BTreeSet::new();
        for k in t.libraries.iter().flat_map(|l| &l.crates) {
            if !seen.insert(k) {
                return Err(format!("{TABLE}: the crate {k} is in two libraries"));
            }
        }
        let mut names = BTreeSet::new();
        for n in t.picks.iter().map(|p| &p.name).chain(&t.nones).chain(t.onlys.iter().map(|(n, _)| n)) {
            if !names.insert(n) {
                return Err(format!("{TABLE}: `{n}` is picked twice"));
            }
        }
        Ok(t)
    }

    pub fn library_of(&self, krate: &str) -> Option<&Library> {
        self.libraries.iter().find(|l| l.crates.iter().any(|c| c == krate))
    }
}

impl Table {
    /// The table of the umbrella crate in `dir` (its `libraries.txt`).
    pub fn of_umbrella(dir: &Path) -> Result<Table, String> {
        let path = dir.join(FILE);
        Table::parse(&std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?)
    }

    /// The library whose umbrella feature is `feature`.
    pub fn by_feature(&self, feature: &str) -> Option<&Library> {
        self.libraries.iter().find(|l| l.feature.as_deref() == Some(feature))
    }

    /// The library named `name` (`media`, `core`).
    pub fn by_name(&self, name: &str) -> Option<&Library> {
        self.libraries.iter().find(|l| l.name == name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_read() {
        let table = Table::parse(
            "# KompozR's libraries\nlibrary core - kompoz kompoz-ui\nlibrary media media kompoz-media kompoz-video\n\
             pick Canvas kompoz-ui draw::Canvas\nnone remember\nonly WindowSizeClass kompoz-material3\n\
             icon-theme Filled icons core\nicon-theme Outlined icons-outlined\n",
        )
        .unwrap();
        assert_eq!(table.library_of("kompoz-video").map(|l| l.name.as_str()), Some("media"));
        assert_eq!(table.by_feature("media").map(|l| l.crates.len()), Some(2));
        assert_eq!(table.by_name("core").and_then(|l| l.feature.clone()), None);
        assert_eq!(table.icon_themes.len(), 2);
        assert!(Table::parse("library a b c\nlibrary d e c\n").is_err());
        assert!(Table::parse("frobnicate\n").is_err());
    }

    #[test]
    fn a_checkouts_table_is_read() {
        let Some(root) = crate::framework::checkout_for_tests() else { return };
        let table = Table::parse(&std::fs::read_to_string(root.join(TABLE)).unwrap()).unwrap();
        assert!(table.by_name("core").is_some() && table.by_feature("media").is_some());
    }
}
