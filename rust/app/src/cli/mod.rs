use crate::agent::interactive::{
    InteractiveAgent, InteractiveConfig, InteractiveMode, StdinPrompt,
};
use crate::agent::{AgentConfig, DefaultAgent};
use crate::config::{
    builtin_config_dir, get_config_from_spec, global_config_file, recursive_merge,
};
use crate::context::{ContextConfig, ContextKind};
use crate::environment::bubblewrap::{BubblewrapEnvironment, BubblewrapEnvironmentConfig};
use crate::environment::contree::{ContreeConfig, ContreeEnvironment};
use crate::environment::docker::{DockerEnvironment, DockerEnvironmentConfig};
use crate::environment::local::{LocalEnvironment, LocalEnvironmentConfig};
use crate::environment::modal::{SwerexModalConfig, SwerexModalEnvironment};
use crate::environment::singularity::{SingularityEnvironment, SingularityEnvironmentConfig};
use crate::environment::swerex::{SwerexDockerConfig, SwerexDockerEnvironment};
use crate::environment::{Environment, ExecOptions, ExecutionOutput};
use crate::inspector;
use crate::model::{
    CostTracking, DeterministicModel, DeterministicModelConfig, SextantModel, SextantModelConfig,
    model_kind_from_class, shared_stats,
};
use crate::trajectory::Message;
use anyhow::{Context, Result, bail};
use async_trait::async_trait;
use clap::{Arg, ArgAction, Command};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::{IsTerminal, Read, Write};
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

pub enum AnyEnvironment {
    Local(LocalEnvironment),
    Docker(DockerEnvironment),
    Singularity(SingularityEnvironment),
    Bubblewrap(BubblewrapEnvironment),
    Contree(ContreeEnvironment),
    SweRexDocker(SwerexDockerEnvironment),
    SweRexModal(SwerexModalEnvironment),
}

#[async_trait]
impl Environment for AnyEnvironment {
    async fn execute(
        &self,
        action: &crate::environment::Action,
        options: &ExecOptions,
    ) -> ExecutionOutput {
        match self {
            Self::Local(env) => env.execute(action, options).await,
            Self::Docker(env) => env.execute(action, options).await,
            Self::Singularity(env) => env.execute(action, options).await,
            Self::Bubblewrap(env) => env.execute(action, options).await,
            Self::Contree(env) => env.execute(action, options).await,
            Self::SweRexDocker(env) => env.execute(action, options).await,
            Self::SweRexModal(env) => env.execute(action, options).await,
        }
    }

    fn get_template_vars(&self) -> Value {
        match self {
            Self::Local(env) => env.get_template_vars(),
            Self::Docker(env) => env.get_template_vars(),
            Self::Singularity(env) => env.get_template_vars(),
            Self::Bubblewrap(env) => env.get_template_vars(),
            Self::Contree(env) => env.get_template_vars(),
            Self::SweRexDocker(env) => env.get_template_vars(),
            Self::SweRexModal(env) => env.get_template_vars(),
        }
    }

    fn serialize(&self) -> Value {
        match self {
            Self::Local(env) => env.serialize(),
            Self::Docker(env) => env.serialize(),
            Self::Singularity(env) => env.serialize(),
            Self::Bubblewrap(env) => env.serialize(),
            Self::Contree(env) => env.serialize(),
            Self::SweRexDocker(env) => env.serialize(),
            Self::SweRexModal(env) => env.serialize(),
        }
    }
}

fn string_list(object: &Map<String, Value>, key: &str) -> Vec<String> {
    object
        .get(key)
        .and_then(Value::as_array)
        .map(|values| {
            values
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn env_map(object: &Map<String, Value>) -> BTreeMap<String, String> {
    object
        .get("env")
        .and_then(Value::as_object)
        .map(|env| {
            env.iter()
                .filter_map(|(key, value)| {
                    value.as_str().map(|value| (key.clone(), value.to_string()))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn seconds(object: &Map<String, Value>, key: &str, default: u64) -> Duration {
    Duration::from_secs(object.get(key).and_then(Value::as_u64).unwrap_or(default))
}

fn parse_docker_config(value: &Value) -> DockerEnvironmentConfig {
    let object = value.as_object();
    let mut config = DockerEnvironmentConfig::default();
    if let Some(object) = object {
        config.image = object
            .get("image")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        config.cwd = object
            .get("cwd")
            .and_then(Value::as_str)
            .unwrap_or("/")
            .to_string();
        config.env = env_map(object);
        config.forward_env = string_list(object, "forward_env");
        config.timeout = seconds(object, "timeout", 30);
        if let Some(executable) = object.get("executable").and_then(Value::as_str) {
            config.executable = executable.to_string();
        }
        let run_args = string_list(object, "run_args");
        if !run_args.is_empty() {
            config.run_args = run_args;
        }
        if let Some(timeout) = object.get("container_timeout").and_then(Value::as_str) {
            config.container_timeout = timeout.to_string();
        }
        config.pull_timeout = seconds(object, "pull_timeout", 120);
        let interpreter = string_list(object, "interpreter");
        if !interpreter.is_empty() {
            config.interpreter = interpreter;
        }
    }
    config
}

fn parse_singularity_config(value: &Value) -> SingularityEnvironmentConfig {
    let object = value.as_object();
    let mut config = SingularityEnvironmentConfig::default();
    if let Some(object) = object {
        config.image = object
            .get("image")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        config.cwd = object
            .get("cwd")
            .and_then(Value::as_str)
            .unwrap_or("/")
            .to_string();
        config.env = env_map(object);
        config.forward_env = string_list(object, "forward_env");
        config.timeout = seconds(object, "timeout", 30);
        if let Some(executable) = object.get("executable").and_then(Value::as_str) {
            config.executable = executable.to_string();
        }
        if let Some(retries) = object.get("sandbox_build_retries").and_then(Value::as_u64) {
            config.sandbox_build_retries = retries as u32;
        }
        let global_args = string_list(object, "global_args");
        if !global_args.is_empty() {
            config.global_args = global_args;
        }
        let exec_args = string_list(object, "exec_args");
        if !exec_args.is_empty() {
            config.exec_args = exec_args;
        }
    }
    config
}

fn parse_bubblewrap_config(value: &Value) -> BubblewrapEnvironmentConfig {
    let object = value.as_object();
    let mut config = BubblewrapEnvironmentConfig::default();
    if let Some(object) = object {
        if let Some(cwd) = object.get("cwd").and_then(Value::as_str) {
            config.cwd = PathBuf::from(cwd);
        }
        config.env = env_map(object);
        config.timeout = seconds(object, "timeout", 30);
        if let Some(executable) = object.get("executable").and_then(Value::as_str) {
            config.executable = executable.to_string();
        }
        let wrapper_args = string_list(object, "wrapper_args");
        if !wrapper_args.is_empty() {
            config.wrapper_args = wrapper_args;
        }
    }
    config
}

fn parse_contree_config(value: &Value) -> Result<ContreeConfig> {
    let object = value
        .as_object()
        .context("contree config must be an object")?;
    let auth = object.get("contree_config").and_then(Value::as_object);
    let base_url = auth
        .and_then(|auth| auth.get("base_url"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| std::env::var("CONTREE_BASE_URL").ok())
        .unwrap_or_else(|| "https://api.contree.dev".into());
    let token = auth
        .and_then(|auth| auth.get("token"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| std::env::var("CONTREE_TOKEN").ok())
        .or_else(|| std::env::var("NEBIUS_API_KEY").ok())
        .context("Contree token is required")?;
    let project_id = auth
        .and_then(|auth| auth.get("project_id"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| std::env::var("NEBIUS_PROJECT_ID").ok())
        .unwrap_or_default();
    let interpreter = string_list(object, "interpreter");
    Ok(ContreeConfig {
        base_url,
        token,
        project_id,
        image: object
            .get("image")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        image_tag: object
            .get("image_tag")
            .and_then(Value::as_str)
            .map(str::to_string),
        cwd: object
            .get("cwd")
            .and_then(Value::as_str)
            .unwrap_or("/")
            .to_string(),
        cwd_auto_create: object
            .get("cwd_auto_create")
            .and_then(Value::as_bool)
            .unwrap_or(true),
        env: env_map(object),
        forward_env: string_list(object, "forward_env"),
        interpreter: if interpreter.is_empty() {
            vec!["bash".into(), "-c".into()]
        } else {
            interpreter
        },
        timeout: seconds(object, "timeout", 100),
        import_username: object
            .get("import_username")
            .and_then(Value::as_str)
            .map(str::to_string),
        import_password: object
            .get("import_password")
            .and_then(Value::as_str)
            .map(str::to_string),
    })
}

fn parse_swerex_docker_config(value: &Value) -> SwerexDockerConfig {
    let object = value.as_object();
    let mut config = SwerexDockerConfig::default();
    if let Some(object) = object {
        config.image = object
            .get("image")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        config.cwd = object
            .get("cwd")
            .and_then(Value::as_str)
            .unwrap_or("/")
            .to_string();
        config.timeout = seconds(object, "timeout", 30);
        config.env = env_map(object);
        config.host = object
            .get("host")
            .and_then(Value::as_str)
            .map(str::to_string);
        config.port = object
            .get("port")
            .and_then(Value::as_u64)
            .map(|port| port as u16);
        config.auth_token = object
            .get("auth_token")
            .and_then(Value::as_str)
            .map(str::to_string);
        if let Some(runtime) = object.get("container_runtime").and_then(Value::as_str) {
            config.container_runtime = runtime.to_string();
        }
        config.container_timeout = seconds(object, "container_timeout", 60);
    }
    config
}

fn parse_modal_config(value: &Value) -> SwerexModalConfig {
    let object = value.as_object();
    let mut config = SwerexModalConfig::default();
    if let Some(object) = object {
        config.host = object
            .get("host")
            .and_then(Value::as_str)
            .map(str::to_string);
        config.port = object
            .get("port")
            .and_then(Value::as_u64)
            .map(|port| port as u16);
        config.auth_token = object
            .get("auth_token")
            .and_then(Value::as_str)
            .map(str::to_string);
        config.cwd = object
            .get("cwd")
            .and_then(Value::as_str)
            .unwrap_or("/")
            .to_string();
        config.timeout = seconds(object, "timeout", 30);
        config.env = env_map(object);
    }
    config
}

async fn build_environment(value: &Value) -> Result<AnyEnvironment> {
    let class = value
        .get("environment_class")
        .and_then(Value::as_str)
        .unwrap_or("local");
    let lower = class.to_ascii_lowercase();
    if lower == "local" || lower.ends_with(".localenvironment") {
        Ok(AnyEnvironment::Local(LocalEnvironment::new(
            parse_local_config(value),
        )?))
    } else if lower == "docker" || lower.ends_with(".dockerenvironment") {
        Ok(AnyEnvironment::Docker(DockerEnvironment::new(
            parse_docker_config(value),
        )?))
    } else if lower == "singularity" || lower.ends_with(".singularityenvironment") {
        Ok(AnyEnvironment::Singularity(SingularityEnvironment::new(
            parse_singularity_config(value),
        )?))
    } else if lower == "bubblewrap" || lower.ends_with(".bubblewrapenvironment") {
        Ok(AnyEnvironment::Bubblewrap(BubblewrapEnvironment::new(
            parse_bubblewrap_config(value),
        )?))
    } else if lower == "contree" || lower.ends_with(".contreeenvironment") {
        Ok(AnyEnvironment::Contree(
            ContreeEnvironment::new(parse_contree_config(value)?).await?,
        ))
    } else if lower == "swerex_docker" || lower.ends_with(".swerexdockerenvironment") {
        Ok(AnyEnvironment::SweRexDocker(
            SwerexDockerEnvironment::new(parse_swerex_docker_config(value)).await?,
        ))
    } else if lower == "swerex_modal" || lower.ends_with(".swerexmodalenvironment") {
        Ok(AnyEnvironment::SweRexModal(
            SwerexModalEnvironment::new(parse_modal_config(value)).await?,
        ))
    } else {
        bail!("Unknown environment type: {class}")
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
    let env = build_environment(&environment_value).await?;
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

fn read_line(prompt: &str) -> String {
    print!("{prompt}");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    let _ = std::io::stdin().read_line(&mut line);
    line.trim_end_matches(['\r', '\n']).to_string()
}

fn write_env_key(key: &str, value: &str) -> Result<()> {
    let path = global_config_file();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let existing = std::fs::read_to_string(&path).unwrap_or_default();
    let prefix = format!("{key}=");
    let mut lines: Vec<String> = existing
        .lines()
        .filter(|line| !line.starts_with(&prefix))
        .map(str::to_string)
        .collect();
    lines.push(format!("{key}={value}"));
    std::fs::write(&path, lines.join("\n") + "\n")?;
    Ok(())
}

fn unset_env_key(key: &str) -> Result<()> {
    let path = global_config_file();
    let existing = std::fs::read_to_string(&path).unwrap_or_default();
    let prefix = format!("{key}=");
    let lines: Vec<String> = existing
        .lines()
        .filter(|line| !line.starts_with(&prefix))
        .map(str::to_string)
        .collect();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(
        &path,
        lines.join("\n") + if lines.is_empty() { "" } else { "\n" },
    )?;
    Ok(())
}

fn run_config_cli(args: &[OsString]) -> ExitCode {
    let words: Vec<&str> = args.iter().filter_map(|arg| arg.to_str()).collect();
    let result = match words.as_slice() {
        [] | ["--help"] => {
            print!("{HELP_CONFIG}");
            Ok(())
        }
        ["set", rest @ ..] => {
            let key = rest
                .first()
                .map(|value| (*value).to_string())
                .unwrap_or_else(|| read_line("Enter the key to set: "));
            let value = rest
                .get(1)
                .map(|value| (*value).to_string())
                .unwrap_or_else(|| read_line(&format!("Enter the value for {key}: ")));
            write_env_key(&key, &value)
        }
        ["unset", rest @ ..] => {
            let key = rest
                .first()
                .map(|value| (*value).to_string())
                .unwrap_or_else(|| read_line("Enter the key to unset: "));
            unset_env_key(&key)
        }
        ["setup"] => (|| -> Result<()> {
            let model = read_line("Enter your default model: ");
            if !model.is_empty() {
                write_env_key("MSWEA_MODEL_NAME", &model)?;
            }
            let key_name = read_line("Enter your API key name: ");
            if !key_name.is_empty() {
                let key_value = read_line("Enter your API key value: ");
                if !key_value.is_empty() {
                    write_env_key(&key_name, &key_value)?;
                }
            }
            write_env_key("MSWEA_CONFIGURED", "true")
        })(),
        ["edit"] => {
            let editor = std::env::var("EDITOR").unwrap_or_else(|_| "nano".into());
            let path = global_config_file();
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            std::process::Command::new(editor)
                .arg(path)
                .status()
                .map(|_| ())
                .map_err(anyhow::Error::from)
        }
        _ => {
            print!("{HELP_CONFIG}");
            Ok(())
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error:?}");
            ExitCode::from(1)
        }
    }
}

fn run_inspector_cli(args: &[OsString]) -> ExitCode {
    let paths: Vec<PathBuf> = args.iter().map(PathBuf::from).collect();
    match inspector::run(&paths) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error:?}");
            ExitCode::from(1)
        }
    }
}

fn run_hello_world_cli(args: &[OsString]) -> ExitCode {
    let words: Vec<String> = args
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let mut task = None;
    let mut model = None;
    let mut index = 0;
    while index < words.len() {
        match words[index].as_str() {
            "-t" | "--task" => {
                task = words.get(index + 1).cloned();
                index += 2;
            }
            "-m" | "--model" => {
                model = words.get(index + 1).cloned();
                index += 2;
            }
            _ => index += 1,
        }
    }
    let task = task.unwrap_or_else(|| read_line("Task: "));
    let args = MiniArgs {
        model_name: model,
        model_class: None,
        agent_class: Some("default".into()),
        environment_class: None,
        task: Some(task),
        yolo: true,
        cost_limit: None,
        config_spec: vec!["default.yaml".into()],
        output: None,
        exit_immediately: true,
    };
    let Some(runtime) = tokio::runtime::Runtime::new().ok() else {
        return ExitCode::from(1);
    };
    match runtime.block_on(run_mini(args)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error:?}");
            ExitCode::from(1)
        }
    }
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
    if program == "mini-extra" {
        return match args.get(1).and_then(|arg| arg.to_str()) {
            Some("config") => Some(run_config_cli(&args[2..])),
            Some("inspect" | "i" | "inspector") => Some(run_inspector_cli(&args[2..])),
            _ => None,
        };
    }
    if program == "config" {
        return Some(run_config_cli(&args[1..]));
    }
    if program == "inspector" || program == "i" {
        return Some(run_inspector_cli(&args[1..]));
    }
    if program == "hello-world" {
        return Some(run_hello_world_cli(&args[1..]));
    }
    None
}
