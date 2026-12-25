pub mod benchmark;
pub mod logging;
mod setup;

use crate::agent::interactive::{
    InteractiveAgent, InteractiveConfig, InteractiveMode, StdinPrompt,
};
use crate::agent::{AgentConfig, DefaultAgent, StreamSink};
use crate::config::{
    builtin_config_dir, get_config_from_spec, global_config_dir, global_config_file,
    recursive_merge,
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
    AnyModel, CostTracking, DeterministicModel, DeterministicModelConfig, ModelPricing,
    ProviderModel, ProviderModelConfig, ProviderProtocol, SextantModel, SextantModelConfig,
    ThinkingLevel, model_kind_from_class, shared_stats,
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
    pub base_url: Option<String>,
    pub thinking_level: Option<String>,
    pub agent_class: Option<String>,
    pub environment_class: Option<String>,
    pub task: Option<String>,
    pub yolo: bool,
    pub cost_limit: Option<f64>,
    pub config_spec: Vec<String>,
    pub output: Option<PathBuf>,
    pub exit_immediately: bool,
    pub stream: bool,
    pub parallel_tools: bool,
    pub session: Option<PathBuf>,
    pub resume: Option<PathBuf>,
}

pub fn mini_command() -> Command {
    Command::new("mini")
        .about(
            "Run mini-SWE-agent in your local environment.\n\nMore information about the usage: https://mini-swe-agent.com/latest/usage/mini/",
        )
        .arg(Arg::new("model").short('m').long("model").value_name("MODEL"))
        .arg(Arg::new("model-class").long("model-class").value_name("MODEL_CLASS"))
        .arg(Arg::new("base-url").long("base-url").value_name("URL"))
        .arg(
            Arg::new("thinking-level")
                .long("thinking-level")
                .value_name("LEVEL"),
        )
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
        .arg(
            Arg::new("stream")
                .long("stream")
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("parallel-tools")
                .long("parallel-tools")
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("session")
                .long("session")
                .value_name("PATH")
                .value_parser(clap::value_parser!(PathBuf)),
        )
        .arg(
            Arg::new("resume")
                .long("resume")
                .value_name("PATH")
                .value_parser(clap::value_parser!(PathBuf)),
        )
}

pub fn parse_mini_args(args: &[OsString]) -> std::result::Result<MiniArgs, clap::Error> {
    let matches = mini_command().try_get_matches_from(args)?;
    Ok(MiniArgs {
        model_name: matches.get_one::<String>("model").cloned(),
        model_class: matches.get_one::<String>("model-class").cloned(),
        base_url: matches.get_one::<String>("base-url").cloned(),
        thinking_level: matches.get_one::<String>("thinking-level").cloned(),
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
        stream: matches.get_flag("stream"),
        parallel_tools: matches.get_flag("parallel-tools"),
        session: matches.get_one::<PathBuf>("session").cloned(),
        resume: matches.get_one::<PathBuf>("resume").cloned(),
    })
}

pub(crate) fn parse_context_config(value: &Value) -> Result<ContextConfig> {
    let mut config = ContextConfig::default();
    let Some(object) = value.as_object() else {
        return Ok(config);
    };
    if let Some(kind) = object.get("context_class").and_then(Value::as_str) {
        let lower = kind.to_ascii_lowercase();
        config.kind = if lower == "full" || lower.ends_with(".fullcontext") {
            ContextKind::Full
        } else if lower == "truncate" || lower.ends_with(".truncatecontext") {
            ContextKind::Truncate
        } else if lower == "compact" || lower.ends_with(".compactcontext") {
            ContextKind::Compact
        } else {
            bail!(
                "Unknown context type: {kind} (resolved to {kind}, available: full, truncate, compact)"
            );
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
    Ok(config)
}

pub(crate) fn parse_agent_config(value: &Value) -> Result<AgentConfig> {
    let mut config = AgentConfig::default();
    let Some(object) = value.as_object() else {
        return Ok(config);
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
    if let Some(path) = object.get("session_path").and_then(Value::as_str) {
        config.session_path = Some(PathBuf::from(path));
    }
    if let Some(stream) = object.get("stream").and_then(Value::as_bool) {
        config.stream = stream;
    }
    if let Some(parallel) = object
        .get("parallel_tool_calls")
        .or_else(|| object.get("parallel_tools"))
        .and_then(Value::as_bool)
    {
        config.parallel_tool_calls = parallel;
    }
    if let Some(context) = object.get("context") {
        config.context = parse_context_config(context)?;
        config.context_value = context.clone();
    }
    Ok(config)
}

pub(crate) fn parse_interactive_config(value: &Value) -> InteractiveConfig {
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

pub(crate) fn parse_deterministic_config(value: &Value) -> Result<DeterministicModelConfig> {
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

fn parse_thinking_level(value: Option<&Value>) -> Result<Option<ThinkingLevel>> {
    let Some(value) = value else {
        return Ok(None);
    };
    let text = value
        .as_str()
        .context("model.thinking_level must be a string")?;
    ThinkingLevel::parse(text).map(Some).with_context(|| {
        format!(
            "Unknown thinking level: {text} (available: off, minimal, low, medium, high, xhigh, max)"
        )
    })
}

pub(crate) fn parse_sextant_config(value: &Value) -> Result<SextantModelConfig> {
    let object = value
        .as_object()
        .context("model config must be an object")?;
    let model_name = object
        .get("model_name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let base_url = object
        .get("base_url")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| std::env::var("SEXTANT_BASE_URL").ok())
        .unwrap_or_else(|| "http://127.0.0.1:24080".into());
    let cost_tracking = match object
        .get("cost_tracking")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| std::env::var("MSWEA_COST_TRACKING").unwrap_or_default())
        .as_str()
    {
        "ignore_errors" => CostTracking::IgnoreErrors,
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
        thinking_level: parse_thinking_level(object.get("thinking_level"))?,
    })
}

fn non_empty_env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

fn parse_model_pricing(value: &Value) -> Result<Option<ModelPricing>> {
    let Some(object) = value.as_object() else {
        return Ok(None);
    };
    let input = object
        .get("input")
        .and_then(Value::as_f64)
        .context("model.pricing.input must be a number (USD per million tokens)")?;
    let output = object
        .get("output")
        .and_then(Value::as_f64)
        .context("model.pricing.output must be a number (USD per million tokens)")?;
    let cache = object.get("cache").and_then(Value::as_f64).unwrap_or(0.0);
    Ok(Some(ModelPricing {
        input,
        output,
        cache,
    }))
}

fn provider_api_key(
    protocol: ProviderProtocol,
    model_name: &str,
    base_url: &str,
    explicit: Option<&str>,
) -> Option<String> {
    if let Some(key) = explicit.filter(|key| !key.is_empty()) {
        return Some(key.to_string());
    }
    let lower_model = model_name.to_ascii_lowercase();
    let lower_base = base_url.to_ascii_lowercase();
    let mut candidates: Vec<&str> = Vec::new();
    if lower_base.contains("openrouter") || lower_model.starts_with("openrouter/") {
        candidates.extend(["OPENROUTER_API_KEY", "OR_API_KEY"]);
    }
    match protocol {
        ProviderProtocol::AnthropicMessages => candidates.push("ANTHROPIC_API_KEY"),
        ProviderProtocol::OpenAiChat => {
            if lower_model.starts_with("anthropic/")
                || lower_model.contains("claude")
                || lower_model.contains("sonnet")
                || lower_model.contains("opus")
            {
                candidates.push("ANTHROPIC_API_KEY");
            } else if lower_model.starts_with("deepseek/") {
                candidates.push("DEEPSEEK_API_KEY");
            } else if lower_model.starts_with("gemini/") {
                candidates.push("GEMINI_API_KEY");
            } else if lower_model.starts_with("groq/") {
                candidates.push("GROQ_API_KEY");
            } else if lower_model.starts_with("xai/") {
                candidates.push("XAI_API_KEY");
            } else {
                candidates.push("OPENAI_API_KEY");
            }
        }
    }
    candidates.push("LLM_API_KEY");
    candidates.into_iter().find_map(non_empty_env)
}

fn parse_provider_config(value: &Value, protocol: ProviderProtocol) -> Result<ProviderModelConfig> {
    let object = value
        .as_object()
        .context("model config must be an object")?;
    let model_name = object
        .get("model_name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let model_kwargs = object
        .get("model_kwargs")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let env_base_url = match protocol {
        ProviderProtocol::OpenAiChat => {
            non_empty_env("OPENAI_BASE_URL").or_else(|| non_empty_env("OPENAI_API_BASE"))
        }
        ProviderProtocol::AnthropicMessages => non_empty_env("ANTHROPIC_BASE_URL"),
    };
    let base_url = object
        .get("base_url")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .or_else(|| {
            model_kwargs
                .get("api_base")
                .or_else(|| model_kwargs.get("base_url"))
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())
                .map(str::to_string)
        })
        .or(env_base_url)
        .unwrap_or_else(|| ProviderModelConfig::new(protocol).base_url);
    let cost_tracking = match object
        .get("cost_tracking")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| std::env::var("MSWEA_COST_TRACKING").unwrap_or_default())
        .as_str()
    {
        "ignore_errors" => CostTracking::IgnoreErrors,
        _ => CostTracking::Default,
    };
    let explicit_api_key = object
        .get("api_key")
        .and_then(Value::as_str)
        .or_else(|| model_kwargs.get("api_key").and_then(Value::as_str));
    let api_key = provider_api_key(protocol, &model_name, &base_url, explicit_api_key);
    let pricing = object
        .get("pricing")
        .map(parse_model_pricing)
        .transpose()?
        .flatten();
    Ok(ProviderModelConfig {
        protocol,
        base_url,
        model_name,
        model_kwargs,
        context_window: object
            .get("context_window")
            .and_then(Value::as_u64)
            .map(|value| value as usize),
        cost_tracking,
        api_key,
        pricing,
        cost_per_call: object.get("cost_per_call").and_then(Value::as_f64),
        thinking_level: parse_thinking_level(object.get("thinking_level"))?,
    })
}

/// Returns the direct-provider protocol when the config opts into one. Sextant stays the default
/// for every legacy `model_class` alias that does not name a direct protocol.
fn direct_protocol(model_config: &Value) -> Result<Option<ProviderProtocol>> {
    let Some(object) = model_config.as_object() else {
        return Ok(None);
    };
    if let Some(protocol) = object.get("protocol").and_then(Value::as_str) {
        return match protocol.to_ascii_lowercase().as_str() {
            "openai" | "openai_chat" | "openai-chat" | "chat_completions" | "openai_compatible" => {
                Ok(Some(ProviderProtocol::OpenAiChat))
            }
            "anthropic" | "anthropic_messages" | "anthropic-messages" | "messages" => {
                Ok(Some(ProviderProtocol::AnthropicMessages))
            }
            other => bail!("Unknown model protocol: {other} (available: openai, anthropic)"),
        };
    }
    let model_class = object
        .get("model_class")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_lowercase();
    if matches!(
        model_class.as_str(),
        "openai" | "openai_compatible" | "openai_chat"
    ) || model_class.ends_with(".openaimodel")
        || model_class.ends_with(".openaichatmodel")
    {
        return Ok(Some(ProviderProtocol::OpenAiChat));
    }
    if matches!(model_class.as_str(), "anthropic" | "anthropic_messages")
        || model_class.ends_with(".anthropicmodel")
        || model_class.ends_with(".anthropicmessagesmodel")
    {
        return Ok(Some(ProviderProtocol::AnthropicMessages));
    }
    if let Some(provider) = object
        .get("model_kwargs")
        .and_then(|kwargs| kwargs.get("custom_llm_provider"))
        .and_then(Value::as_str)
    {
        return match provider.to_ascii_lowercase().as_str() {
            "openai" | "openai_like" | "openai-like" | "hosted_vllm" | "vllm" | "ollama"
            | "openrouter" | "deepseek" | "gemini" | "groq" | "xai" | "together"
            | "together_ai" | "fireworks" | "fireworks_ai" => {
                Ok(Some(ProviderProtocol::OpenAiChat))
            }
            "anthropic" => Ok(Some(ProviderProtocol::AnthropicMessages)),
            _ => Ok(None),
        };
    }
    Ok(None)
}

fn read_task_from_stdin() -> Result<String> {
    if std::io::stdin().is_terminal() {
        println!("What do you want to do?");
        let task = read_line("> ");
        println!("Got that, thanks!");
        return Ok(task.trim().to_string());
    }
    let mut task = String::new();
    std::io::stdin()
        .read_to_string(&mut task)
        .context("failed to read task from stdin")?;
    Ok(task.trim().to_string())
}

const HELP_MINI: &str = include_str!("help/mini-help.txt");
pub(crate) const HELP_MINI_EXTRA: &str = include_str!("help/mini-extra-help.txt");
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

pub(crate) fn help_for(args: &[OsString]) -> Option<&'static str> {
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

pub(crate) fn format_specs(specs: &[String]) -> String {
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

fn print_messages(messages: &[Message], n_calls: u64, cost: f64, skip_assistant_content: bool) {
    let mut first_user = true;
    for message in messages {
        let content = message_content(message);
        match message.role.as_str() {
            "system" => print!("\nSystem:\n{content}\n"),
            "user" => {
                print!("\nUser:\n{content}\n");
                if first_user {
                    println!("{}", "─".repeat(logging::console_width()));
                    first_user = false;
                }
            }
            "assistant" => {
                if !skip_assistant_content {
                    print!("\nmini-swe-agent (step {n_calls}, ${cost:.2}):\n{content}\n");
                }
            }
            "tool" => print!("\nTool:\n{content}\n"),
            "exit" => print!("\nExit:\n{content}\n"),
            other => print!("\n{}:\n{content}\n", other),
        }
    }
}

pub(crate) enum AnyEnvironment {
    Local(LocalEnvironment),
    Docker(DockerEnvironment),
    Singularity(SingularityEnvironment),
    Bubblewrap(BubblewrapEnvironment),
    Contree(ContreeEnvironment),
    SweRexDocker(SwerexDockerEnvironment),
    SweRexModal(SwerexModalEnvironment),
}

impl AnyEnvironment {
    pub(crate) fn docker_container_id(&self) -> Option<&str> {
        match self {
            Self::Docker(env) => env.container_id(),
            _ => None,
        }
    }

    pub(crate) fn docker_executable(&self) -> Option<&str> {
        match self {
            Self::Docker(env) => Some(env.executable()),
            _ => None,
        }
    }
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

    fn as_any(&self) -> Option<&dyn std::any::Any> {
        Some(self)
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

pub(crate) async fn build_environment(value: &Value) -> Result<AnyEnvironment> {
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

pub(crate) enum AnyAgent {
    Default(DefaultAgent<AnyModel, AnyEnvironment>),
    Interactive(InteractiveAgent<AnyModel, AnyEnvironment>),
}

pub(crate) fn build_agent(
    model: AnyModel,
    env: AnyEnvironment,
    agent_value: &Value,
    default_type: &str,
) -> Result<AnyAgent> {
    let agent_config = parse_agent_config(agent_value)?;
    let agent_class = agent_value
        .get("agent_class")
        .and_then(Value::as_str)
        .unwrap_or(default_type);
    if agent_class == "default" || agent_class.ends_with(".DefaultAgent") {
        Ok(AnyAgent::Default(DefaultAgent::new(
            model,
            env,
            agent_config,
        )?))
    } else if agent_class == "interactive" || agent_class.ends_with(".InteractiveAgent") {
        let interactive_config = parse_interactive_config(agent_value);
        Ok(AnyAgent::Interactive(InteractiveAgent::new(
            model,
            env,
            agent_config,
            interactive_config,
            Box::new(StdinPrompt),
        )?))
    } else {
        bail!(
            "Unknown agent type: {agent_class} (resolved to {agent_class}, available: default, interactive)"
        )
    }
}

#[derive(Default)]
struct CliStreamSink {
    step: u64,
}

impl StreamSink for CliStreamSink {
    fn on_start(&mut self) {
        self.step += 1;
        println!("\nmini-swe-agent (step {}, streaming):", self.step);
    }

    fn on_token(&mut self, token: &str) {
        print!("{token}");
        let _ = std::io::stdout().flush();
    }

    fn on_end(&mut self) {
        println!();
    }
}

impl AnyAgent {
    pub(crate) fn set_stream_sink(&mut self, sink: Box<dyn StreamSink>) {
        match self {
            Self::Default(agent) => agent.set_stream_sink(sink),
            Self::Interactive(agent) => agent.set_stream_sink(sink),
        }
    }

    pub(crate) async fn run(&mut self, task: &str, extra_vars: Value) -> Result<Value> {
        self.run_with_streaming(task, extra_vars, false).await
    }

    pub(crate) async fn run_with_streaming(
        &mut self,
        task: &str,
        extra_vars: Value,
        streamed: bool,
    ) -> Result<Value> {
        match self {
            Self::Default(agent) => agent.run(task, extra_vars).await,
            Self::Interactive(agent) => {
                let result = agent.run(task, extra_vars).await;
                print_messages(
                    &agent.inner.messages,
                    agent.inner.n_calls,
                    agent.inner.cost,
                    streamed,
                );
                result
            }
        }
    }

    pub(crate) async fn resume(&mut self, path: &std::path::Path, streamed: bool) -> Result<Value> {
        match self {
            Self::Default(agent) => agent.resume(path).await,
            Self::Interactive(agent) => {
                let result = agent.resume(path).await;
                print_messages(
                    &agent.inner.messages,
                    agent.inner.n_calls,
                    agent.inner.cost,
                    streamed,
                );
                result
            }
        }
    }
}

pub(crate) async fn run_with_model(
    model: AnyModel,
    config: &Value,
    task: &str,
    resume_path: Option<&std::path::Path>,
) -> Result<()> {
    let agent_value = config.get("agent").cloned().unwrap_or_else(|| json!({}));
    let agent_config = parse_agent_config(&agent_value)?;
    let output_path = agent_config.output_path;
    let streamed = agent_config.stream;
    let environment_value = config
        .get("environment")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let env = build_environment(&environment_value).await?;
    let mut agent = build_agent(model, env, &agent_value, "interactive")?;
    if streamed {
        agent.set_stream_sink(Box::new(CliStreamSink::default()));
    }
    if let Some(path) = resume_path {
        agent.resume(path, streamed).await?;
    } else {
        agent.run_with_streaming(task, json!({}), streamed).await?;
    }
    if let Some(path) = output_path {
        println!("Saved trajectory to '{}'", path.display());
    }
    Ok(())
}

fn resolve_model_name(model_config: &Value) -> Result<String> {
    if let Some(name) = model_config
        .get("model_name")
        .and_then(Value::as_str)
        .filter(|name| !name.is_empty())
    {
        return Ok(name.to_string());
    }
    if let Some(name) = std::env::var("MSWEA_MODEL_NAME")
        .ok()
        .filter(|name| !name.is_empty())
    {
        return Ok(name);
    }
    bail!("No default model set. Please run `mini-extra config setup` to set one.")
}

fn model_class_known(spec: &str) -> bool {
    let lower = spec.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "litellm"
            | "litellm_textbased"
            | "litellm_response"
            | "openrouter"
            | "openrouter_textbased"
            | "openrouter_response"
            | "portkey"
            | "portkey_response"
            | "requesty"
            | "deterministic"
            | "openai"
            | "openai_compatible"
            | "openai_chat"
            | "anthropic"
            | "anthropic_messages"
    ) || [
        ".litellmmodel",
        ".litellmtextbasedmodel",
        ".litellmresponsemodel",
        ".openroutermodel",
        ".openroutertextbasedmodel",
        ".openrouterresponsemodel",
        ".portkeymodel",
        ".portkeyresponseapimodel",
        ".requestymodel",
        ".deterministicmodel",
        ".openaimodel",
        ".openaichatmodel",
        ".anthropicmodel",
        ".anthropicmessagesmodel",
    ]
    .iter()
    .any(|suffix| lower.ends_with(suffix))
}

pub(crate) fn build_model(model_config: &Value) -> Result<AnyModel> {
    let model_name = resolve_model_name(model_config)?;
    let model_class = model_config
        .get("model_class")
        .and_then(Value::as_str)
        .unwrap_or("");
    if !model_class.is_empty() && !model_class_known(model_class) {
        bail!(
            "Unknown model class: {model_class} (resolved to {model_class}, available: litellm, litellm_textbased, litellm_response, openrouter, openrouter_textbased, openrouter_response, portkey, portkey_response, requesty, deterministic, openai, openai_compatible, openai_chat, anthropic, anthropic_messages)"
        );
    }
    if model_class == "deterministic" || model_class.ends_with(".DeterministicModel") {
        let mut config = parse_deterministic_config(model_config)?;
        config.model_name = model_name;
        Ok(AnyModel::Deterministic(DeterministicModel::new(config)?))
    } else if let Some(protocol) = direct_protocol(model_config)? {
        let mut config = parse_provider_config(model_config, protocol)?;
        config.model_name = model_name;
        Ok(AnyModel::Provider(ProviderModel::new(
            config,
            shared_stats(),
        )?))
    } else {
        let mut config = parse_sextant_config(model_config)?;
        config.model_name = model_name;
        Ok(AnyModel::Sextant(SextantModel::new(
            config,
            shared_stats(),
        )?))
    }
}

async fn configure_if_first_time() -> Result<()> {
    if std::env::var("MSWEA_CONFIGURED")
        .map(|value| value.is_empty())
        .unwrap_or(true)
    {
        let width = logging::console_width();
        println!("{}", "─".repeat(width));
        tokio::task::spawn_blocking(run_setup)
            .await
            .map_err(|_| anyhow::anyhow!("setup task failed"))??;
        println!("{}", "─".repeat(width));
    }
    Ok(())
}

pub async fn run_mini(args: MiniArgs) -> Result<()> {
    configure_if_first_time().await?;
    let config_spec = if args.config_spec.is_empty() {
        vec![default_mini_config()]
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
    if args.stream {
        agent_overrides.insert("stream".into(), json!(true));
    }
    if args.parallel_tools {
        agent_overrides.insert("parallel_tool_calls".into(), json!(true));
    }
    if let Some(session) = &args.session {
        agent_overrides.insert("session_path".into(), json!(session.display().to_string()));
    } else if let Some(resume) = &args.resume {
        agent_overrides.insert("session_path".into(), json!(resume.display().to_string()));
    }
    if let Some(output) = &args.output {
        agent_overrides.insert("output_path".into(), json!(output.display().to_string()));
    } else {
        agent_overrides.insert(
            "output_path".into(),
            json!(
                global_config_dir()
                    .join("last_mini_run.traj.json")
                    .display()
                    .to_string()
            ),
        );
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
    if let Some(base_url) = &args.base_url {
        model_overrides.insert("base_url".into(), json!(base_url));
    }
    if let Some(thinking_level) = &args.thinking_level {
        model_overrides.insert("thinking_level".into(), json!(thinking_level));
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

    let task = if let Some(task) = config
        .get("run")
        .and_then(|run| run.get("task"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| args.task.clone())
    {
        task
    } else if args.resume.is_some() {
        String::new()
    } else {
        read_task_from_stdin()?
    };
    let model_config = config.get("model").cloned().unwrap_or_else(|| json!({}));
    run_with_model(
        build_model(&model_config)?,
        &config,
        &task,
        args.resume.as_deref(),
    )
    .await?;
    Ok(())
}

fn default_mini_config() -> String {
    std::env::var("MSWEA_MINI_CONFIG_PATH")
        .ok()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| builtin_config_dir().join("mini.yaml").display().to_string())
}

pub(crate) fn read_line(prompt: &str) -> String {
    print!("{prompt}");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    let _ = std::io::stdin().read_line(&mut line);
    line.trim_end_matches(['\r', '\n']).to_string()
}

/// Python's `dotenv.set_key(..., quote_mode="always")`: single-quote the value, escape `\\`
/// and `'`, replace an existing key in place or append it.
fn write_env_key(key: &str, value: &str) -> Result<()> {
    let path = global_config_file();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let existing = std::fs::read_to_string(&path).unwrap_or_default();
    let escaped = value.replace('\\', "\\\\").replace('\'', "\\'");
    let line = format!("{key}='{escaped}'");
    let mut out = String::new();
    let mut replaced = false;
    let mut missing_newline = false;
    for original in existing.split_inclusive('\n') {
        if crate::config::parse_dotenv_line(original)
            .is_some_and(|(existing_key, _)| existing_key == key)
        {
            out.push_str(&line);
            out.push('\n');
            replaced = true;
            continue;
        }
        out.push_str(original);
        missing_newline = !original.ends_with('\n');
    }
    if !replaced {
        if missing_newline {
            out.push('\n');
        }
        out.push_str(&line);
        out.push('\n');
    }
    std::fs::write(&path, out)?;
    Ok(())
}

fn unset_env_key(key: &str) -> Result<()> {
    let path = global_config_file();
    let Ok(existing) = std::fs::read_to_string(&path) else {
        eprintln!("Can't delete from {} - it doesn't exist.", path.display());
        return Ok(());
    };
    let mut out = String::new();
    let mut removed = false;
    for original in existing.split_inclusive('\n') {
        if crate::config::parse_dotenv_line(original)
            .is_some_and(|(existing_key, _)| existing_key == key)
        {
            removed = true;
            continue;
        }
        out.push_str(original);
    }
    if !removed {
        eprintln!(
            "Key {key} not removed from {} - key doesn't exist.",
            path.display()
        );
        return Ok(());
    }
    std::fs::write(&path, out)?;
    Ok(())
}

const SETUP_HELP: &str = "To get started, we need to set up your global config file.

You can edit it manually or use the mini-extra config set or mini-extra config edit commands.

This setup will ask you for your model and an API key.

Here's a few popular models and the required API keys:

anthropic/claude-opus-4-6-20260205 (ANTHROPIC_API_KEY)
openai/gpt-5.4 or openai/gpt-5.4-mini (OPENAI_API_KEY)
gemini/gemini-3-pro-preview (GEMINI_API_KEY)

Note: Please always include the provider (e.g., \"openai/\") in the model name.

You can leave any setting blank to skip it.

More information at https://mini-swe-agent.com/latest/quickstart/
To find the best model, check the leaderboard at https://swebench.com/";

fn print_wrapped(text: &str) {
    let width = logging::console_width();
    for line in logging::wrap_console(text, width) {
        println!("{line}");
    }
}

/// Reads one prompt line. When stdin is not a terminal, prompt_toolkit echoes the input followed
/// by `\r\n`; the Rust prompt does the same so piped runs look the same.
fn prompt_line(prompt: &str, default: &str) -> String {
    print!("{prompt}");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    let _ = std::io::stdin().read_line(&mut line);
    let line = line.trim_end_matches(['\r', '\n']);
    if !std::io::stdin().is_terminal() {
        print!("{line}\r\n");
        let _ = std::io::stdout().flush();
    }
    if line.is_empty() {
        default.to_string()
    } else {
        line.to_string()
    }
}

fn run_setup() -> Result<()> {
    if std::io::stdin().is_terminal() {
        setup::run_interactive_setup()
    } else {
        run_legacy_setup()
    }
}

fn run_legacy_setup() -> Result<()> {
    if !std::io::stdin().is_terminal() {
        eprintln!("Warning: Input is not a terminal (fd=0).");
    }
    print_wrapped(SETUP_HELP);
    println!();
    let default_model = std::env::var("MSWEA_MODEL_NAME").unwrap_or_default();
    let model = prompt_line(
        "Enter your default model (e.g., anthropic/claude-opus-4-6-20260205): ",
        &default_model,
    )
    .trim()
    .to_string();
    if !model.is_empty() {
        write_env_key("MSWEA_MODEL_NAME", &model)?;
    }
    print_wrapped(
        "If you already have your API keys set as environment variables, you can ignore the next question.",
    );
    let key_name = prompt_line("Enter your API key name (e.g., ANTHROPIC_API_KEY): ", "")
        .trim()
        .to_string();
    let mut key_value = String::new();
    if !key_name.is_empty() {
        let default_key = std::env::var(&key_name).unwrap_or_default();
        key_value = prompt_line(
            "Enter your API key value (e.g., sk-1234567890): ",
            &default_key,
        )
        .trim()
        .to_string();
        if !key_value.is_empty() {
            write_env_key(&key_name, &key_value)?;
        }
    }
    if key_value.is_empty() {
        print_wrapped(
            "API key setup not completed. Totally fine if you have your keys as environment variables.",
        );
    }
    // Ask for the sextant endpoint only in an interactive terminal so piped setup scripts keep
    // the original prompt sequence; non-interactive users can set SEXTANT_BASE_URL directly.
    if std::io::stdin().is_terminal() {
        let default_url = std::env::var("SEXTANT_BASE_URL").unwrap_or_default();
        let url = prompt_line(
            "Enter your sextant base URL (leave blank for http://127.0.0.1:24080): ",
            &default_url,
        )
        .trim()
        .to_string();
        if !url.is_empty() {
            write_env_key("SEXTANT_BASE_URL", &url)?;
        }
    }
    write_env_key("MSWEA_CONFIGURED", "true")?;
    crate::config::reload_config();
    println!();
    print_wrapped("Config finished. If you want to revisit it, run mini-extra config setup.");
    Ok(())
}

const RECORDED_CONFIG_FILE: &str = "/tmp/mini-swe-agent-record-global/.env";

/// Replaces the recorded global config path in the static help text with the current one, keeping
/// the panel line width. Returns the text unchanged when the paths already agree.
pub(crate) fn render_help(text: &str) -> String {
    let path = global_config_file().display().to_string();
    if !text.contains(RECORDED_CONFIG_FILE) || path == RECORDED_CONFIG_FILE {
        return text.to_string();
    }
    let mut out = String::new();
    for (index, line) in text.lines().enumerate() {
        if index > 0 {
            out.push('\n');
        }
        if let Some(at) = line.find(RECORDED_CONFIG_FILE) {
            let prefix = &line[..at];
            let suffix = line[at + RECORDED_CONFIG_FILE.len()..].trim_end();
            let content = format!("{prefix}{path}{suffix}");
            let width = line.chars().count();
            let content_chars = content.chars().count();
            if content_chars <= width {
                out.push_str(&content);
                out.push_str(&" ".repeat(width - content_chars));
            } else {
                out.push_str(&content.chars().take(width).collect::<String>());
            }
        } else {
            out.push_str(line);
        }
    }
    if text.ends_with('\n') {
        out.push('\n');
    }
    out
}

pub(crate) fn run_config_cli(args: &[OsString]) -> ExitCode {
    let words: Vec<&str> = args.iter().filter_map(|arg| arg.to_str()).collect();
    if words.is_empty() {
        let help = render_help(HELP_CONFIG);
        print!("{}", help.strip_suffix('\n').unwrap_or(&help));
        return ExitCode::from(2);
    }
    let result = match words.as_slice() {
        ["--help"] => {
            print!("{}", render_help(HELP_CONFIG));
            Ok(())
        }
        ["set", rest @ ..] => {
            let key = rest
                .first()
                .map(|value| (*value).to_string())
                .unwrap_or_else(|| prompt_line("Enter the key to set: ", ""));
            let value = rest
                .get(1)
                .map(|value| (*value).to_string())
                .unwrap_or_else(|| prompt_line(&format!("Enter the value for {key}: "), ""));
            write_env_key(&key, &value).map(|()| crate::config::reload_config())
        }
        ["unset", rest @ ..] => {
            let key = rest
                .first()
                .map(|value| (*value).to_string())
                .unwrap_or_else(|| prompt_line("Enter the key to unset: ", ""));
            unset_env_key(&key).map(|()| crate::config::reload_config())
        }
        ["setup"] => run_setup(),
        ["edit"] => {
            let editor = std::env::var("EDITOR").unwrap_or_else(|_| "nano".into());
            let path = global_config_file();
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            crate::environment::process::command_for(&editor)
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

fn collect_traj_files(dir: &std::path::Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_traj_files(&path, out);
        } else if path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.ends_with(".traj.json"))
        {
            out.push(path);
        }
    }
}

fn collect_trajectory_paths(path: &std::path::Path) -> std::result::Result<Vec<PathBuf>, String> {
    if path.is_file() {
        return Ok(vec![path.to_path_buf()]);
    }
    if path.is_dir() {
        let mut files = Vec::new();
        collect_traj_files(path, &mut files);
        files.sort();
        if files.is_empty() {
            return Err(format!("No trajectory files found in '{}'", path.display()));
        }
        return Ok(files);
    }
    Err(format!("Error: Path '{}' does not exist", path.display()))
}

pub(crate) fn run_inspector_cli(args: &[OsString]) -> ExitCode {
    let matches = match Command::new("inspector")
        .arg(Arg::new("path").default_value("."))
        .arg(
            Arg::new("reasoning")
                .long("reasoning")
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("no-reasoning")
                .long("no-reasoning")
                .action(ArgAction::SetTrue),
        )
        .try_get_matches_from(
            std::iter::once(OsString::from("inspector")).chain(args.iter().cloned()),
        ) {
        Ok(matches) => matches,
        Err(error) => {
            let _ = error.print();
            return ExitCode::from(2);
        }
    };
    let path = PathBuf::from(
        matches
            .get_one::<String>("path")
            .map(String::as_str)
            .unwrap_or("."),
    );
    let show_reasoning = if matches.get_flag("reasoning") {
        true
    } else {
        !matches.get_flag("no-reasoning")
    };
    let paths = match collect_trajectory_paths(&path) {
        Ok(paths) => paths,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::from(2);
        }
    };
    match inspector::run(&paths, show_reasoning) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error:?}");
            ExitCode::from(1)
        }
    }
}

pub(crate) fn run_hello_world_cli(args: &[OsString]) -> ExitCode {
    let words: Vec<String> = args
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let mut task = None;
    let mut model = None;
    let mut base_url = None;
    let mut thinking_level = None;
    let mut stream = false;
    let mut parallel_tools = false;
    let mut session = None;
    let mut resume = None;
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
            "--base-url" => {
                base_url = words.get(index + 1).cloned();
                index += 2;
            }
            "--thinking-level" => {
                thinking_level = words.get(index + 1).cloned();
                index += 2;
            }
            "--stream" => {
                stream = true;
                index += 1;
            }
            "--parallel-tools" => {
                parallel_tools = true;
                index += 1;
            }
            "--session" => {
                session = words.get(index + 1).map(PathBuf::from);
                index += 2;
            }
            "--resume" => {
                resume = words.get(index + 1).map(PathBuf::from);
                index += 2;
            }
            _ => index += 1,
        }
    }
    let task = task.unwrap_or_else(|| read_line("Task: "));
    let model = model.or_else(|| std::env::var("MSWEA_MODEL_NAME").ok());
    let args = MiniArgs {
        model_name: model,
        model_class: None,
        base_url,
        thinking_level,
        agent_class: Some("default".into()),
        environment_class: None,
        task: Some(task),
        yolo: true,
        cost_limit: None,
        config_spec: vec!["default.yaml".into()],
        output: None,
        exit_immediately: true,
        stream,
        parallel_tools,
        session,
        resume,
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
