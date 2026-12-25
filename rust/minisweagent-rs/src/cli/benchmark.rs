use crate::agent::DefaultAgent;
use crate::benchmark::dataset::load_instances;
use crate::benchmark::progress::RunBatchProgressManager;
use crate::benchmark::{programbench, swebench};
use crate::cli::logging::Logger;
use crate::cli::{
    AnyAgent, AnyEnvironment, build_agent, build_environment, build_model, format_specs,
    parse_agent_config,
};
use crate::config::{
    builtin_config_dir, get_config_from_spec, global_config_dir, recursive_merge, unset,
};
use crate::environment::{Environment, ExecOptions};
use crate::model::AnyModel;
use anyhow::{Context, Result};
use clap::{Arg, ArgAction, Command};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::future::Future;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

fn unix_time_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

fn unix_time_float() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs_f64())
        .unwrap_or(0.0)
}

#[derive(Clone, Debug)]
pub struct SwebenchArgs {
    pub subset: String,
    pub split: String,
    pub slice_spec: String,
    pub filter_spec: String,
    pub shuffle: bool,
    pub output: String,
    pub workers: usize,
    pub model: Option<String>,
    pub model_class: Option<String>,
    pub base_url: Option<String>,
    pub thinking_level: Option<String>,
    pub redo_existing: bool,
    pub config_spec: Vec<String>,
    pub environment_class: Option<String>,
}

pub fn swebench_command() -> Command {
    Command::new("swebench")
        .arg(Arg::new("subset").long("subset").default_value("lite"))
        .arg(Arg::new("split").long("split").default_value("dev"))
        .arg(Arg::new("slice").long("slice").default_value(""))
        .arg(Arg::new("filter").long("filter").default_value(""))
        .arg(
            Arg::new("shuffle")
                .long("shuffle")
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("output")
                .short('o')
                .long("output")
                .default_value(""),
        )
        .arg(
            Arg::new("workers")
                .short('w')
                .long("workers")
                .default_value("1")
                .value_parser(clap::value_parser!(usize)),
        )
        .arg(Arg::new("model").short('m').long("model"))
        .arg(Arg::new("model-class").long("model-class"))
        .arg(Arg::new("base-url").long("base-url").value_name("URL"))
        .arg(
            Arg::new("thinking-level")
                .long("thinking-level")
                .value_name("LEVEL"),
        )
        .arg(
            Arg::new("redo-existing")
                .long("redo-existing")
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("config")
                .short('c')
                .long("config")
                .action(ArgAction::Append),
        )
        .arg(Arg::new("environment-class").long("environment-class"))
}

pub fn parse_swebench_args(args: &[OsString]) -> std::result::Result<SwebenchArgs, clap::Error> {
    let matches = swebench_command().try_get_matches_from(args)?;
    Ok(SwebenchArgs {
        subset: matches
            .get_one::<String>("subset")
            .cloned()
            .unwrap_or_default(),
        split: matches
            .get_one::<String>("split")
            .cloned()
            .unwrap_or_default(),
        slice_spec: matches
            .get_one::<String>("slice")
            .cloned()
            .unwrap_or_default(),
        filter_spec: matches
            .get_one::<String>("filter")
            .cloned()
            .unwrap_or_default(),
        shuffle: matches.get_flag("shuffle"),
        output: matches
            .get_one::<String>("output")
            .cloned()
            .unwrap_or_default(),
        workers: matches.get_one::<usize>("workers").copied().unwrap_or(1),
        model: matches.get_one::<String>("model").cloned(),
        model_class: matches.get_one::<String>("model-class").cloned(),
        base_url: matches.get_one::<String>("base-url").cloned(),
        thinking_level: matches.get_one::<String>("thinking-level").cloned(),
        redo_existing: matches.get_flag("redo-existing"),
        config_spec: matches
            .get_many::<String>("config")
            .map(|values| values.cloned().collect())
            .unwrap_or_default(),
        environment_class: matches.get_one::<String>("environment-class").cloned(),
    })
}

#[derive(Clone, Debug)]
pub struct SwebenchSingleArgs {
    pub subset: String,
    pub split: String,
    pub instance_spec: String,
    pub model_name: Option<String>,
    pub model_class: Option<String>,
    pub base_url: Option<String>,
    pub thinking_level: Option<String>,
    pub agent_class: Option<String>,
    pub environment_class: Option<String>,
    pub yolo: bool,
    pub cost_limit: Option<f64>,
    pub config_spec: Vec<String>,
    pub exit_immediately: bool,
    pub output: PathBuf,
}

pub fn swebench_single_command() -> Command {
    Command::new("swebench-single")
        .arg(Arg::new("subset").long("subset").default_value("lite"))
        .arg(Arg::new("split").long("split").default_value("dev"))
        .arg(
            Arg::new("instance")
                .short('i')
                .long("instance")
                .default_value("0"),
        )
        .arg(Arg::new("model").short('m').long("model"))
        .arg(Arg::new("model-class").long("model-class"))
        .arg(Arg::new("base-url").long("base-url").value_name("URL"))
        .arg(
            Arg::new("thinking-level")
                .long("thinking-level")
                .value_name("LEVEL"),
        )
        .arg(Arg::new("agent-class").long("agent-class"))
        .arg(Arg::new("environment-class").long("environment-class"))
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
                .value_parser(clap::value_parser!(f64)),
        )
        .arg(
            Arg::new("config")
                .short('c')
                .long("config")
                .action(ArgAction::Append),
        )
        .arg(
            Arg::new("exit-immediately")
                .long("exit-immediately")
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("output")
                .short('o')
                .long("output")
                .value_parser(clap::value_parser!(PathBuf)),
        )
}

pub fn parse_swebench_single_args(
    args: &[OsString],
) -> std::result::Result<SwebenchSingleArgs, clap::Error> {
    let matches = swebench_single_command().try_get_matches_from(args)?;
    Ok(SwebenchSingleArgs {
        subset: matches
            .get_one::<String>("subset")
            .cloned()
            .unwrap_or_default(),
        split: matches
            .get_one::<String>("split")
            .cloned()
            .unwrap_or_default(),
        instance_spec: matches
            .get_one::<String>("instance")
            .cloned()
            .unwrap_or_default(),
        model_name: matches.get_one::<String>("model").cloned(),
        model_class: matches.get_one::<String>("model-class").cloned(),
        base_url: matches.get_one::<String>("base-url").cloned(),
        thinking_level: matches.get_one::<String>("thinking-level").cloned(),
        agent_class: matches.get_one::<String>("agent-class").cloned(),
        environment_class: matches.get_one::<String>("environment-class").cloned(),
        yolo: matches.get_flag("yolo"),
        cost_limit: matches.get_one::<f64>("cost-limit").copied(),
        config_spec: matches
            .get_many::<String>("config")
            .map(|values| values.cloned().collect())
            .unwrap_or_default(),
        exit_immediately: matches.get_flag("exit-immediately"),
        output: matches
            .get_one::<PathBuf>("output")
            .cloned()
            .unwrap_or_else(|| global_config_dir().join("last_swebench_single_run.traj.json")),
    })
}

#[derive(Clone, Debug)]
pub struct ProgrambenchArgs {
    pub slice_spec: String,
    pub filter_spec: String,
    pub shuffle: bool,
    pub output: String,
    pub workers: usize,
    pub model: Option<String>,
    pub model_class: Option<String>,
    pub base_url: Option<String>,
    pub thinking_level: Option<String>,
    pub redo_existing: bool,
    pub config_spec: Vec<String>,
    pub environment_class: Option<String>,
}

pub fn programbench_command() -> Command {
    Command::new("programbench")
        .arg(Arg::new("slice").long("slice").default_value(""))
        .arg(Arg::new("filter").long("filter").default_value(""))
        .arg(
            Arg::new("shuffle")
                .long("shuffle")
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("output")
                .short('o')
                .long("output")
                .default_value(""),
        )
        .arg(
            Arg::new("workers")
                .short('w')
                .long("workers")
                .default_value("1")
                .value_parser(clap::value_parser!(usize)),
        )
        .arg(Arg::new("model").short('m').long("model"))
        .arg(Arg::new("model-class").long("model-class"))
        .arg(Arg::new("base-url").long("base-url").value_name("URL"))
        .arg(
            Arg::new("thinking-level")
                .long("thinking-level")
                .value_name("LEVEL"),
        )
        .arg(
            Arg::new("redo-existing")
                .long("redo-existing")
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("config")
                .short('c')
                .long("config")
                .action(ArgAction::Append),
        )
        .arg(Arg::new("environment-class").long("environment-class"))
}

pub fn parse_programbench_args(
    args: &[OsString],
) -> std::result::Result<ProgrambenchArgs, clap::Error> {
    let matches = programbench_command().try_get_matches_from(args)?;
    Ok(ProgrambenchArgs {
        slice_spec: matches
            .get_one::<String>("slice")
            .cloned()
            .unwrap_or_default(),
        filter_spec: matches
            .get_one::<String>("filter")
            .cloned()
            .unwrap_or_default(),
        shuffle: matches.get_flag("shuffle"),
        output: matches
            .get_one::<String>("output")
            .cloned()
            .unwrap_or_default(),
        workers: matches.get_one::<usize>("workers").copied().unwrap_or(1),
        model: matches.get_one::<String>("model").cloned(),
        model_class: matches.get_one::<String>("model-class").cloned(),
        base_url: matches.get_one::<String>("base-url").cloned(),
        thinking_level: matches.get_one::<String>("thinking-level").cloned(),
        redo_existing: matches.get_flag("redo-existing"),
        config_spec: matches
            .get_many::<String>("config")
            .map(|values| values.cloned().collect())
            .unwrap_or_default(),
        environment_class: matches.get_one::<String>("environment-class").cloned(),
    })
}

fn non_empty(value: Option<&str>) -> Value {
    value
        .filter(|value| !value.is_empty())
        .map_or_else(unset, |value| json!(value))
}

fn resolve_specs(config_spec: &[String], default: &str) -> Vec<String> {
    if config_spec.is_empty() {
        vec![default.to_string()]
    } else {
        config_spec.to_vec()
    }
}

fn merge_swebench_config(
    config_spec: &[String],
    dataset_path: &str,
    logger: &Logger,
    overrides: Value,
) -> Result<Value> {
    let specs = resolve_specs(
        config_spec,
        &builtin_config_dir()
            .join("benchmarks")
            .join("swebench.yaml")
            .display()
            .to_string(),
    );
    logger.info(&format!(
        "Building agent config from specs: {}",
        format_specs(&specs)
    ));
    let mut configs = specs
        .iter()
        .map(|spec| get_config_from_spec(spec))
        .collect::<Result<Vec<_>>>()?;
    if dataset_path == swebench::dataset_path("smith") {
        configs.insert(
            0,
            json!({"run": {"env_startup_command": "git checkout {{instance_id}} --"}}),
        );
    }
    configs.push(overrides);
    Ok(recursive_merge(&configs))
}

async fn run_pool<F, Fut>(instances: Vec<Value>, workers: usize, process: F)
where
    F: Fn(Value) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    let process = Arc::new(process);
    let mut queue = instances.into_iter();
    let mut set = tokio::task::JoinSet::new();
    for _ in 0..workers.max(1) {
        if let Some(instance) = queue.next() {
            let process = process.clone();
            set.spawn(async move { process(instance).await });
        }
    }
    while let Some(result) = set.join_next().await {
        if let Err(error) = result {
            eprintln!("worker task failed: {error}");
        }
        if let Some(instance) = queue.next() {
            let process = process.clone();
            set.spawn(async move { process(instance).await });
        }
    }
}

async fn run_tracked_agent(
    agent: &mut DefaultAgent<AnyModel, AnyEnvironment>,
    task: &str,
    extra_vars: Value,
    instance_id: &str,
    progress: &Arc<Mutex<RunBatchProgressManager>>,
) -> Result<Value> {
    let _ = agent.model.resolve_context_window().await;
    agent.start(task, extra_vars)?;
    loop {
        progress.lock().unwrap().update_instance_status(
            instance_id,
            &format!("Step {:3} (${:.2})", agent.n_calls + 1, agent.cost),
        );
        match agent.step().await {
            Ok(_) => agent.n_consecutive_format_errors = 0,
            Err(error) => agent.handle_step_error(error)?,
        }
        agent.save(agent.config.output_path.as_deref(), json!({}))?;
        if agent
            .messages
            .last()
            .is_some_and(|message| message.role == "exit")
        {
            break;
        }
    }
    Ok(agent
        .messages
        .last()
        .map(|message| Value::Object(message.extra.clone()))
        .unwrap_or_else(|| json!({})))
}

fn record_exception(error: &anyhow::Error) -> (String, Map<String, Value>) {
    let mut extra = Map::new();
    extra.insert("traceback".into(), json!(format!("{error:?}")));
    extra.insert("exception_str".into(), json!(error.to_string()));
    ("Error".to_string(), extra)
}

async fn swebench_process_instance(
    instance: Value,
    output_dir: PathBuf,
    config: Value,
    progress: Arc<Mutex<RunBatchProgressManager>>,
    preds_lock: Arc<Mutex<()>>,
    logger: Arc<Logger>,
) {
    let instance_id = instance
        .get("instance_id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let instance_dir = output_dir.join(&instance_id);
    let preds_path = output_dir.join("preds.json");
    let _ = swebench::remove_from_preds_file(&preds_path, &instance_id);
    let traj_path = instance_dir.join(format!("{instance_id}.traj.json"));
    let _ = std::fs::remove_file(&traj_path);
    let task = instance
        .get("problem_statement")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();

    let model_config = config.get("model").cloned().unwrap_or_else(|| json!({}));
    let model = match build_model(&model_config) {
        Ok(model) => model,
        Err(error) => {
            logger.error(&format!(
                "Error in future for instance {instance_id}: {error}"
            ));
            progress
                .lock()
                .unwrap()
                .on_uncaught_exception(&instance_id, "Error");
            return;
        }
    };
    let model_name = model.model_name().to_string();

    progress.lock().unwrap().on_instance_start(&instance_id);
    progress
        .lock()
        .unwrap()
        .update_instance_status(&instance_id, "Pulling/starting environment");

    let mut agent: Option<DefaultAgent<AnyModel, AnyEnvironment>> = None;
    let mut exit_status: Option<String> = None;
    let mut result = String::new();
    let mut extra_info = Map::new();

    let mut failure: Option<anyhow::Error> = None;
    let env = match swebench::get_sb_environment(&config, &instance).await {
        Ok(env) => Some(env),
        Err(error) => {
            failure = Some(error);
            None
        }
    };
    if let Some(env) = env {
        let agent_value = config.get("agent").cloned().unwrap_or_else(|| json!({}));
        match parse_agent_config(&agent_value) {
            Ok(mut agent_config) => {
                agent_config.agent_type =
                    "minisweagent.run.benchmarks.utils.common.ProgressTrackingAgent".to_string();
                match DefaultAgent::new(model, env, agent_config) {
                    Ok(mut built) => {
                        match run_tracked_agent(
                            &mut built,
                            &task,
                            json!({}),
                            &instance_id,
                            &progress,
                        )
                        .await
                        {
                            Ok(info) => {
                                exit_status = info
                                    .get("exit_status")
                                    .and_then(Value::as_str)
                                    .map(str::to_string);
                                result = info
                                    .get("submission")
                                    .and_then(Value::as_str)
                                    .unwrap_or_default()
                                    .to_string();
                            }
                            Err(error) => failure = Some(error),
                        }
                        agent = Some(built);
                    }
                    Err(error) => failure = Some(error),
                }
            }
            Err(error) => failure = Some(error),
        }
    }
    if let Some(error) = failure {
        logger.error(&format!("Error processing instance {instance_id}: {error}"));
        let (status, info) = record_exception(&error);
        exit_status = Some(status);
        result.clear();
        extra_info = info;
    }

    if let Some(agent) = &agent {
        let mut info = Map::new();
        info.insert("exit_status".into(), json!(exit_status));
        info.insert("submission".into(), json!(result));
        for (key, value) in &extra_info {
            info.insert(key.clone(), value.clone());
        }
        let extra = json!({
            "info": Value::Object(info),
            "instance_id": instance_id,
        });
        let _ = agent.save(Some(&traj_path), extra);
        logger.info(&format!("Saved trajectory to '{}'", traj_path.display()));
    }
    {
        let _guard = preds_lock.lock().unwrap();
        let _ = swebench::update_preds_file(&preds_path, &instance_id, &model_name, &result);
    }
    progress
        .lock()
        .unwrap()
        .on_instance_end(&instance_id, exit_status.as_deref());
}

pub async fn run_swebench(args: SwebenchArgs) -> Result<()> {
    let logger = Arc::new(Logger::new());
    let output_path = PathBuf::from(&args.output);
    if !output_path.as_os_str().is_empty() {
        std::fs::create_dir_all(&output_path)?;
    }
    let display_path = if output_path.as_os_str().is_empty() {
        ".".to_string()
    } else {
        output_path.display().to_string()
    };
    logger.info(&format!("Results will be saved to {display_path}"));
    logger.add_file_handler(&output_path.join("minisweagent.log"));

    let dataset = swebench::dataset_path(&args.subset);
    logger.info(&format!(
        "Loading dataset {dataset}, split {}...",
        args.split
    ));
    let instances = load_instances(&dataset, &args.split).await?;
    let instances = swebench::filter_instances_logged(
        instances,
        &args.filter_spec,
        &args.slice_spec,
        args.shuffle,
        &|message| logger.info(message),
    );
    let preds_path = output_path.join("preds.json");
    let instances = if !args.redo_existing && preds_path.exists() {
        let existing = swebench::existing_instance_ids(&preds_path);
        logger.info(&format!("Skipping {} existing instances", existing.len()));
        instances
            .into_iter()
            .filter(|instance| {
                instance
                    .get("instance_id")
                    .and_then(Value::as_str)
                    .is_none_or(|id| !existing.iter().any(|existing_id| existing_id == id))
            })
            .collect()
    } else {
        instances
    };
    logger.info(&format!("Running on {} instances...", instances.len()));

    let config = merge_swebench_config(
        &args.config_spec,
        &dataset,
        &logger,
        json!({
            "environment": {
                "environment_class": non_empty(args.environment_class.as_deref()),
            },
            "model": {
                "model_name": non_empty(args.model.as_deref()),
                "model_class": non_empty(args.model_class.as_deref()),
                "base_url": non_empty(args.base_url.as_deref()),
                "thinking_level": non_empty(args.thinking_level.as_deref()),
            },
        }),
    )?;

    let yaml_path = output_path.join(format!("exit_statuses_{}.yaml", unix_time_float()));
    let progress = Arc::new(Mutex::new(RunBatchProgressManager::new(
        instances.len(),
        Some(yaml_path),
    )));
    let preds_lock = Arc::new(Mutex::new(()));
    let frame_progress = progress.clone();
    run_pool(instances, args.workers, move |instance| {
        let output_path = output_path.clone();
        let config = config.clone();
        let progress = progress.clone();
        let preds_lock = preds_lock.clone();
        let logger = logger.clone();
        async move {
            swebench_process_instance(instance, output_path, config, progress, preds_lock, logger)
                .await;
        }
    })
    .await;
    let frame = frame_progress.lock().unwrap().render_frame();
    print!("{frame}");
    Ok(())
}

pub async fn run_swebench_single(args: SwebenchSingleArgs) -> Result<()> {
    if !std::io::stdin().is_terminal() {
        eprintln!("Warning: Input is not a terminal (fd=0).");
    }
    let logger = Logger::new();
    let dataset = swebench::dataset_path(&args.subset);
    logger.info(&format!(
        "Loading dataset from {dataset}, split {}...",
        args.split
    ));
    let instances = load_instances(&dataset, &args.split).await?;
    let by_id: BTreeMap<String, Value> = instances
        .into_iter()
        .filter_map(|instance| {
            let id = instance
                .get("instance_id")
                .and_then(Value::as_str)
                .map(str::to_string)?;
            Some((id, instance))
        })
        .collect();
    let instance_id = if !args.instance_spec.is_empty()
        && args.instance_spec.chars().all(|c| c.is_ascii_digit())
    {
        let index: usize = args.instance_spec.parse()?;
        by_id
            .keys()
            .nth(index)
            .cloned()
            .with_context(|| format!("instance index {index} is out of range"))?
    } else {
        args.instance_spec.clone()
    };
    let instance = by_id
        .get(&instance_id)
        .with_context(|| format!("instance {instance_id} not found"))?;

    let config = merge_swebench_config(
        &args.config_spec,
        &dataset,
        &logger,
        json!({
            "agent": {
                "agent_class": non_empty(args.agent_class.as_deref()),
                "mode": if args.yolo { json!("yolo") } else { unset() },
                "cost_limit": args.cost_limit.map_or_else(unset, |value| json!(value)),
                "confirm_exit": if args.exit_immediately { json!(false) } else { unset() },
                "output_path": json!(args.output.display().to_string()),
            },
            "model": {
                "model_class": non_empty(args.model_class.as_deref()),
                "model_name": non_empty(args.model_name.as_deref()),
                "base_url": non_empty(args.base_url.as_deref()),
                "thinking_level": non_empty(args.thinking_level.as_deref()),
            },
            "environment": {
                "environment_class": non_empty(args.environment_class.as_deref()),
            },
        }),
    )?;

    let env = swebench::get_sb_environment(&config, instance).await?;
    let model_config = config.get("model").cloned().unwrap_or_else(|| json!({}));
    let model = build_model(&model_config)?;
    let agent_value = config.get("agent").cloned().unwrap_or_else(|| json!({}));
    let mut agent: AnyAgent = build_agent(model, env, &agent_value, "interactive")?;
    let task = instance
        .get("problem_statement")
        .and_then(Value::as_str)
        .unwrap_or_default();
    agent.run(task, json!({})).await?;
    Ok(())
}

async fn run_programbench_agent(
    agent: &mut DefaultAgent<AnyModel, AnyEnvironment>,
    instance: &Value,
    instance_id: &str,
    traj_path: &Path,
    progress: &Arc<Mutex<RunBatchProgressManager>>,
) -> Result<Value> {
    let _ = agent.model.resolve_context_window().await;
    agent.start("", json!({"instance": instance}))?;
    loop {
        progress.lock().unwrap().update_instance_status(
            instance_id,
            &format!("Step {:3} (${:.2})", agent.n_calls + 1, agent.cost),
        );
        match agent.step().await {
            Ok(_) => agent.n_consecutive_format_errors = 0,
            Err(error) => agent.handle_step_error(error)?,
        }
        save_programbench_trajectory(agent, traj_path, json!({}))?;
        if agent
            .messages
            .last()
            .is_some_and(|message| message.role == "exit")
        {
            break;
        }
    }
    Ok(agent
        .messages
        .last()
        .map(|message| Value::Object(message.extra.clone()))
        .unwrap_or_else(|| json!({})))
}

fn save_programbench_trajectory(
    agent: &DefaultAgent<AnyModel, AnyEnvironment>,
    path: &Path,
    extra: Value,
) -> Result<Value> {
    let mut data = agent.serialize(extra);
    programbench::strip_raw_output(&mut data);
    crate::trajectory::write_trajectory(path, &data)?;
    Ok(data)
}

async fn copy_submission(env: &dyn Environment, destination: &Path) -> Result<()> {
    let env = env
        .as_any()
        .and_then(|value| value.downcast_ref::<AnyEnvironment>())
        .context("copy_submission requires the concrete Docker environment")?;
    let container_id = env.docker_container_id();
    let executable = env.docker_executable();
    let (Some(container_id), Some(executable)) = (container_id, executable) else {
        anyhow::bail!("copy_submission requires a Docker environment with container_id");
    };
    let container_tar = "/tmp/_submission.tar.gz";
    env.execute(
        &crate::environment::Action::new(format!("tar -czf {container_tar} -C /workspace .")),
        &ExecOptions::default(),
    )
    .await;
    programbench::copy_submission_from_docker(executable, container_id, container_tar, destination)
}

async fn programbench_process_instance(
    instance: Value,
    output_dir: PathBuf,
    config: Value,
    progress: Arc<Mutex<RunBatchProgressManager>>,
    logger: Arc<Logger>,
) {
    let instance_id = instance
        .get("instance_id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let instance_dir = output_dir.join(&instance_id);
    let traj_path = instance_dir.join(format!("{instance_id}.traj.json"));
    let _ = std::fs::remove_file(&traj_path);

    progress.lock().unwrap().on_instance_start(&instance_id);
    progress
        .lock()
        .unwrap()
        .update_instance_status(&instance_id, "Starting environment");

    let mut instance_config = config.clone();
    if let Some(object) = instance_config.as_object_mut() {
        let environment = object
            .entry("environment".to_string())
            .or_insert_with(|| json!({}));
        if let Some(environment) = environment.as_object_mut() {
            environment.insert(
                "image".into(),
                json!(programbench::instance_image(&instance)),
            );
        }
    }

    let mut agent: Option<DefaultAgent<AnyModel, AnyEnvironment>> = None;
    let mut exit_status: Option<String> = None;
    let mut extra_info = Map::new();
    let mut failure: Option<anyhow::Error> = None;

    let model_config = instance_config
        .get("model")
        .cloned()
        .unwrap_or_else(|| json!({}));
    match build_model(&model_config) {
        Ok(model) => {
            let environment_config = instance_config
                .get("environment")
                .cloned()
                .unwrap_or_else(|| json!({}));
            match build_environment(&environment_config).await {
                Ok(env) => {
                    let _ = env
                        .execute(
                            &crate::environment::Action::new(
                                "git config user.name \"mini-swe-agent\" && git config user.email \"mini-swe-agent@proton.me\"",
                            ),
                            &ExecOptions::default(),
                        )
                        .await;
                    let mut agent_value = instance_config
                        .get("agent")
                        .cloned()
                        .unwrap_or_else(|| json!({}));
                    if let Some(object) = agent_value.as_object_mut() {
                        object.insert("output_path".into(), json!(traj_path.display().to_string()));
                    }
                    match parse_agent_config(&agent_value) {
                        Ok(mut agent_config) => {
                            agent_config.agent_type =
                                "minisweagent.run.benchmarks.programbench.ProgramBenchAgent"
                                    .to_string();
                            match DefaultAgent::new(model, env, agent_config) {
                                Ok(mut built) => {
                                    match run_programbench_agent(
                                        &mut built,
                                        &instance,
                                        &instance_id,
                                        &traj_path,
                                        &progress,
                                    )
                                    .await
                                    {
                                        Ok(info) => {
                                            exit_status = info
                                                .get("exit_status")
                                                .and_then(Value::as_str)
                                                .map(str::to_string);
                                        }
                                        Err(error) => failure = Some(error),
                                    }
                                    agent = Some(built);
                                }
                                Err(error) => failure = Some(error),
                            }
                        }
                        Err(error) => failure = Some(error),
                    }
                }
                Err(error) => failure = Some(error),
            }
        }
        Err(error) => failure = Some(error),
    }

    if let Some(error) = failure {
        logger.error(&format!("Error processing instance {instance_id}: {error}"));
        let (status, info) = record_exception(&error);
        exit_status = Some(status);
        extra_info = info;
    }

    if let Some(agent) = &agent {
        if let Err(error) =
            copy_submission(agent.env.as_ref(), &instance_dir.join("submission.tar.gz")).await
        {
            logger.error(&format!(
                "Failed to copy submission for {instance_id}: {error}"
            ));
            extra_info.insert("submission_copy_error".into(), json!(error.to_string()));
        }
        let mut info = Map::new();
        info.insert("exit_status".into(), json!(exit_status));
        for (key, value) in &extra_info {
            info.insert(key.clone(), value.clone());
        }
        let extra = json!({
            "info": Value::Object(info),
            "instance_id": instance_id,
        });
        let _ = save_programbench_trajectory(agent, &traj_path, extra);
        logger.info(&format!("Saved trajectory to '{}'", traj_path.display()));
    }
    progress
        .lock()
        .unwrap()
        .on_instance_end(&instance_id, exit_status.as_deref());
}

pub async fn run_programbench(args: ProgrambenchArgs) -> Result<()> {
    let logger = Arc::new(Logger::new());
    let output_path = if args.output.is_empty() {
        PathBuf::from(format!("programbench_results_{}", unix_time_seconds()))
    } else {
        PathBuf::from(&args.output)
    };
    std::fs::create_dir_all(&output_path)?;
    logger.info(&format!(
        "Results will be saved to {}",
        output_path.display()
    ));
    logger.add_file_handler(&output_path.join("minisweagent.log"));

    let tasks_dir = programbench::tasks_dir()?;
    let instances = programbench::load_all_instances(&tasks_dir, false)?;
    let instances = programbench::filter_instances(
        instances,
        &args.filter_spec,
        &args.slice_spec,
        args.shuffle,
        false,
    );
    let instances = if !args.redo_existing {
        let existing: Vec<String> = instances
            .iter()
            .filter(|instance| {
                let id = instance
                    .get("instance_id")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                output_path.join(id).join("submission.tar.gz").exists()
            })
            .filter_map(|instance| {
                instance
                    .get("instance_id")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .collect();
        if existing.is_empty() {
            instances
        } else {
            logger.info(&format!("Skipping {} existing instances", existing.len()));
            instances
                .into_iter()
                .filter(|instance| {
                    instance
                        .get("instance_id")
                        .and_then(Value::as_str)
                        .is_none_or(|id| !existing.iter().any(|existing_id| existing_id == id))
                })
                .collect()
        }
    } else {
        instances
    };
    logger.info(&format!("Running on {} instances...", instances.len()));

    let specs = resolve_specs(
        &args.config_spec,
        &builtin_config_dir()
            .join("benchmarks")
            .join("programbench.yaml")
            .display()
            .to_string(),
    );
    let mut configs = specs
        .iter()
        .map(|spec| get_config_from_spec(spec))
        .collect::<Result<Vec<_>>>()?;
    configs.push(json!({
        "environment": {
            "environment_class": non_empty(args.environment_class.as_deref()),
        },
        "model": {
            "model_name": non_empty(args.model.as_deref()),
            "model_class": non_empty(args.model_class.as_deref()),
            "base_url": non_empty(args.base_url.as_deref()),
            "thinking_level": non_empty(args.thinking_level.as_deref()),
        },
    }));
    let config = recursive_merge(&configs);

    let yaml_path = output_path.join(format!("exit_statuses_{}.yaml", unix_time_seconds()));
    let progress = Arc::new(Mutex::new(RunBatchProgressManager::new(
        instances.len(),
        Some(yaml_path),
    )));
    let frame_progress = progress.clone();
    run_pool(instances, args.workers, move |instance| {
        let output_path = output_path.clone();
        let config = config.clone();
        let progress = progress.clone();
        let logger = logger.clone();
        async move {
            programbench_process_instance(instance, output_path, config, progress, logger).await;
        }
    })
    .await;
    let frame = frame_progress.lock().unwrap().render_frame();
    print!("{frame}");
    Ok(())
}
