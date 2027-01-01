//! `kompoz index check [<kotlin.txt | crate dir>]`: a library author's check of the Kotlin index fragment their
//! library ships, as KompozR's CI checks the fragments it writes and its stand-ins for other people's libraries
//! (`cargo xtask kotlin-index`). The checks are KompozR's own, kompoz-api-index's, strictly ([`Mode::Strict`]: the
//! format this tool's KompozR writes, an unknown kind of record an error):
//!
//! - `kompoz-index/kotlin.txt` (`fragment::check`): the format, every record, the packages it declares by the rules,
//!   and each of its names reachable (its `package` and `outside` records);
//! - the fragment's `crate` the crate's name as Rust says it (its `[lib]`'s name, else its package's with `_` for
//!   `-`), when the crate's Cargo.toml is found;
//! - `kompoz-index/docs.txt`, where the library has one (`docs::check`): it reads, and each `doc`, `param` and
//!   `default` is of an item of the fragment.
//!
//! Where the fragment is, as a library ships it (KompozR's docs/reference/en/libraries.md, "The Kotlin syntax"):
//! `kompoz-index/kotlin.txt` beside the crate's Cargo.toml. The argument is the fragment's file itself, a crate's
//! folder or its `kompoz-index/`; without one, the crate of the current folder (that folder's Cargo.toml, else the
//! nearest above it, as cargo finds it). Each problem is printed as `<file>:<line>: <message>` (the file as given,
//! or relative to the current folder) and the command fails; a fragment that keeps the rules gets one line of what
//! it has.

use kompoz_api_index::fragment::{self, Mode};
use std::path::{Path, PathBuf};

const USAGE: &str = "usage: kompoz index check [<kotlin.txt | crate dir | kompoz-index dir>]
checks: the Kotlin index fragment a library ships (kompoz-index/kotlin.txt beside its Cargo.toml; default: the current folder's crate), strictly as KompozR's CI does, and docs.txt beside it";

/// `kompoz index …` run in `cwd`.
pub fn run(cwd: &Path, args: &[&str]) -> Result<(), String> {
    match args {
        ["check"] => report(cwd, None),
        ["check", target] if !target.starts_with('-') => report(cwd, Some(Path::new(target))),
        ["--help" | "-h"] | ["check", "--help" | "-h"] => {
            println!("{USAGE}");
            Ok(())
        }
        _ => Err(USAGE.into()),
    }
}

/// The check run and printed: the summary on standard output, each problem on standard error.
fn report(cwd: &Path, target: Option<&Path>) -> Result<(), String> {
    let found = find(cwd, target)?;
    match check(cwd, &found)? {
        Ok(lines) => {
            for line in lines {
                println!("{line}");
            }
            Ok(())
        }
        Err(problems) => {
            for p in &problems {
                eprintln!("{p}");
            }
            let n = problems.len();
            Err(format!("index check: {n} problem{} in {}", if n == 1 { "" } else { "s" }, shown(cwd, &found.fragment)))
        }
    }
}

/// A library's files the check reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// The fragment, `kompoz-index/kotlin.txt`.
    pub fragment: PathBuf,
    /// Its documentation for the editors, `kompoz-index/docs.txt` beside it, where there is one.
    pub docs: Option<PathBuf>,
    /// The crate's Cargo.toml, where the fragment is in a crate's `kompoz-index/`.
    pub manifest: Option<PathBuf>,
}

/// The files of the library `target` names (see the module's documentation), relative paths read from `cwd`.
pub fn find(cwd: &Path, target: Option<&Path>) -> Result<Found, String> {
    let (dir, fragment) = match target {
        None => {
            let dir = cwd
                .ancestors()
                .find(|d| d.join("Cargo.toml").is_file())
                .ok_or_else(|| {
                    format!(
                        "no crate here: no Cargo.toml in {} or above it (name the library's folder or its \
                         {}/{})",
                        cwd.display(),
                        kompoz_api_index::DIR,
                        kompoz_api_index::KOTLIN
                    )
                })?
                .to_path_buf();
            let fragment = dir.join(kompoz_api_index::DIR).join(kompoz_api_index::KOTLIN);
            (Some(dir), fragment)
        }
        Some(target) => {
            let path = cwd.join(target);
            if path.is_file() {
                // (the fragment itself: in a crate's kompoz-index/, that crate's)
                let crate_dir = path
                    .parent()
                    .filter(|d| d.file_name().is_some_and(|n| n == kompoz_api_index::DIR))
                    .and_then(Path::parent)
                    .filter(|d| d.join("Cargo.toml").is_file())
                    .map(Path::to_path_buf);
                (crate_dir, path)
            } else if path.join("Cargo.toml").is_file() {
                let fragment = path.join(kompoz_api_index::DIR).join(kompoz_api_index::KOTLIN);
                (Some(path), fragment)
            } else if path.file_name().is_some_and(|n| n == kompoz_api_index::DIR) && path.is_dir() {
                let crate_dir = path.parent().filter(|d| d.join("Cargo.toml").is_file()).map(Path::to_path_buf);
                (crate_dir, path.join(kompoz_api_index::KOTLIN))
            } else if path.is_dir() {
                return Err(format!(
                    "{}: not a crate's folder (no Cargo.toml), nor its {}/",
                    target.display(),
                    kompoz_api_index::DIR
                ));
            } else {
                return Err(format!("{}: no such file or folder", target.display()));
            }
        }
    };
    if !fragment.is_file() {
        let place = dir.as_deref().unwrap_or(cwd);
        return Err(format!(
            "{}: no Kotlin index fragment: a library ships it as {}/{} beside its Cargo.toml (KompozR's \
             docs/reference/en/libraries.md, \"The Kotlin syntax\")",
            shown(cwd, place),
            kompoz_api_index::DIR,
            kompoz_api_index::KOTLIN
        ));
    }
    let docs = fragment.with_file_name(kompoz_api_index::DOCS);
    let docs = (fragment.file_name().is_some_and(|n| n == kompoz_api_index::KOTLIN) && docs.is_file()).then_some(docs);
    let manifest = dir.map(|d| d.join("Cargo.toml"));
    Ok(Found { fragment, docs, manifest })
}

/// The files checked: one line of what each has (`Ok`), or every problem found, each `<file>[:<line>]: …` (`Err`).
/// A file that can't be read is the outer error.
pub fn check(cwd: &Path, found: &Found) -> Result<Result<Vec<String>, Vec<String>>, String> {
    let read = |path: &Path| std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", shown(cwd, path)));
    let text = read(&found.fragment)?;
    let file = shown(cwd, &found.fragment);
    let mut lines = Vec::new();
    let mut problems = Vec::new();
    match fragment::check(&text, &file, Mode::Strict) {
        Ok(checked) => {
            if let Some(manifest) = &found.manifest
                && let Some(krate) = crate_name(&read(manifest)?)
                && krate != checked.krate
            {
                let line = text.lines().position(|l| l.split('\t').next() == Some("crate")).map_or(1, |i| i + 1);
                problems.push(format!("{file}:{line}: the crate is {krate} (its Cargo.toml's), not {}", checked.krate));
            }
            lines.push(summary(&file, &checked));
        }
        Err(found) => problems.extend(found),
    }
    if let Some(docs) = &found.docs {
        let docs_file = shown(cwd, docs);
        match kompoz_api_index::docs::check(&read(docs)?, &docs_file, Mode::Strict, Some(&text)) {
            Ok(d) => lines.push(format!(
                "{docs_file}: {}: documentation of {} item{} and {} type{}",
                d.krate,
                d.items.len(),
                plural(d.items.len()),
                d.types.len(),
                plural(d.types.len())
            )),
            Err(found) => problems.extend(found),
        }
    }
    Ok(if problems.is_empty() { Ok(lines) } else { Err(problems) })
}

/// What a fragment that keeps the rules has, in one line.
fn summary(file: &str, c: &fragment::Checked) -> String {
    let packages: Vec<String> = c
        .packages
        .iter()
        .map(|(package, module)| if module.is_empty() { package.clone() } else { format!("{package} ({module})") })
        .collect();
    format!(
        "{file}: {} (format {}): {} item{}, {} name{} in {} Kotlin package{} ({})",
        c.krate,
        c.format,
        c.items,
        plural(c.items),
        c.names,
        plural(c.names),
        packages.len(),
        plural(packages.len()),
        packages.join(", ")
    )
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

/// The crate's name as Rust says it, of its Cargo.toml's text: `[lib] name`, else `[package] name` with `_` for
/// `-`. None for a manifest without a package (a workspace's) or one that doesn't parse (cargo says why).
fn crate_name(manifest: &str) -> Option<String> {
    let doc: toml_edit::DocumentMut = manifest.parse().ok()?;
    let lib = doc.get("lib").and_then(|l| l.get("name")).and_then(|n| n.as_str());
    let package = doc.get("package").and_then(|p| p.get("name")).and_then(|n| n.as_str());
    lib.or(package).map(|n| n.replace('-', "_"))
}

/// `path` as the user reads it: relative to `cwd` when under it.
fn shown(cwd: &Path, path: &Path) -> String {
    match path.strip_prefix(cwd) {
        Ok(rel) if !rel.as_os_str().is_empty() => rel.display().to_string(),
        Ok(_) => ".".into(),
        Err(_) => path.display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A third party's fragment that keeps the rules (KompozR's stand-in for one, example-charts', shortened).
    const GOOD: &str = "kompoz-kotlin-index 1.3
# example-charts' API for KompozR's Kotlin syntax, written by hand.
crate\texample_charts
kotlin-package\tcom.example.charts\t
kotlin-package\tcom.example.charts.axis\taxis
item\tAxisStyle\tAxisStyle\tFunction\taxis\t\t\tNone\tAxisStyle\tNAMED|REACHABLE
param\tticks\tticks\ti32\trust\t5\t0
item\tLineChart\tLineChart\tFunction\tchart\t\t\tNone\t()\tKOMPOZABLE|NAMED
param\tpoints\tpoints\tVec<f32>\tnone\t\t0
param\tmodifier\tmodifier\tModifier\trust\tModifier\t0
item\tdescribe\tdescribe\tMethod\taxis\tAxisStyle\t\tRef\tString\tREACHABLE
copy\tAxisStyle
package\tAxisStyle
package\tLineChart
package\tdescribe
outside\tAxisStyle\taxis
outside\tLineChart\t
";

    const DOCS: &str = "kompoz-docs-index 1.1
crate\texample_charts
doc\tchart\t\tLineChart\tA line chart of `points`.
param\tpoints\tthe values charted, in order
type\taxis\tAxisStyle\tHow an axis is drawn.
";

    fn temp(name: &str) -> PathBuf {
        // (in the target directory: /tmp may be memory)
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/tmp")
            .join(format!("kompoz-index-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A library's folder: its Cargo.toml (package `name`) and, given one, its fragment and docs.
    fn library(root: &Path, name: &str, fragment: Option<&str>, docs: Option<&str>) -> PathBuf {
        let dir = root.join(name);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("Cargo.toml"), format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n")).unwrap();
        let index = dir.join(kompoz_api_index::DIR);
        if let Some(text) = fragment {
            std::fs::create_dir_all(&index).unwrap();
            std::fs::write(index.join(kompoz_api_index::KOTLIN), text).unwrap();
        }
        if let Some(text) = docs {
            std::fs::create_dir_all(&index).unwrap();
            std::fs::write(index.join(kompoz_api_index::DOCS), text).unwrap();
        }
        dir
    }

    fn run_check(cwd: &Path, target: Option<&str>) -> Result<Result<Vec<String>, Vec<String>>, String> {
        let found = find(cwd, target.map(Path::new))?;
        check(cwd, &found)
    }

    #[test]
    fn a_good_fragment_is_summed_up() {
        let root = temp("good");
        let lib = library(&root, "example-charts", Some(GOOD), Some(DOCS));
        let expected = [
            "kompoz-index/kotlin.txt: example_charts (format 1.3): 3 items, 3 names in 2 Kotlin packages \
             (com.example.charts, com.example.charts.axis (axis))"
                .to_string(),
            "kompoz-index/docs.txt: example_charts: documentation of 1 item and 1 type".to_string(),
        ];
        // the crate's folder as the current one, and from a folder inside it (the nearest Cargo.toml above)
        assert_eq!(run_check(&lib, None).unwrap().unwrap(), expected);
        let shown_from_src = run_check(&lib.join("src"), None).unwrap().unwrap();
        assert!(
            shown_from_src[0]
                .starts_with(&format!("{}: example_charts", lib.join("kompoz-index/kotlin.txt").display()))
        );
        // named: the crate's folder, its kompoz-index/, the file itself
        let lines = run_check(&root, Some("example-charts")).unwrap().unwrap();
        assert!(lines[0].starts_with("example-charts/kompoz-index/kotlin.txt: example_charts (format 1.3)"));
        assert_eq!(lines.len(), 2);
        assert_eq!(run_check(&root, Some("example-charts/kompoz-index")).unwrap().unwrap(), lines);
        assert_eq!(run_check(&root, Some("example-charts/kompoz-index/kotlin.txt")).unwrap().unwrap(), lines);
        // a fragment without docs.txt: its line alone
        let bare = library(&root, "bare-charts", Some(&GOOD.replace("example_charts", "bare_charts")), None);
        assert_eq!(run_check(&bare, None).unwrap().unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_broken_fragment_gives_each_problem_on_its_line() {
        let root = temp("broken");
        // a free function without its package and outside records (no import names it, the generated Rust can't)
        let broken = GOOD.replace("package\tLineChart\n", "").replace("outside\tLineChart\t\n", "");
        let lib = library(&root, "example-charts", Some(&broken), None);
        let problems = run_check(&lib, None).unwrap().unwrap_err();
        assert!(!problems.is_empty());
        for p in &problems {
            assert!(p.starts_with("kompoz-index/kotlin.txt:8: "), "{p}");
            assert!(p.contains("LineChart"), "{p}");
        }
        // a record that doesn't read, and a format other than the one KompozR writes (strict)
        let lib = library(
            &root,
            "bad-record",
            Some(&GOOD.replace("example_charts", "bad_record").replace("NAMED|REACHABLE", "NAMED|FROBNICATED")),
            None,
        );
        let problems = run_check(&lib, None).unwrap().unwrap_err();
        assert!(problems[0].starts_with("kompoz-index/kotlin.txt:6: "), "{problems:?}");
        let old =
            GOOD.replace("kompoz-kotlin-index 1.3", "kompoz-kotlin-index 1.1").replace("example_charts", "old_format");
        let lib = library(&root, "old-format", Some(&old), None);
        assert!(!run_check(&lib, None).unwrap().unwrap_err().is_empty());
        // the fragment's crate not the crate's name
        let lib = library(&root, "other-name", Some(GOOD), None);
        let problems = run_check(&lib, None).unwrap().unwrap_err();
        assert_eq!(
            problems,
            ["kompoz-index/kotlin.txt:3: the crate is other_name (its Cargo.toml's), not example_charts"]
        );
        // docs.txt of an item the fragment hasn't
        let docs = DOCS.replace("LineChart", "BarChart");
        let lib = library(&root, "example-charts", Some(GOOD), Some(&docs));
        let problems = run_check(&lib, None).unwrap().unwrap_err();
        assert!(problems.iter().all(|p| p.starts_with("kompoz-index/docs.txt:")), "{problems:?}");
        assert!(!problems.is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_missing_fragment_says_where_a_library_ships_it() {
        let root = temp("missing");
        let lib = library(&root, "no-index", None, None);
        let e = run_check(&lib, None).unwrap_err();
        assert!(e.starts_with(".: no Kotlin index fragment: a library ships it as kompoz-index/kotlin.txt"), "{e}");
        let e = run_check(&root, Some("no-index")).unwrap_err();
        assert!(e.starts_with("no-index: no Kotlin index fragment"), "{e}");
        let e = run_check(&root, Some("nowhere")).unwrap_err();
        assert_eq!(e, "nowhere: no such file or folder");
        std::fs::create_dir_all(root.join("plain")).unwrap();
        assert!(run_check(&root, Some("plain")).unwrap_err().starts_with("plain: not a crate's folder"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn arguments() {
        let root = temp("arguments");
        assert!(run(&root, &["check", "--help"]).is_ok());
        assert!(run(&root, &["--help"]).is_ok());
        assert!(run(&root, &["frobnicate"]).unwrap_err().starts_with("usage: kompoz index check"));
        assert!(run(&root, &["check", "a", "b"]).is_err());
        assert!(run(&root, &["check", "--frobnicate"]).is_err());
        let lib = library(&root, "example-charts", Some(&GOOD.replace("package\tLineChart\n", "")), None);
        assert_eq!(run(&lib, &["check"]).unwrap_err(), "index check: 1 problem in kompoz-index/kotlin.txt");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_crates_name_as_rust_says_it() {
        assert_eq!(crate_name("[package]\nname = \"example-charts\"\n").as_deref(), Some("example_charts"));
        assert_eq!(crate_name("[package]\nname = \"a-b\"\n[lib]\nname = \"charts\"\n").as_deref(), Some("charts"));
        assert_eq!(crate_name("[workspace]\nmembers = []\n"), None);
    }
}
