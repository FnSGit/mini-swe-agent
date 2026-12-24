use std::ffi::OsString;

use clap::{Arg, Command, value_parser};

/// The command `units::dispatch` gets when argv names no subcommand.
pub const ROOT: &str = "all_entrypoints";

fn rest() -> Arg {
    Arg::new("args")
        .num_args(0..)
        .trailing_var_arg(true)
        .allow_hyphen_values(true)
        .value_parser(value_parser!(OsString))
}

/// Routes argv to a command. Every command takes its arguments as-is so the Rust dispatcher
/// reproduces the original's parsing and error messages.
pub fn command() -> Command {
    let mut command = Command::new(ROOT)
        .disable_help_flag(true)
        .disable_version_flag(true)
        .disable_help_subcommand(true)
        .args_conflicts_with_subcommands(true)
        .arg(rest());
    for name in [
        "config",
        "hello-world",
        "inspector",
        "mini",
        "mini-extra",
        "programbench",
        "swebench",
        "swebench-single",
    ] {
        command = command.subcommand(Command::new(name).disable_help_flag(true).arg(rest()));
    }
    command
}
