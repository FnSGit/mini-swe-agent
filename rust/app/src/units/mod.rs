//! Written by `rust-anything app lift`: every command is answered in Rust.

use std::process::ExitCode;

use clap::ArgMatches;

mod minisweagent;

pub fn dispatch(command: &str, matches: &ArgMatches) -> Option<ExitCode> {
    match command {
        "config" | "hello-world" | "inspector" | "mini" | "mini-extra" | "programbench"
        | "swebench" | "swebench-single" | "all_entrypoints" => {
            Some(minisweagent::run(command, matches))
        }
        _ => None,
    }
}
