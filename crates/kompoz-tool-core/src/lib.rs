//! kompoz-tool-core: everything the `kompoz` tool does, as a Rust API — what the `kompoz` command line runs
//! ([`cli`]), and what KompozR's editors' plugins and developer tools use.
//!
//! A command works on an app: a crate found by [`project::AppCrate::find`] (`-p <package>` of the workspace it
//! runs in, `--manifest-path <Cargo.toml>`, or the current folder's). What it needs of KompozR it reads from the
//! app's resolved dependency graph ([`framework`]'s module documentation): the tool links none of KompozR's crates but
//! `kompoz-api-index` (std-only), whose `compat` module reads KompozR's versions, tested set and matrix.

pub mod add;
pub mod android;
pub mod browser;
pub mod check;
pub mod cli;
pub mod compat;
pub mod dev;
pub mod doctor;
pub mod framework;
pub mod jar;
pub mod json;
pub mod libraries;
pub mod licenses;
pub mod linked;
pub mod lsp;
pub mod new;
pub mod package;
pub mod pe;
pub mod png;
pub mod prebuilt;
pub mod preview;
pub mod project;
pub mod repository;
pub mod sha256;
pub mod web;
pub mod windows_dist;
pub mod xml;
