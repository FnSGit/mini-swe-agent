use crate::benchmark::python_random::PyRandom;
use crate::cli::{AnyEnvironment, build_environment};
use crate::environment::{Action, Environment, ExecOptions};
use anyhow::{Context, Result, bail};
use serde_json::{Map, Value, json};
use std::path::Path;

const DATASET_MAPPING: &[(&str, &str)] = &[
    ("full", "princeton-nlp/SWE-Bench"),
    ("verified", "princeton-nlp/SWE-Bench_Verified"),
    ("lite", "princeton-nlp/SWE-Bench_Lite"),
    ("multimodal", "princeton-nlp/SWE-Bench_Multimodal"),
    ("multilingual", "swe-bench/SWE-Bench_Multilingual"),
    ("smith", "SWE-bench/SWE-smith"),
    ("_test", "klieret/swe-bench-dummy-test-dataset"),
    ("rebench", "nebius/SWE-rebench"),
];

pub fn dataset_path(subset: &str) -> String {
    DATASET_MAPPING
        .iter()
        .find(|(name, _)| *name == subset)
        .map(|(_, path)| (*path).to_string())
        .unwrap_or_else(|| subset.to_string())
}

pub fn get_swebench_docker_image_name(instance: &Value) -> String {
    if let Some(image) = instance
        .get("image_name")
        .and_then(Value::as_str)
        .filter(|image| !image.is_empty())
    {
        return image.to_string();
    }
    if let Some(image) = instance
        .get("docker_image")
        .and_then(Value::as_str)
        .filter(|image| !image.is_empty())
    {
        return image.to_string();
    }
    let instance_id = instance
        .get("instance_id")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let compatible = instance_id.replace("__", "_1776_");
    format!("docker.io/swebench/sweb.eval.x86_64.{compatible}:latest").to_lowercase()
}

fn parse_slice(spec: &str, len: usize) -> (usize, usize) {
    if spec.is_empty() {
        return (0, len);
    }
    let mut parts = spec.split(':');
    let start = parts
        .next()
        .filter(|part| !part.is_empty())
        .and_then(|part| part.parse::<isize>().ok())
        .map(|value| {
            if value < 0 {
                (len as isize + value).max(0) as usize
            } else {
                value as usize
            }
        })
        .unwrap_or(0);
    let end = parts
        .next()
        .filter(|part| !part.is_empty())
        .and_then(|part| part.parse::<isize>().ok())
        .map(|value| {
            if value < 0 {
                (len as isize + value).max(0) as usize
            } else {
                value as usize
            }
        })
        .unwrap_or(len);
    (start.min(len), end.min(len))
}

fn instance_id(instance: &Value) -> &str {
    instance
        .get("instance_id")
        .and_then(Value::as_str)
        .unwrap_or("")
}

/// Python's `re.match`: the pattern must match at the start of the instance id.
fn matches_at_start(regex: &regex::Regex, id: &str) -> bool {
    regex.find(id).is_some_and(|matched| matched.start() == 0)
}

pub fn filter_instances(
    instances: Vec<Value>,
    filter_spec: &str,
    slice_spec: &str,
    shuffle: bool,
) -> Vec<Value> {
    filter_instances_logged(instances, filter_spec, slice_spec, shuffle, &|_| {})
}

pub fn filter_instances_logged(
    mut instances: Vec<Value>,
    filter_spec: &str,
    slice_spec: &str,
    shuffle: bool,
    log: &dyn Fn(&str),
) -> Vec<Value> {
    if shuffle {
        instances.sort_by(|a, b| instance_id(a).cmp(instance_id(b)));
        PyRandom::new(42).shuffle(&mut instances);
    }
    let before_filter = instances.len();
    if !filter_spec.is_empty() {
        if let Ok(regex) = regex::Regex::new(filter_spec) {
            instances.retain(|instance| matches_at_start(&regex, instance_id(instance)));
        }
        let after_filter = instances.len();
        if after_filter != before_filter {
            log(&format!(
                "Instance filter: {before_filter} -> {after_filter} instances"
            ));
        }
    }
    if !slice_spec.is_empty() {
        let (start, end) = parse_slice(slice_spec, instances.len());
        instances = instances
            .into_iter()
            .skip(start)
            .take(end.saturating_sub(start))
            .collect();
        let after_slice = instances.len();
        if after_slice != before_filter {
            log(&format!(
                "Instance slice: {before_filter} -> {after_slice} instances"
            ));
        }
    }
    instances
}

fn read_preds(path: &Path) -> Value {
    if path.exists() {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_else(|| Value::Object(Map::new()))
    } else {
        Value::Object(Map::new())
    }
}

fn write_preds(path: &Path, value: &Value) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, crate::trajectory::to_python_json(value))
        .with_context(|| format!("failed to write {}", path.display()))
}

pub fn update_preds_file(
    path: &Path,
    instance_id: &str,
    model_name: &str,
    result: &str,
) -> Result<()> {
    let mut data = read_preds(path);
    if !data.is_object() {
        data = Value::Object(Map::new());
    }
    if let Some(map) = data.as_object_mut() {
        map.insert(
            instance_id.to_string(),
            json!({
                "model_name_or_path": model_name,
                "instance_id": instance_id,
                "model_patch": result
            }),
        );
    }
    write_preds(path, &data)
}

pub fn remove_from_preds_file(path: &Path, instance_id: &str) -> Result<()> {
    if !path.exists() {
        return Ok(());
    }
    let mut data = read_preds(path);
    if let Some(map) = data.as_object_mut() {
        map.remove(instance_id);
    }
    write_preds(path, &data)
}

pub fn existing_instance_ids(path: &Path) -> Vec<String> {
    read_preds(path)
        .as_object()
        .map(|map| map.keys().cloned().collect())
        .unwrap_or_default()
}

pub fn filter_existing_instances(instances: Vec<Value>, preds_path: &Path) -> Vec<Value> {
    let existing = existing_instance_ids(preds_path);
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

pub fn prepare_environment_config(config: &Value, instance: &Value) -> Value {
    let mut prepared = config.clone();
    let environment_class = prepared
        .get("environment")
        .and_then(|env| env.get("environment_class"))
        .and_then(Value::as_str)
        .unwrap_or("docker")
        .to_string();
    let image = get_swebench_docker_image_name(instance);
    if let Some(object) = prepared.as_object_mut() {
        let environment = object
            .entry("environment".to_string())
            .or_insert_with(|| json!({}));
        if let Some(environment) = environment.as_object_mut() {
            environment
                .entry("environment_class".to_string())
                .or_insert_with(|| Value::String(environment_class.clone()));
            match environment_class.as_str() {
                "docker" | "swerex_docker" | "swerex_modal" => {
                    environment.insert("image".into(), Value::String(image));
                }
                "singularity" | "contree" => {
                    environment.insert("image".into(), Value::String(format!("docker://{image}")));
                }
                _ => {}
            }
        }
    }
    prepared
}

pub fn render_startup_command(template: &str, instance: &Value) -> Result<String> {
    let mut env = minijinja::Environment::new();
    env.set_undefined_behavior(minijinja::UndefinedBehavior::Strict);
    env.add_template_owned("startup", template.to_string())?;
    env.get_template("startup")?
        .render(instance)
        .context("failed to render startup command")
}

pub(crate) async fn get_sb_environment(config: &Value, instance: &Value) -> Result<AnyEnvironment> {
    let environment = config
        .get("environment")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let prepared = prepare_environment_config(&json!({"environment": environment}), instance);
    let env = build_environment(prepared.get("environment").unwrap_or(&Value::Null)).await?;
    if let Some(startup_command) = config
        .get("run")
        .and_then(|run| run.get("env_startup_command"))
        .and_then(Value::as_str)
    {
        let command = render_startup_command(startup_command, instance)?;
        let out = env
            .execute(&Action::new(command), &ExecOptions::default())
            .await;
        if out.returncode != 0 {
            bail!(
                "Error executing startup command: {}",
                serde_json::to_string(&out.to_value()).unwrap_or_default()
            );
        }
    }
    Ok(env)
}
