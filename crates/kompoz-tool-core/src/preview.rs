//! `kompoz preview`: a program's previews (kompoz-preview's `#[preview]`s, Kotlin's `@Preview`s) listed, opened in
//! a window, or drawn into PNGs. The program is built first (any of a package's binaries links its crates' previews;
//! kompoz-platform's app entry shows them: its app/preview.rs). The program's package is the current folder's, one
//! of the workspace here (`-p <package>`), or any app crate by its manifest (`--manifest-path <Cargo.toml>`, built in
//! its own workspace): [`crate::project`]. Below, `-p <package>` stands for any of them.
//!
//! ```text
//! kompoz preview -p <package> [--bin <name>] [--release]
//!     the previews listed, numbered; on a terminal, the one whose number is typed opened
//! kompoz preview -p <package> [--bin <name>] list
//!     the previews listed (id, name, group, file:line, size)
//! kompoz preview -p <package> [--bin <name>] <preview> [--headless]
//!     the preview `<preview>` names (its id, its function's name or path, its display name, its name) in a window
//!     (KOMPOZ_PREVIEW)
//! kompoz preview -p <package> [--bin <name>] render <dir> [--file <source>] [--scale <px per dp>]
//!     the previews (those of a source file) drawn headless into <dir> as PNGs, with previews.tsv
//!     (KOMPOZ_PREVIEW_RENDER)
//! ```

use crate::project::AppCrate;
use crate::web::artifact;
use std::io::{BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const USAGE: &str = "usage: kompoz preview [-p <package> | --manifest-path <Cargo.toml>] [--bin <name>] \
                     [--release] [list | <preview> [--headless] | render <dir> [--file <source>] \
                     [--scale <px per dp>]]";

#[derive(Default, Debug, PartialEq)]
struct Options {
    package: Option<String>,
    manifest: Option<PathBuf>,
    bin: Option<String>,
    release: bool,
    headless: bool,
    file: Option<String>,
    scale: Option<String>,
    free: Vec<String>,
}

fn parse(args: &[&str]) -> Result<Options, String> {
    let mut o = Options::default();
    let mut it = args.iter().copied();
    while let Some(arg) = it.next() {
        let mut value = || it.next().map(str::to_string).ok_or(format!("preview: {arg} wants a value"));
        match arg {
            "-p" | "--package" => o.package = Some(value()?),
            "--manifest-path" => o.manifest = Some(PathBuf::from(value()?)),
            "--bin" => o.bin = Some(value()?),
            "--release" => o.release = true,
            "--headless" => o.headless = true,
            "--file" => o.file = Some(value()?),
            "--scale" => o.scale = Some(value()?),
            other if other.starts_with("--") => return Err(format!("preview: {other}?\n{USAGE}")),
            other => o.free.push(other.to_string()),
        }
    }
    Ok(o)
}

/// The program's build (in its app crate's workspace).
fn build_command(app: &AppCrate, o: &Options) -> Command {
    let mut cargo = app.cargo("build");
    cargo.arg("--message-format=json-render-diagnostics").stdout(Stdio::piped()).stderr(Stdio::inherit());
    if let Some(bin) = &o.bin {
        cargo.args(["--bin", bin]);
    }
    if o.release {
        cargo.arg("--release");
    }
    cargo
}

/// The program built; its path.
fn build(cwd: &Path, o: &Options) -> Result<PathBuf, String> {
    let app = AppCrate::find(o.package.as_deref(), o.manifest.as_deref(), cwd)
        .map_err(|e| format!("preview: {e}\n{USAGE}"))?;
    artifact(build_command(&app, o), "preview: the build")
}

/// The program's previews as it lists them: (id, display name, the rest of its line).
fn list(program: &Path) -> Result<Vec<(String, String, String)>, String> {
    let out = Command::new(program)
        .env("KOMPOZ_PREVIEW_LIST", "1")
        .stderr(Stdio::inherit())
        .output()
        .map_err(|e| format!("{}: {e}", program.display()))?;
    if !out.status.success() {
        return Err(format!("{}: {}", program.display(), out.status));
    }
    Ok(String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            (f.len() >= 7).then(|| {
                let size = match (f[5], f[6]) {
                    ("-1", "-1") => String::new(),
                    (w, "-1") => format!(" {w}dp wide"),
                    ("-1", h) => format!(" {h}dp high"),
                    (w, h) => format!(" {w}×{h}dp"),
                };
                let group = if f[2].is_empty() { String::new() } else { format!(" [{}]", f[2]) };
                (f[0].to_string(), f[1].to_string(), format!("{}:{}{group}{size}", f[3], f[4]))
            })
        })
        .collect())
}

/// The preview `name` shown by the program (its window, or headless).
fn open(program: &Path, name: &str, headless: bool) -> Result<(), String> {
    let mut command = Command::new(program);
    command.env("KOMPOZ_PREVIEW", name);
    if headless {
        command.env("KOMPOZ_HEADLESS", "1");
    }
    let status = command.status().map_err(|e| format!("{}: {e}", program.display()))?;
    if status.success() { Ok(()) } else { Err(format!("preview {name}: {status}")) }
}

/// `kompoz preview …` run in `cwd`.
pub fn run(cwd: &Path, args: &[&str]) -> Result<(), String> {
    let o = parse(args)?;
    let program = build(cwd, &o)?;
    match o.free.first().map(String::as_str) {
        Some("list") => {
            for (id, display, at) in list(&program)? {
                println!("{id}\t{display}\t{at}");
            }
            Ok(())
        }
        Some("render") => {
            let dir = o.free.get(1).ok_or(format!("preview render: into which directory?\n{USAGE}"))?;
            let mut command = Command::new(&program);
            command.env("KOMPOZ_PREVIEW_RENDER", dir);
            if let Some(file) = &o.file {
                command.env("KOMPOZ_PREVIEW_FILE", file);
            }
            if let Some(scale) = &o.scale {
                command.env("KOMPOZ_PREVIEW_SCALE", scale);
            }
            let status = command.status().map_err(|e| format!("{}: {e}", program.display()))?;
            let index = Path::new(dir).join("previews.tsv");
            for line in std::fs::read_to_string(&index).unwrap_or_default().lines() {
                let f: Vec<&str> = line.split('\t').collect();
                if f.len() >= 8 {
                    println!("{}: {} ({}×{} px) {}", f[0], Path::new(dir).join(f[4]).display(), f[5], f[6], f[7]);
                }
            }
            if status.success() { Ok(()) } else { Err(format!("preview render: {status}")) }
        }
        Some(name) => open(&program, name, o.headless),
        None => {
            let previews = list(&program)?;
            if previews.is_empty() {
                println!("no previews in {} (#[preview] on a composable, Kotlin's @Preview)", program.display());
                return Ok(());
            }
            for (i, (_, display, at)) in previews.iter().enumerate() {
                println!("{:>3}  {display}  ({at})", i + 1);
            }
            if !std::io::stdin().is_terminal() {
                return Ok(());
            }
            print!("open which (a number; nothing: none)? ");
            let _ = std::io::stdout().flush();
            let mut line = String::new();
            std::io::stdin().lock().read_line(&mut line).map_err(|e| format!("preview: {e}"))?;
            match line.trim().parse::<usize>() {
                Ok(n) if (1..=previews.len()).contains(&n) => open(&program, &previews[n - 1].0, o.headless),
                _ if line.trim().is_empty() => Ok(()),
                _ => Err(format!("preview: {}: not one of 1–{}", line.trim(), previews.len())),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_as_written() {
        let o = parse(&["-p", "showcase", "render", "out", "--file", "src/a.rs", "--scale", "2"]).unwrap();
        assert_eq!(o.package.as_deref(), Some("showcase"));
        assert_eq!(o.free, ["render", "out"]);
        assert_eq!((o.file.as_deref(), o.scale.as_deref()), (Some("src/a.rs"), Some("2")));
        assert!(parse(&["--nope"]).is_err());
        let o = parse(&["--manifest-path", "../my-app/Cargo.toml", "list"]).unwrap();
        assert_eq!(
            (o.manifest, o.package, o.free),
            (Some(PathBuf::from("../my-app/Cargo.toml")), None, vec!["list".into()])
        );
    }

    /// An app crate elsewhere: its program built in its own workspace, of its own manifest.
    #[test]
    fn an_app_elsewhere_is_built_from_its_manifest() {
        let app = AppCrate {
            package: "my-app".into(),
            manifest: Some(PathBuf::from("/a/my-app/Cargo.toml")),
            dir: PathBuf::from("/a/my-app"),
            workspace: PathBuf::from("/a/my-app"),
            target_dir: PathBuf::from("/a/my-app/target"),
            id: None,
            name: None,
            version: "0.1.0".into(),
            android_manifest: None,
        };
        let o = parse(&["--manifest-path", "/a/my-app/Cargo.toml", "--bin", "my-app", "--release", "list"]).unwrap();
        let command = build_command(&app, &o);
        let args: Vec<String> = command.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(command.get_current_dir(), Some(Path::new("/a/my-app")));
        assert_eq!(args[..3], ["build", "-p", "my-app"]);
        for want in [["--manifest-path", "/a/my-app/Cargo.toml"], ["--bin", "my-app"]] {
            assert!(args.windows(2).any(|w| w == want), "{args:?}");
        }
        assert!(args.contains(&"--release".to_string()));
    }
}
