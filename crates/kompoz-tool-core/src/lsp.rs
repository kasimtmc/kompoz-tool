//! kompoz-lsp, KompozR's language server, as the tool runs it (`kompoz check`, and the editors' plugins through
//! `kompoz doctor`): the one `KOMPOZ_LSP` names, else `kompoz-lsp` on the PATH (or in cargo's bin folder: `cargo
//! install kompoz-lsp`, which `kompoz doctor --install kompoz-lsp` does), else built from the KompozR checkout the app
//! takes KompozR from (a path or a Git dependency: `cargo run -p kompoz-lsp` there, the language server of the app's
//! own KompozR).

use std::path::{Path, PathBuf};
use std::process::Command;

/// How kompoz-lsp is run.
#[derive(Clone, Debug, PartialEq)]
pub enum Lsp {
    /// A program.
    Program(PathBuf),
    /// Built and run from a KompozR checkout (its root).
    Checkout(PathBuf),
}

impl Lsp {
    /// The command running it (its arguments to follow).
    pub fn command(&self) -> Command {
        match self {
            Lsp::Program(p) => Command::new(p),
            Lsp::Checkout(root) => {
                let mut c = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
                c.args(["run", "-q", "-p", "kompoz-lsp", "--manifest-path"]).arg(root.join("Cargo.toml")).arg("--");
                c
            }
        }
    }

    pub fn describe(&self) -> String {
        match self {
            Lsp::Program(p) => p.display().to_string(),
            Lsp::Checkout(root) => format!("built from {}", root.display()),
        }
    }
}

/// A program by name on the PATH, or in cargo's bin folder.
pub fn find_program(name: &str) -> Option<PathBuf> {
    let exe = if cfg!(windows) { format!("{name}.exe") } else { name.to_string() };
    let on_path = std::env::var_os("PATH")
        .and_then(|path| std::env::split_paths(&path).map(|d| d.join(&exe)).find(|p| p.is_file()));
    on_path.or_else(|| {
        let home = std::env::var_os("CARGO_HOME").map(PathBuf::from).or_else(|| {
            std::env::var_os("HOME")
                .or_else(|| std::env::var_os("USERPROFILE"))
                .map(|h| PathBuf::from(h).join(".cargo"))
        })?;
        Some(home.join("bin").join(&exe)).filter(|p| p.is_file())
    })
}

/// kompoz-lsp for the app crate in `dir` (its graph's KompozR checkout, where it comes from one).
pub fn find(dir: &Path) -> Result<Lsp, String> {
    if let Some(named) = std::env::var_os("KOMPOZ_LSP").filter(|v| !v.is_empty()) {
        return Ok(Lsp::Program(PathBuf::from(named)));
    }
    if let Some(program) = find_program("kompoz-lsp") {
        return Ok(Lsp::Program(program));
    }
    if let Some(root) = checkout_of_app(dir) {
        return Ok(Lsp::Checkout(root));
    }
    Err("no kompoz-lsp: `kompoz doctor --install kompoz-lsp` installs it (`cargo install kompoz-lsp`), or \
         KOMPOZ_LSP names one"
        .into())
}

/// The KompozR checkout the app crate in `dir` takes KompozR from (the folder of its graph's `kompoz` or
/// `kompoz-platform`, in a checkout), where it does.
pub fn checkout_of_app(dir: &Path) -> Option<PathBuf> {
    let output = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .current_dir(dir)
        .args(["metadata", "--format-version", "1"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let metadata = kompoz_api_index::json::parse(&String::from_utf8_lossy(&output.stdout)).ok()?;
    metadata.get("packages").as_array().iter().find_map(|p| {
        let name = p.get("name").as_str()?;
        if name != "kompoz" && name != "kompoz-platform" {
            return None;
        }
        let crate_dir = Path::new(p.get("manifest_path").as_str()?).parent()?;
        crate::framework::checkout_of(crate_dir)
    })
}
