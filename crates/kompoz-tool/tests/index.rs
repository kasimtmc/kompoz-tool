//! `kompoz index check` as a library's author runs it, on libraries of the test's own (nothing built or
//! downloaded): a fragment that keeps the rules gets its summary and the command succeeds; a broken one gets each
//! problem as `<file>:<line>: <message>` and the command fails; a library without one is told where a library ships
//! it, and the command fails.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// A fragment that keeps the rules (KompozR's stand-in for a third party's library, example-charts', shortened).
const GOOD: &str = "kompoz-kotlin-index 1.3
crate\texample_charts
kotlin-package\tcom.example.charts\t
item\tLineChart\tLineChart\tFunction\tchart\t\t\tNone\t()\tKOMPOZABLE|NAMED
param\tpoints\tpoints\tVec<f32>\tnone\t\t0
param\tmodifier\tmodifier\tModifier\trust\tModifier\t0
package\tLineChart
outside\tLineChart\t
";

fn kompoz(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_kompoz"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap_or_else(|e| panic!("kompoz {args:?}: {e}"))
}

fn out(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn err(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

/// A library's folder: its Cargo.toml and, given one, its fragment.
fn library(place: &Path, name: &str, fragment: Option<&str>) -> PathBuf {
    let dir = place.join(name);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("Cargo.toml"), format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n")).unwrap();
    if let Some(text) = fragment {
        std::fs::create_dir_all(dir.join("kompoz-index")).unwrap();
        std::fs::write(dir.join("kompoz-index/kotlin.txt"), text).unwrap();
    }
    dir
}

#[test]
fn a_librarys_fragment_is_checked() {
    // (in the target directory: /tmp may be memory)
    let place = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/tmp")
        .join(format!("kompoz-index-command-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&place);
    std::fs::create_dir_all(&place).unwrap();

    // a good fragment: its summary, from the crate's folder and from a folder inside it
    let good = library(&place, "example-charts", Some(GOOD));
    let o = kompoz(&good, &["index", "check"]);
    assert!(o.status.success(), "{}{}", out(&o), err(&o));
    assert_eq!(
        out(&o),
        "kompoz-index/kotlin.txt: example_charts (format 1.3): 1 item, 1 name in 1 Kotlin package \
         (com.example.charts)\n"
    );
    assert!(kompoz(&good.join("src"), &["index", "check"]).status.success());
    let o = kompoz(&place, &["index", "check", "example-charts"]);
    assert!(out(&o).starts_with("example-charts/kompoz-index/kotlin.txt: example_charts"), "{}", out(&o));

    // a broken one: each problem on its line, and the command fails
    let broken = library(
        &place,
        "broken-charts",
        Some(&GOOD.replace("example_charts", "broken_charts").replace("package\tLineChart\n", "")),
    );
    let o = kompoz(&broken, &["index", "check"]);
    assert!(!o.status.success());
    assert_eq!(out(&o), "");
    let said = err(&o);
    let mut lines = said.lines();
    assert!(
        lines.next().unwrap().starts_with("kompoz-index/kotlin.txt:4: `LineChart` has no `package` record"),
        "{said}"
    );
    assert_eq!(lines.next(), Some("kompoz: index check: 1 problem in kompoz-index/kotlin.txt"), "{said}");

    // a missing one: where a library ships it, and the command fails
    let missing = library(&place, "plain-charts", None);
    let o = kompoz(&missing, &["index", "check"]);
    assert!(!o.status.success());
    assert!(
        err(&o).starts_with("kompoz: .: no Kotlin index fragment: a library ships it as kompoz-index/kotlin.txt"),
        "{}",
        err(&o)
    );

    // its help, and the tool's list of commands naming it
    let o = kompoz(&place, &["index", "check", "--help"]);
    assert!(o.status.success() && out(&o).starts_with("usage: kompoz index check"));
    assert!(out(&kompoz(&place, &["--help"])).contains("  index check "));
    let _ = std::fs::remove_dir_all(&place);
}
