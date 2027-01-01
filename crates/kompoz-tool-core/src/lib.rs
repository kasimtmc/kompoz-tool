//! kompoz-tool-core: everything the `kompoz` tool does, as a Rust API — what the `kompoz` command line runs
//! ([`cli`]), and what KompozR's editors' plugins and developer tools use.
//!
//! A command works on an app: a crate found by [`project::AppCrate::find`] (`-p <package>` of the workspace it
//! runs in, `--manifest-path <Cargo.toml>`, or the current folder's). What it needs of KompozR it reads from the
//! app's resolved dependency graph ([`framework`]'s module documentation): the tool links none of KompozR's crates but
//! `kompoz-api-index` (std-only), which is where each of KompozR's files the tool reads has its one model and
//! parser — the versions, tested set and matrix, and whether an app's packages go together (`compat`, its `graph`), the umbrella's table of libraries ([`libraries`]), the
//! crates of an app's build ([`linked`]), the prebuilt Android bridges' index (`bridges`). The tool has no parser of
//! its own for any of them: it reads the files of whichever KompozR an app has, as a reader of their format's
//! version (a newer minor's unknown records left out, a newer major refused with "update the tool").

pub mod add;
pub mod android;
pub mod browser;
pub mod check;
pub mod cli;
mod date;
pub mod dev;
pub mod doctor;
pub mod framework;
pub mod index;
pub mod keys;
/// The umbrella crate's table of libraries (`libraries.txt` beside `kompoz`'s manifest): KompozR's own model and
/// parser of it, which the tool reads the app's `kompoz`'s table with ([`linked::umbrella_table`]).
pub use kompoz_api_index::libraries;
pub mod licenses;
pub mod linked;
pub mod lsp;
pub mod new;
pub mod package;
pub mod pe;
pub mod prebuilt;
pub mod preview;
pub mod project;
pub mod release;
pub mod repository;
/// SHA-256: KompozR's (kompoz-crypto's: the one the Android bridges' sources' hashes are taken with).
pub use kompoz_crypto::sha256;
pub mod web;
pub mod windows_dist;
