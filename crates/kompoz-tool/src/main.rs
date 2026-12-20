//! `kompoz`: KompozR's command-line tool. Everything it does is kompoz-tool-core's (the editors' plugins and
//! KompozR's developer tools use the same); this is its command line.

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match kompoz_tool_core::cli::run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("kompoz: {message}");
            ExitCode::FAILURE
        }
    }
}
