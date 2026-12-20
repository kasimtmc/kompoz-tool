//! `kompoz check [-p <package> | <dir>]… [-- <cargo check's arguments>…]`: each package's `cargo check` with
//! rustc's errors and warnings on its Kotlin's lines (`.kt` files, `kompoz! { … }` blocks), printed as rustc prints
//! them with the Kotlin's file:line:col and the Rust's place as a note. The work is kompoz-lsp's (`kompoz-lsp
//! --check`: the language server's shadow project and its source map, the same mapping its diagnostics use), run
//! here once per package (lsp.rs: which kompoz-lsp); the command fails when any package has errors.

use std::path::Path;

/// The packages (each `kompoz-lsp --check`'s arguments: `-p NAME`, a directory, none for the working directory's)
/// and cargo's arguments of the task's.
fn parse<'a>(args: &[&'a str]) -> Result<(Vec<Vec<String>>, Vec<&'a str>), String> {
    let split = args.iter().position(|a| *a == "--").unwrap_or(args.len());
    let (ours, cargo_args) = (&args[..split], args.get(split + 1..).unwrap_or(&[]));
    let mut packages: Vec<Vec<String>> = Vec::new();
    let mut i = 0;
    while i < ours.len() {
        match ours[i] {
            "-p" | "--package" => {
                let name = ours.get(i + 1).ok_or("kompoz check: -p takes a package")?;
                packages.push(vec!["-p".into(), name.to_string()]);
                i += 2;
            }
            a if a.starts_with('-') => return Err(format!("kompoz check: unknown option {a}\n{USAGE}")),
            dir => {
                packages.push(vec![dir.to_string()]);
                i += 1;
            }
        }
    }
    if packages.is_empty() {
        // (the working directory's package)
        packages.push(Vec::new());
    }
    Ok((packages, cargo_args.to_vec()))
}

/// `kompoz check …` run in `cwd`.
pub fn run(cwd: &Path, args: &[&str]) -> Result<(), String> {
    let (packages, cargo_args) = parse(args)?;
    let lsp = crate::lsp::find(cwd)?;
    let mut failed = Vec::new();
    for p in &packages {
        let status = lsp
            .command()
            .current_dir(cwd)
            .arg("--check")
            .args(p)
            .arg("--")
            .args(&cargo_args)
            .status()
            .map_err(|e| format!("cargo: {e}"))?;
        if !status.success() {
            failed.push(if p.is_empty() { ".".to_string() } else { p.join(" ") });
        }
    }
    if failed.is_empty() { Ok(()) } else { Err(format!("kompoz check: errors in {}", failed.join(", "))) }
}

const USAGE: &str = "usage: kompoz check [-p <package> | <dir>]... [-- <cargo check's arguments>...]";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packages_and_cargos_arguments() {
        let (p, c) = parse(&["-p", "counter-kotlin", "examples/counter", "--", "--offline", "-j3"]).unwrap();
        assert_eq!(p, [vec!["-p".to_string(), "counter-kotlin".into()], vec!["examples/counter".into()]]);
        assert_eq!(c, ["--offline", "-j3"]);
        let (p, c) = parse(&[]).unwrap();
        assert_eq!((p, c.len()), (vec![Vec::<String>::new()], 0));
        assert!(parse(&["--frobnicate"]).is_err());
        assert!(parse(&["-p"]).is_err());
    }
}
