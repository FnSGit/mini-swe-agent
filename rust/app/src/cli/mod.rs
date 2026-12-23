use crate::agent::interactive::{
    InteractiveAgent, InteractiveConfig, InteractiveMode, StdinPrompt,
};
use crate::agent::{AgentConfig, DefaultAgent};
use crate::config::{builtin_config_dir, get_config_from_spec, recursive_merge};
use crate::context::{ContextConfig, ContextKind};
use crate::environment::{LocalEnvironment, LocalEnvironmentConfig};
use crate::model::{
    CostTracking, DeterministicModel, DeterministicModelConfig, SextantModel, SextantModelConfig,
    model_kind_from_class, shared_stats,
};
use crate::trajectory::Message;
use anyhow::{Context, Result};
use clap::{Arg, ArgAction, Command};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::{IsTerminal, Read};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct MiniArgs {
    pub model_name: Option<String>,
    pub model_class: Option<String>,
    pub agent_class: Option<String>,
    pub environment_class: Option<String>,
    pub task: Option<String>,
    pub yolo: bool,
    pub cost_limit: Option<f64>,
    pub config_spec: Vec<String>,
    pub output: Option<PathBuf>,
    pub exit_immediately: bool,
}

pub fn mini_command() -> Command {
    Command::new("mini")
        .about(
            "Run mini-SWE-agent in your local environment.\n\nMore information about the usage: https://mini-swe-agent.com/latest/usage/mini/",
        )
        .arg(Arg::new("model").short('m').long("model").value_name("MODEL"))
        .arg(Arg::new("model-class").long("model-class").value_name("MODEL_CLASS"))
        .arg(Arg::new("agent-class").long("agent-class").value_name("AGENT_CLASS"))
        .arg(
            Arg::new("environment-class")
                .long("environment-class")
                .value_name("ENVIRONMENT_CLASS"),
        )
        .arg(Arg::new("task").short('t').long("task").value_name("TASK"))
        .arg(
            Arg::new("yolo")
                .short('y')
                .long("yolo")
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("cost-limit")
                .short('l')
                .long("cost-limit")
                .value_name("COST_LIMIT")
                .value_parser(clap::value_parser!(f64)),
        )
        .arg(
            Arg::new("config")
                .short('c')
                .long("config")
                .value_name("CONFIG")
                .action(ArgAction::Append),
        )
        .arg(
            Arg::new("output")
                .short('o')
                .long("output")
                .value_name("OUTPUT")
                .value_parser(clap::value_parser!(PathBuf)),
        )
        .arg(
            Arg::new("exit-immediately")
                .long("exit-immediately")
                .action(ArgAction::SetTrue),
        )
}

pub fn parse_mini_args(args: &[OsString]) -> std::result::Result<MiniArgs, clap::Error> {
    let matches = mini_command().try_get_matches_from(args)?;
    Ok(MiniArgs {
        model_name: matches.get_one::<String>("model").cloned(),
        model_class: matches.get_one::<String>("model-class").cloned(),
        agent_class: matches.get_one::<String>("agent-class").cloned(),
        environment_class: matches.get_one::<String>("environment-class").cloned(),
        task: matches.get_one::<String>("task").cloned(),
        yolo: matches.get_flag("yolo"),
        cost_limit: matches.get_one::<f64>("cost-limit").copied(),
        config_spec: matches
            .get_many::<String>("config")
            .map(|values| values.cloned().collect())
            .unwrap_or_default(),
        output: matches.get_one::<PathBuf>("output").cloned(),
        exit_immediately: matches.get_flag("exit-immediately"),
    })
}

fn parse_context_config(value: &Value) -> ContextConfig {
    let mut config = ContextConfig::default();
    let Some(object) = value.as_object() else {
        return config;
    };
    if let Some(kind) = object.get("context_class").and_then(Value::as_str) {
        config.kind = match kind {
            "full" => ContextKind::Full,
            "truncate" => ContextKind::Truncate,
            _ => ContextKind::Compact,
        };
    }
    if let Some(threshold) = object.get("threshold").and_then(Value::as_f64) {
        config.threshold = threshold;
    }
    if let Some(keep_ratio) = object.get("keep_ratio").and_then(Value::as_f64) {
        config.keep_ratio = keep_ratio;
    }
    if let Some(template) = object.get("prompt_template").and_then(Value::as_str) {
        config.prompt_template = template.to_string();
    }
    if let Some(template) = object.get("summary_template").and_then(Value::as_str) {
        config.summary_template = template.to_string();
    }
    config
}

fn parse_agent_config(value: &Value) -> AgentConfig {
    let mut config = AgentConfig::default();
    let Some(object) = value.as_object() else {
        return config;
    };
    if let Some(template) = object.get("system_template").and_then(Value::as_str) {
        config.system_template = template.to_string();
    }
    if let Some(template) = object.get("instance_template").and_then(Value::as_str) {
        config.instance_template = template.to_string();
    }
    if let Some(limit) = object.get("step_limit").and_then(Value::as_u64) {
        config.step_limit = limit;
    }
    if let Some(limit) = object.get("cost_limit").and_then(Value::as_f64) {
        config.cost_limit = limit;
    }
    if let Some(limit) = object
        .get("wall_time_limit_seconds")
        .and_then(Value::as_u64)
    {
        config.wall_time_limit_seconds = limit;
    }
    if let Some(limit) = object
        .get("max_consecutive_format_errors")
        .and_then(Value::as_u64)
    {
        config.max_consecutive_format_errors = limit as u32;
    }
    if let Some(path) = object.get("output_path").and_then(Value::as_str) {
        config.output_path = Some(PathBuf::from(path));
    }
    if let Some(context) = object.get("context") {
        config.context = parse_context_config(context);
    }
    config
}

fn parse_interactive_config(value: &Value) -> InteractiveConfig {
    let mut config = InteractiveConfig::default();
    let Some(object) = value.as_object() else {
        return config;
    };
    if let Some(mode) = object.get("mode").and_then(Value::as_str) {
        config.mode = InteractiveMode::parse(mode).unwrap_or_default();
    }
    if let Some(actions) = object.get("whitelist_actions").and_then(Value::as_array) {
        config.whitelist_actions = actions
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
    }
    if let Some(confirm_exit) = object.get("confirm_exit").and_then(Value::as_bool) {
        config.confirm_exit = confirm_exit;
    }
    config
}

fn parse_local_config(value: &Value) -> LocalEnvironmentConfig {
    let mut config = LocalEnvironmentConfig::default();
    let Some(object) = value.as_object() else {
        return config;
    };
    if let Some(cwd) = object.get("cwd").and_then(Value::as_str) {
        config.cwd = PathBuf::from(cwd);
    }
    if let Some(timeout) = object.get("timeout").and_then(Value::as_u64) {
        config.timeout = Duration::from_secs(timeout);
    }
    if let Some(env) = object.get("env").and_then(Value::as_object) {
        config.env = env
            .iter()
            .filter_map(|(key, value)| value.as_str().map(|value| (key.clone(), value.to_string())))
            .collect::<BTreeMap<_, _>>();
    }
    config
}

fn parse_deterministic_config(value: &Value) -> Result<DeterministicModelConfig> {
    let mut config = DeterministicModelConfig::default();
    let object = value
        .as_object()
        .context("deterministic model config must be an object")?;
    if let Some(cost) = object.get("cost_per_call").and_then(Value::as_f64) {
        config.cost_per_call = cost;
    }
    if let Some(window) = object.get("context_window").and_then(Value::as_u64) {
        config.context_window = window as usize;
    }
    if let Some(output) = object.get("query_text_output").and_then(Value::as_str) {
        config.query_text_output = output.to_string();
    }
    if let Some(template) = object.get("observation_template").and_then(Value::as_str) {
        config.observation_template = template.to_string();
    }
    let outputs = object
        .get("outputs")
        .and_then(Value::as_array)
        .context("deterministic model requires outputs")?;
    config.outputs = outputs
        .iter()
        .cloned()
        .map(Message::from_value)
        .collect::<Result<Vec<_>>>()?;
    Ok(config)
}

fn parse_sextant_config(value: &Value) -> Result<SextantModelConfig> {
    let object = value
        .as_object()
        .context("model config must be an object")?;
    let model_name = object
        .get("model_name")
        .and_then(Value::as_str)
        .context("model.model_name is required")?
        .to_string();
    let base_url = object
        .get("base_url")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| std::env::var("SEXTANT_BASE_URL").ok())
        .unwrap_or_else(|| "http://127.0.0.1:24080".into());
    let cost_tracking = match object.get("cost_tracking").and_then(Value::as_str) {
        Some("ignore_errors") => CostTracking::IgnoreErrors,
        _ => CostTracking::Default,
    };
    let admin_token = object
        .get("admin_token")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| std::env::var("SEXTANT_ADMIN_TOKEN").ok())
        .or_else(|| std::env::var("LLM_PROXY_ADMIN_TOKEN").ok());
    Ok(SextantModelConfig {
        base_url,
        model_name,
        model_kwargs: object
            .get("model_kwargs")
            .cloned()
            .unwrap_or_else(|| json!({})),
        context_window: object
            .get("context_window")
            .and_then(Value::as_u64)
            .map(|value| value as usize),
        cost_tracking,
        admin_token,
        model_kind: model_kind_from_class(
            object
                .get("model_class")
                .and_then(Value::as_str)
                .unwrap_or("litellm"),
        ),
    })
}

fn read_task_from_stdin() -> Result<String> {
    let mut task = String::new();
    std::io::stdin()
        .read_to_string(&mut task)
        .context("failed to read task from stdin")?;
    Ok(task.trim().to_string())
}

const HELP_MINI: &str = include_str!("help/mini-help.txt");
const HELP_MINI_EXTRA: &str = include_str!("help/mini-extra-help.txt");
const HELP_MINI_EXTRA_CONFIG: &str = include_str!("help/mini-extra-config-help.txt");
const HELP_MINI_EXTRA_INSPECT: &str = include_str!("help/mini-extra-inspect-help.txt");
const HELP_MINI_EXTRA_SWEBENCH: &str = include_str!("help/mini-extra-swebench-help.txt");
const HELP_MINI_EXTRA_SWEBENCH_SINGLE: &str =
    include_str!("help/mini-extra-swebench-single-help.txt");
const HELP_MINI_EXTRA_PROGRAMBENCH: &str = include_str!("help/mini-extra-programbench-help.txt");
const HELP_HELLO_WORLD: &str = include_str!("help/hello-world-help.txt");
const HELP_CONFIG: &str = include_str!("help/config-help.txt");
const HELP_INSPECTOR: &str = include_str!("help/inspector-help.txt");
const HELP_SWEBENCH: &str = include_str!("help/swebench-help.txt");
const HELP_SWEBENCH_SINGLE: &str = include_str!("help/swebench-single-help.txt");
const HELP_PROGRAMBENCH: &str = include_str!("help/programbench-help.txt");

fn help_for(args: &[OsString]) -> Option<&'static str> {
    let words: Vec<&str> = args.iter().filter_map(|arg| arg.to_str()).collect();
    match words.as_slice() {
        ["mini", "--help"] | ["mini-swe-agent", "--help"] => Some(HELP_MINI),
        ["mini-extra", "--help"] => Some(HELP_MINI_EXTRA),
        ["mini-extra", "config", "--help"] => Some(HELP_MINI_EXTRA_CONFIG),
        ["mini-extra", "inspect", "--help"] | ["mini-extra", "i", "--help"] => {
            Some(HELP_MINI_EXTRA_INSPECT)
        }
        ["mini-extra", "swebench", "--help"] => Some(HELP_MINI_EXTRA_SWEBENCH),
        ["mini-extra", "swebench-single", "--help"] => Some(HELP_MINI_EXTRA_SWEBENCH_SINGLE),
        ["mini-extra", "programbench", "--help"] => Some(HELP_MINI_EXTRA_PROGRAMBENCH),
        ["hello-world", "--help"] => Some(HELP_HELLO_WORLD),
        ["config", "--help"] => Some(HELP_CONFIG),
        ["inspector", "--help"] => Some(HELP_INSPECTOR),
        ["swebench", "--help"] => Some(HELP_SWEBENCH),
        ["swebench-single", "--help"] => Some(HELP_SWEBENCH_SINGLE),
        ["programbench", "--help"] => Some(HELP_PROGRAMBENCH),
        ["mini-extra", subcommand]
            if ![
                "config",
                "inspect",
                "i",
                "inspector",
                "swebench",
                "swebench-single",
                "programbench",
            ]
            .contains(subcommand) =>
        {
            Some(HELP_MINI_EXTRA)
        }
        ["mini-extra"] => Some(HELP_MINI_EXTRA),
        _ => None,
    }
}

fn format_specs(specs: &[String]) -> String {
    format!(
        "[{}]",
        specs
            .iter()
            .map(|spec| format!("'{spec}'"))
            .collect::<Vec<_>>()
            .join(", ")
    )
}

fn message_content(message: &Message) -> String {
    message
        .content
        .as_str()
        .map(str::to_string)
        .unwrap_or_else(|| message.content.to_string())
}

fn print_messages(messages: &[Message], n_calls: u64, cost: f64) {
    let mut first_user = true;
    for message in messages {
        let content = message_content(message);
        match message.role.as_str() {
            "system" => print!("\nSystem:\n{content}\n"),
            "user" => {
                print!("\nUser:\n{content}\n");
                if first_user {
                    println!("{}", "─".repeat(80));
                    first_user = false;
                }
            }
            "assistant" => {
                print!("\nmini-swe-agent (step {n_calls}, ${cost:.2}):\n{content}\n");
            }
            "tool" => print!("\nTool:\n{content}\n"),
            "exit" => print!("\nExit:\n{content}\n"),
            other => print!("\n{}:\n{content}\n", other),
        }
    }
}

async fn run_with_model<M: crate::model::Model>(
    model: M,
    config: &Value,
    task: &str,
) -> Result<()> {
    let agent_value = config.get("agent").cloned().unwrap_or_else(|| json!({}));
    let agent_config = parse_agent_config(&agent_value);
    let output_path = agent_config.output_path.clone();
    let environment_value = config
        .get("environment")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let env = LocalEnvironment::new(parse_local_config(&environment_value))?;
    let agent_class = agent_value
        .get("agent_class")
        .and_then(Value::as_str)
        .unwrap_or("interactive");
    if agent_class == "default" || agent_class.ends_with(".DefaultAgent") {
        let mut agent = DefaultAgent::new(model, env, agent_config)?;
        agent.run(task, json!({})).await?;
    } else {
        let interactive_config = parse_interactive_config(&agent_value);
        let mut agent = InteractiveAgent::new(
            model,
            env,
            agent_config,
            interactive_config,
            Box::new(StdinPrompt),
        )?;
        agent.run(task, json!({})).await?;
        print_messages(&agent.inner.messages, agent.inner.n_calls, agent.inner.cost);
    }
    if let Some(path) = output_path {
        println!("Saved trajectory to '{}'", path.display());
    }
    Ok(())
}

pub async fn run_mini(args: MiniArgs) -> Result<()> {
    let config_spec = if args.config_spec.is_empty() {
        vec![builtin_config_dir().join("mini.yaml").display().to_string()]
    } else {
        args.config_spec.clone()
    };
    println!(
        "Building agent config from specs: {}",
        format_specs(&config_spec)
    );
    let mut configs = config_spec
        .iter()
        .map(|spec| get_config_from_spec(spec))
        .collect::<Result<Vec<_>>>()?;

    let mut overrides = Map::new();
    let mut agent_overrides = Map::new();
    if let Some(agent_class) = &args.agent_class {
        agent_overrides.insert("agent_class".into(), json!(agent_class));
    }
    if args.yolo {
        agent_overrides.insert("mode".into(), json!("yolo"));
    }
    if let Some(cost_limit) = args.cost_limit {
        agent_overrides.insert("cost_limit".into(), json!(cost_limit));
    }
    if args.exit_immediately {
        agent_overrides.insert("confirm_exit".into(), json!(false));
    }
    if let Some(output) = &args.output {
        agent_overrides.insert("output_path".into(), json!(output.display().to_string()));
    }
    if !agent_overrides.is_empty() {
        overrides.insert("agent".into(), Value::Object(agent_overrides));
    }
    let mut model_overrides = Map::new();
    if let Some(model_class) = &args.model_class {
        model_overrides.insert("model_class".into(), json!(model_class));
    }
    if let Some(model_name) = &args.model_name {
        model_overrides.insert("model_name".into(), json!(model_name));
    }
    if !model_overrides.is_empty() {
        overrides.insert("model".into(), Value::Object(model_overrides));
    }
    if let Some(environment_class) = &args.environment_class {
        overrides.insert(
            "environment".into(),
            json!({"environment_class": environment_class}),
        );
    }
    if let Some(task) = &args.task {
        overrides.insert("run".into(), json!({"task": task}));
    }
    configs.push(Value::Object(overrides));
    let config = recursive_merge(&configs);

    let task = config
        .get("run")
        .and_then(|run| run.get("task"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| args.task.clone())
        .unwrap_or(read_task_from_stdin()?);
    let model_config = config.get("model").cloned().unwrap_or_else(|| json!({}));
    let model_class = model_config
        .get("model_class")
        .and_then(Value::as_str)
        .unwrap_or("");
    if model_class == "deterministic" {
        let model = DeterministicModel::new(parse_deterministic_config(&model_config)?)?;
        run_with_model(model, &config, &task).await?;
    } else {
        let model = SextantModel::new(parse_sextant_config(&model_config)?, shared_stats())?;
        run_with_model(model, &config, &task).await?;
    }
    Ok(())
}

pub fn try_run(argv: &[OsString]) -> Option<ExitCode> {
    let args = argv.get(1..)?;
    let program = args.first()?.to_string_lossy();
    if program == "mini" || program == "mini-swe-agent" {
        if !std::io::stdin().is_terminal() {
            eprintln!("Warning: Input is not a terminal (fd=0).");
        }
        if let Some(help) = help_for(args) {
            print!("{help}");
            return Some(ExitCode::SUCCESS);
        }
        return match parse_mini_args(args) {
            Ok(args) => {
                let runtime = tokio::runtime::Runtime::new().ok()?;
                match runtime.block_on(run_mini(args)) {
                    Ok(()) => Some(ExitCode::SUCCESS),
                    Err(error) => {
                        eprintln!("{error:?}");
                        Some(ExitCode::from(1))
                    }
                }
            }
            Err(error) => {
                let _ = error.print();
                Some(ExitCode::from(2))
            }
        };
    }
    if let Some(help) = help_for(args) {
        print!("{help}");
        return Some(ExitCode::SUCCESS);
    }
    None
}
