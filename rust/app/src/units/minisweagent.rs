//! Glue from the front door to `minisweagent-rs`: the unit crate owns the entry-point dispatch.

use std::ffi::OsString;
use std::process::ExitCode;

use clap::ArgMatches;

pub fn run(_command: &str, _matches: &ArgMatches) -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    minisweagent_rs::port::run_cli(&args)
}
