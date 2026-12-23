mod front_door_cli;
mod original;
mod units;

use std::ffi::OsString;
use std::process::ExitCode;

fn main() -> ExitCode {
    original::report_fallbacks();
    let argv: Vec<OsString> = std::env::args_os().collect();
    if let Some(code) = mini_swe_agent::cli::try_run(&argv) {
        return code;
    }
    if std::env::var_os("RUST_ANYTHING_MODE").is_none_or(|mode| mode != "old")
        && let Ok(matches) = front_door_cli::command().try_get_matches_from(&argv)
    {
        let (command, sub) = matches
            .subcommand()
            .unwrap_or((front_door_cli::ROOT, &matches));
        if let Some(code) = units::dispatch(command, sub) {
            return code;
        }
    }
    original::run(&argv[1..])
}
