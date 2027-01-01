//! The `kompoz` command line: its commands, each a module's.

use std::path::PathBuf;

pub const USAGE: &str = "usage: kompoz <command> …

  new <name> [--kotlin | --rust] [--path <dir>] [--android] [--web] …   a new app
  new --library <name> [--path <dir>] …           a new library on top of KompozR
  add <library | feature | crate>… …              a library added: Cargo.toml, Android, prebuilt parts
  remove <library | feature | crate>… …           a library taken away
  dev [desktop|web|android] …                     the app restarted as its sources change
  check [-p <package> | <dir>]… [-- <cargo's>]    cargo check, errors on the Kotlin's lines
  preview [list | <preview> | render <dir>] …     the app's previews
  web build|serve …                               the app on the web
  package linux|windows|macos|android|web …       the app made into what is shipped (and SHA256SUMS)
  release sign|verify <dir> …                     a release's SHA256SUMS signed, or checked as an updater does
  keys generate <file>                            a key pair releases are signed with
  index check [<kotlin.txt | crate dir>]          a library's Kotlin index fragment checked
  windows-dist [<package>] …                      the app laid out as a folder for Windows
  licenses [--json] [--out <dir>] …               the licenses of what the app ships
  doctor [--json] [--sysinfo [--run]] …          the toolchain, and whether the app's packages go together
  packages list|install|remove|update …           the prebuilt non-Rust parts

  (each command's own usage: kompoz <command> --help)";

/// `kompoz …`'s arguments run.
pub fn run(args: &[&str]) -> Result<(), String> {
    let cwd = current_dir()?;
    match args {
        ["new", rest @ ..] => crate::new::run(rest),
        ["add", rest @ ..] => crate::add::run(&cwd, rest, true),
        ["remove", rest @ ..] => crate::add::run(&cwd, rest, false),
        ["licenses", rest @ ..] => crate::licenses::run(&cwd, rest),
        ["doctor", rest @ ..] => crate::doctor::run(&cwd, rest),
        ["packages", rest @ ..] => crate::repository::run(rest),
        ["dev", rest @ ..] => crate::dev::run(&cwd, rest),
        ["check", rest @ ..] => crate::check::run(&cwd, rest),
        ["preview", rest @ ..] => crate::preview::run(&cwd, rest),
        ["web", rest @ ..] => crate::web::run(&cwd, rest),
        ["package", rest @ ..] => crate::package::run(&cwd, rest),
        ["release", rest @ ..] => crate::release::run(&cwd, rest),
        ["keys", rest @ ..] => crate::keys::run(&cwd, rest),
        ["index", rest @ ..] => crate::index::run(&cwd, rest),
        ["windows-dist", rest @ ..] => crate::windows_dist::run(&cwd, rest),
        ["help" | "--help" | "-h"] | [] => {
            println!("{USAGE}");
            Ok(())
        }
        ["--version" | "-V"] => {
            println!("kompoz {} (KompozR {})", env!("CARGO_PKG_VERSION"), crate::framework::FRAMEWORK_VERSION);
            Ok(())
        }
        [other, ..] => Err(format!("{other}: no such command\n{USAGE}")),
    }
}

fn current_dir() -> Result<PathBuf, String> {
    std::env::current_dir().map_err(|e| format!("the current folder: {e}"))
}
