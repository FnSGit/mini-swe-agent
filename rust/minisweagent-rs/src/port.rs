use crate::cli::benchmark::{
    parse_programbench_args, parse_swebench_args, parse_swebench_single_args, run_programbench,
    run_swebench, run_swebench_single,
};
use crate::cli::{
    HELP_MINI_EXTRA, help_for, parse_mini_args, run_config_cli, run_hello_world_cli,
    run_inspector_cli, run_mini,
};
use std::ffi::OsString;
use std::future::Future;
use std::io::IsTerminal;
use std::process::ExitCode;

const ENTRYPOINTS: [&str; 9] = [
    "config",
    "hello-world",
    "inspector",
    "mini",
    "mini-extra",
    "mini-swe-agent",
    "programbench",
    "swebench",
    "swebench-single",
];

fn usage() -> ExitCode {
    println!("usage: all_entrypoints.py <entrypoint> [args...]");
    println!("entrypoints: {}", ENTRYPOINTS.join(", "));
    ExitCode::SUCCESS
}

fn run_async<F: Future<Output = anyhow::Result<()>>>(future: F) -> ExitCode {
    let Ok(runtime) = tokio::runtime::Runtime::new() else {
        return ExitCode::from(1);
    };
    match runtime.block_on(future) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error:?}");
            ExitCode::from(1)
        }
    }
}

fn run_mini_entry(args: &[OsString]) -> ExitCode {
    let _ = crate::model::shared_stats();
    if !std::io::stdin().is_terminal() {
        eprintln!("Warning: Input is not a terminal (fd=0).");
    }
    if let Some(help) = help_for(args) {
        print!("{}", crate::cli::render_help(help));
        return ExitCode::SUCCESS;
    }
    match parse_mini_args(args) {
        Ok(parsed) => run_async(run_mini(parsed)),
        Err(error) => {
            let _ = error.print();
            ExitCode::from(2)
        }
    }
}

fn run_mini_extra(args: &[OsString]) -> ExitCode {
    let words: Vec<String> = args
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    if words.len() <= 1 && (words.is_empty() || words[0] == "-h" || words[0] == "--help") {
        print!("{HELP_MINI_EXTRA}");
        return ExitCode::SUCCESS;
    }
    let mut lookup = args.to_vec();
    if lookup.first().is_some_and(|first| first == "mini-e") {
        lookup[0] = OsString::from("mini-extra");
    }
    if let Some(help) = help_for(&lookup) {
        print!("{}", crate::cli::render_help(help));
        return ExitCode::SUCCESS;
    }
    let rest = &args[1..];
    match words[0].as_str() {
        "config" => run_config_cli(rest),
        "inspect" | "i" | "inspector" => run_inspector_cli(rest),
        "swebench" => run_swebench_entry(rest),
        "swebench-single" => run_swebench_single_entry(rest),
        "programbench" => run_programbench_entry(rest),
        _ => {
            print!("{HELP_MINI_EXTRA}");
            ExitCode::SUCCESS
        }
    }
}

fn run_swebench_entry(args: &[OsString]) -> ExitCode {
    let _ = crate::model::shared_stats();
    match parse_swebench_args(args) {
        Ok(parsed) => run_async(run_swebench(parsed)),
        Err(error) => {
            let _ = error.print();
            ExitCode::from(2)
        }
    }
}

fn run_swebench_single_entry(args: &[OsString]) -> ExitCode {
    let _ = crate::model::shared_stats();
    match parse_swebench_single_args(args) {
        Ok(parsed) => run_async(run_swebench_single(parsed)),
        Err(error) => {
            let _ = error.print();
            ExitCode::from(2)
        }
    }
}

fn run_programbench_entry(args: &[OsString]) -> ExitCode {
    let _ = crate::model::shared_stats();
    match parse_programbench_args(args) {
        Ok(parsed) => run_async(run_programbench(parsed)),
        Err(error) => {
            let _ = error.print();
            ExitCode::from(2)
        }
    }
}

/// Runs one entry point of the original CLI. `args[0]` is the entry-point name, as the Python
/// dispatcher received it.
pub fn run_cli(args: &[OsString]) -> ExitCode {
    let Some(program) = args.first().map(|arg| arg.to_string_lossy().into_owned()) else {
        return usage();
    };
    if program == "-h" || program == "--help" {
        return usage();
    }
    let known = matches!(
        program.as_str(),
        "mini"
            | "mini-swe-agent"
            | "mini-extra"
            | "mini-e"
            | "hello-world"
            | "inspector"
            | "inspect"
            | "i"
            | "config"
            | "swebench"
            | "swebench-single"
            | "programbench"
    );
    if !known {
        eprintln!("unknown entrypoint: {program}");
        return ExitCode::from(2);
    }
    crate::config::startup();
    if program == "mini" || program == "mini-swe-agent" {
        return run_mini_entry(args);
    }
    if program == "mini-extra" || program == "mini-e" {
        return run_mini_extra(args);
    }
    if let Some(help) = help_for(args) {
        print!("{}", crate::cli::render_help(help));
        return ExitCode::SUCCESS;
    }
    let rest = &args[1..];
    match program.as_str() {
        "hello-world" => {
            let _ = crate::model::shared_stats();
            run_hello_world_cli(rest)
        }
        "inspector" | "inspect" | "i" => {
            let _ = crate::model::shared_stats();
            run_inspector_cli(rest)
        }
        "config" => run_config_cli(rest),
        "swebench" => run_swebench_entry(args),
        "swebench-single" => run_swebench_single_entry(args),
        "programbench" => run_programbench_entry(args),
        other => {
            eprintln!("unknown entrypoint: {other}");
            ExitCode::from(2)
        }
    }
}

pub fn run_inspector(args: &[OsString]) -> ExitCode {
    crate::config::startup();
    let _ = crate::model::shared_stats();
    run_inspector_cli(args)
}
