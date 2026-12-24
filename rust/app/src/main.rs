mod front_door_cli;
mod units;

use std::ffi::OsString;
use std::process::ExitCode;

/// Tells `rust-anything app replay` this build counts its fallbacks, even when it makes none.
fn report_fallbacks() {
    if let Some(path) = std::env::var_os("RUST_ANYTHING_FALLBACK_LOG") {
        let _ = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path);
    }
}

fn main() -> ExitCode {
    report_fallbacks();
    let argv: Vec<OsString> = std::env::args_os().collect();
    if let Ok(matches) = front_door_cli::command().try_get_matches_from(&argv) {
        let (command, sub) = matches
            .subcommand()
            .unwrap_or((front_door_cli::ROOT, &matches));
        if let Some(code) = units::dispatch(command, sub) {
            return code;
        }
    }
    let name = argv
        .get(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .unwrap_or_default();
    eprintln!("unknown entrypoint: {name}");
    ExitCode::from(2)
}
