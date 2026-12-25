//! `kompoz index check [<dir>]…`: a library's index fragment for KompozR's Kotlin syntax (`kompoz-index/kotlin.txt`
//! beside its manifest) checked, as KompozR's CI checks its own: the format and every record, the Kotlin packages
//! it declares (`kotlin-package`: its own reverse domain, none of KompozR's, Compose's, Kotlin's or Android's), and
//! that each name an app writes alone says where it is (its `package` and `outside` records). The check is
//! KompozR's own (`kompoz_api_index::fragment::check`, the fragments' one parser): the tool keeps no copy of the
//! format. It reads as a reader: a fragment of a newer minor format than this tool knows is checked without its new
//! kinds of record, which are listed.
//!
//! And the fragment `kompoz new --library --kotlin-package <package>` starts a library with ([`starter`]).

use kompoz_api_index::fragment::{self, Mode};
use std::path::{Path, PathBuf};

const USAGE: &str = "usage: kompoz index check [<library's folder>]...";

/// `kompoz index …` run in `cwd`.
pub fn run(cwd: &Path, args: &[&str]) -> Result<(), String> {
    match args {
        ["check", rest @ ..] if rest.iter().all(|a| !a.starts_with('-')) => {
            let dirs: Vec<PathBuf> =
                if rest.is_empty() { vec![cwd.to_path_buf()] } else { rest.iter().map(|d| cwd.join(d)).collect() };
            let mut problems = 0;
            for dir in &dirs {
                match check(dir) {
                    Ok(report) => println!("{report}"),
                    Err(errors) => {
                        problems += errors.len();
                        for e in errors {
                            eprintln!("error: {e}");
                        }
                    }
                }
            }
            if problems == 0 { Ok(()) } else { Err(format!("kompoz index check: {problems} problem(s)")) }
        }
        ["--help" | "-h"] => {
            println!("{USAGE}");
            Ok(())
        }
        _ => Err(USAGE.into()),
    }
}

/// The crate a package's library is, as Rust names it: its `[lib] name`, else its package's name with `_` for `-`.
fn crate_of(dir: &Path) -> Result<String, String> {
    let path = dir.join("Cargo.toml");
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let manifest: toml_edit::DocumentMut = text.parse().map_err(|e| format!("{}: {e}", path.display()))?;
    let lib = manifest.get("lib").and_then(|l| l.get("name")).and_then(|n| n.as_str());
    let package = manifest.get("package").and_then(|p| p.get("name")).and_then(|n| n.as_str());
    match lib.or(package) {
        Some(name) => Ok(name.replace('-', "_")),
        None => Err(format!("{}: no package name", path.display())),
    }
}

/// The Kotlin fragment of the library in `dir` checked: what it has, in a line or two, or each problem with its
/// file and line.
pub fn check(dir: &Path) -> Result<String, Vec<String>> {
    let path = dir.join(kompoz_api_index::DIR).join(kompoz_api_index::KOTLIN);
    let file = path.display().to_string();
    let text = std::fs::read_to_string(&path).map_err(|e| {
        vec![format!(
            "{file}: {e} (a library's index fragment for the Kotlin syntax: KompozR's docs/reference/en/libraries.md)"
        )]
    })?;
    let checked = fragment::check(&text, &file, Mode::Reader)?;
    let krate = crate_of(dir).map_err(|e| vec![e])?;
    if checked.krate != krate {
        return Err(vec![format!(
            "{file}: its `crate` record says `{}`, the package's library is `{krate}`",
            checked.krate
        )]);
    }
    let packages: Vec<&str> = checked.packages.iter().map(|(package, _)| package.as_str()).collect();
    let mut report = format!(
        "index: {krate}: format {}, {} ({}), {} item(s), {} name(s)",
        checked.format,
        if packages.len() == 1 {
            "1 Kotlin package".to_string()
        } else {
            format!("{} Kotlin packages", packages.len())
        },
        packages.join(", "),
        checked.items,
        checked.names,
    );
    if !checked.skipped.is_empty() {
        let kinds: Vec<String> = checked.skipped.iter().map(|s| format!("line {} `{}`", s.line, s.kind)).collect();
        report.push_str(&format!(
            "\nindex: {} record(s) of kinds this tool doesn't know, left unchecked ({}): a newer `kompoz` checks them",
            kinds.len(),
            kinds.join(", ")
        ));
    }
    Ok(report)
}

/// The fragment a new library starts with: its crate, its Kotlin package and its one composable, `Greeting(name:
/// String, modifier: Modifier = Modifier)` at the crate's root (the library template's). An error where `package`
/// isn't one a library may declare.
pub fn starter(krate: &str, package: &str) -> Result<String, String> {
    let records: [&[&str]; 7] = [
        &["crate", krate],
        &["kotlin-package", package, ""],
        &["item", "Greeting", "Greeting", "Function", "", "", "", "None", "()", "KOMPOZABLE|NAMED|REACHABLE"],
        &["param", "name", "name", "String", "none", "", "0"],
        &["param", "modifier", "modifier", "Modifier", "rust", "Modifier", "0"],
        &["package", "Greeting"],
        &["outside", "Greeting", ""],
    ];
    let mut text = format!(
        "{}\n# {krate}'s API for KompozR's Kotlin syntax: what a `.kr` file of an app that depends on this library may\n\
         # name. One `item` (with its `param`s), one `package` and one `outside` record for each public name; fields are\n\
         # separated by tabs. `kompoz index check` checks it. The format: KompozR's crates/core/kompoz-api-index/src/lib.rs.\n",
        fragment::header(fragment::FORMAT)
    );
    for record in records {
        let fields: Vec<String> = record.iter().map(|f| kompoz_api_index::escape(f).into_owned()).collect();
        text.push_str(&fields.join("\t"));
        text.push('\n');
    }
    match fragment::check(&text, "kotlin.txt", Mode::Strict) {
        Ok(_) => Ok(text),
        Err(errors) => Err(format!("--kotlin-package {package}: {}", errors.join("; "))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library(name: &str, fragment: Option<&str>) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("kompoz-index-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(kompoz_api_index::DIR)).unwrap();
        std::fs::write(dir.join("Cargo.toml"), "[package]\nname = \"calendar-kompoz\"\nversion = \"0.1.0\"\n").unwrap();
        if let Some(text) = fragment {
            std::fs::write(dir.join(kompoz_api_index::DIR).join(kompoz_api_index::KOTLIN), text).unwrap();
        }
        dir
    }

    #[test]
    fn a_new_librarys_fragment_keeps_the_rules() {
        let text = starter("calendar_kompoz", "com.example.calendar").unwrap();
        assert!(text.starts_with("kompoz-kotlin-index 1.1\n"), "{text}");
        assert!(text.contains("\nkotlin-package\tcom.example.calendar\t\n"), "{text}");
        let dir = library("starter", Some(&text));
        let report = check(&dir).unwrap();
        assert!(
            report.contains("calendar_kompoz") && report.contains("1 Kotlin package (com.example.calendar)"),
            "{report}"
        );
        // (KompozR's, Compose's and Kotlin's packages, and what isn't a package's name)
        for package in ["dev.kompozr.calendar", "androidx.compose.calendar", "kotlin.calendar", "Calendar", "calendar"]
        {
            let e = starter("calendar_kompoz", package).unwrap_err();
            assert!(e.starts_with(&format!("--kotlin-package {package}: ")), "{e}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_fragments_problems_are_told_with_their_lines() {
        let said = |name: &str, fragment: &str| {
            let dir = library(name, Some(fragment));
            let errors = check(&dir).unwrap_err();
            std::fs::remove_dir_all(dir).unwrap();
            errors.join("\n")
        };
        // (a package of KompozR's claimed; a name without its `outside` record; another crate's fragment)
        let claimed = said(
            "claimed",
            "kompoz-kotlin-index 1.1\ncrate\tcalendar_kompoz\nkotlin-package\tdev.kompozr.calendar\t\n",
        );
        assert!(claimed.contains("kotlin.txt:3: ") && claimed.contains("dev.kompozr"), "{claimed}");
        let lost = said(
            "lost",
            "kompoz-kotlin-index 1.1\ncrate\tcalendar_kompoz\nkotlin-package\tcom.example.calendar\t\npackage\tCalendar\n",
        );
        assert!(lost.contains("`Calendar`") && lost.contains("outside"), "{lost}");
        let other =
            said("other", "kompoz-kotlin-index 1.1\ncrate\tother_crate\nkotlin-package\tcom.example.calendar\t\n");
        assert!(other.contains("`other_crate`") && other.contains("`calendar_kompoz`"), "{other}");
        let none = library("none", None);
        assert!(check(&none).unwrap_err()[0].contains("kotlin.txt"));
        std::fs::remove_dir_all(none).unwrap();
        // (a newer minor's new kind of record: left unchecked, said; a newer major: not read)
        let newer = library(
            "newer",
            Some(
                "kompoz-kotlin-index 1.9\ncrate\tcalendar_kompoz\nkotlin-package\tcom.example.calendar\t\nsealed\tA\tB\n",
            ),
        );
        let report = check(&newer).unwrap();
        assert!(
            report.contains("1 record(s) of kinds this tool doesn't know") && report.contains("line 4 `sealed`"),
            "{report}"
        );
        std::fs::remove_dir_all(newer).unwrap();
        let major = said("major", "kompoz-kotlin-index 2\ncrate\tcalendar_kompoz\n");
        assert!(major.contains("newer than"), "{major}");
    }
}
