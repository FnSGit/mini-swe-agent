use crate::benchmark::python_random::PyRandom;
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

pub const IMAGE_TAG: &str = "task_cleanroom_v6";

pub fn image_name_from_instance_id(instance_id: &str) -> String {
    let org =
        std::env::var("PROGRAMBENCH_DOCKER_ORG").unwrap_or_else(|_| "programbench".to_string());
    format!("{org}/{}", instance_id.replace("__", "_1776_"))
}

fn find_in_lib(root: &Path) -> Option<PathBuf> {
    for base in ["lib", "lib64"] {
        let Ok(entries) = std::fs::read_dir(root.join(base)) else {
            continue;
        };
        for entry in entries.flatten() {
            if !entry.file_name().to_string_lossy().starts_with("python") {
                continue;
            }
            for sub in ["site-packages", "dist-packages"] {
                let candidate = entry.path().join(sub).join("programbench/data/tasks");
                if candidate.is_dir() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

/// Locates the `programbench` package's `data/tasks` directory without importing Python:
/// `PROGRAMBENCH_TASKS_DIR`, then the active/current virtualenv and common install locations.
pub fn tasks_dir() -> Result<PathBuf> {
    if let Some(dir) = std::env::var_os("PROGRAMBENCH_TASKS_DIR") {
        let path = PathBuf::from(dir);
        if path.is_dir() {
            return Ok(path);
        }
        bail!(
            "PROGRAMBENCH_TASKS_DIR points to {} which is not a directory",
            path.display()
        );
    }
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Some(venv) = std::env::var_os("VIRTUAL_ENV") {
        roots.push(PathBuf::from(venv));
    }
    if let Some(pythonpath) = std::env::var_os("PYTHONPATH") {
        for entry in std::env::split_paths(&pythonpath) {
            let candidate = entry.join("programbench/data/tasks");
            if candidate.is_dir() {
                return Ok(candidate);
            }
        }
    }
    roots.push(PathBuf::from(".venv"));
    if let Some(home) = std::env::var_os("HOME") {
        roots.push(PathBuf::from(&home).join(".local"));
    }
    roots.push(PathBuf::from("/usr/local"));
    roots.push(PathBuf::from("/usr"));
    for root in roots {
        if let Some(dir) = find_in_lib(&root) {
            return Ok(dir);
        }
    }
    bail!(
        "programbench tasks not found: install the `programbench` package or set PROGRAMBENCH_TASKS_DIR"
    )
}

fn load_single_instance(task_dir: &Path, include_tests: bool) -> Result<Value> {
    let config_text = std::fs::read_to_string(task_dir.join("task.yaml"))
        .with_context(|| format!("failed to read {}", task_dir.join("task.yaml").display()))?;
    let config: Value = serde_yaml_ng::from_str(&config_text)
        .with_context(|| format!("failed to parse {}", task_dir.join("task.yaml").display()))?;
    let mut entry = config.as_object().cloned().unwrap_or_default();
    let instance_id = task_dir
        .file_name()
        .and_then(|name| name.to_str())
        .context("task directory has no name")?
        .to_string();
    entry.insert("instance_id".into(), json!(instance_id));
    entry.insert(
        "image_name".into(),
        json!(image_name_from_instance_id(&instance_id)),
    );
    if include_tests {
        if let Ok(text) = std::fs::read_to_string(task_dir.join("tests.json"))
            && let Ok(Value::Object(tests)) = serde_json::from_str::<Value>(&text)
        {
            for (key, value) in tests {
                entry.insert(key, value);
            }
        }
        entry
            .entry("branches".to_string())
            .or_insert_with(|| json!({}));
    }
    Ok(Value::Object(entry))
}

pub fn load_all_instances(tasks_dir: &Path, include_tests: bool) -> Result<Vec<Value>> {
    let mut task_dirs: Vec<PathBuf> = std::fs::read_dir(tasks_dir)
        .with_context(|| format!("failed to read {}", tasks_dir.display()))?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir() && path.join("task.yaml").exists())
        .collect();
    task_dirs.sort();
    task_dirs
        .iter()
        .map(|dir| load_single_instance(dir, include_tests))
        .collect()
}

fn has_active_branch(instance: &Value) -> bool {
    instance
        .get("branches")
        .and_then(Value::as_object)
        .is_some_and(|branches| {
            branches.values().any(|info| {
                !info
                    .get("ignored")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
            })
        })
}

fn instance_id(instance: &Value) -> &str {
    instance
        .get("instance_id")
        .and_then(Value::as_str)
        .unwrap_or("")
}

fn parse_slice(spec: &str, len: usize) -> (usize, usize) {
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

pub fn filter_instances(
    mut instances: Vec<Value>,
    filter_spec: &str,
    slice_spec: &str,
    shuffle: bool,
    has_test_branch: bool,
) -> Vec<Value> {
    if shuffle {
        instances.sort_by(|a, b| instance_id(a).cmp(instance_id(b)));
        PyRandom::new(42).shuffle(&mut instances);
    }
    if !filter_spec.is_empty()
        && let Ok(regex) = regex::Regex::new(filter_spec)
    {
        instances.retain(|instance| {
            let id = instance_id(instance);
            regex.find(id).is_some_and(|matched| matched.start() == 0)
        });
    }
    if !slice_spec.is_empty() {
        let (start, end) = parse_slice(slice_spec, instances.len());
        instances = instances
            .into_iter()
            .skip(start)
            .take(end.saturating_sub(start))
            .collect();
    }
    if has_test_branch {
        instances.retain(has_active_branch);
    }
    instances
}

/// Mirrors the Python `ProgramBenchAgent.serialize`: tool results keep their display content but
/// drop the raw output that would bloat the trajectory.
pub fn strip_raw_output(data: &mut Value) {
    let Some(messages) = data.get_mut("messages").and_then(Value::as_array_mut) else {
        return;
    };
    for message in messages {
        let Some(extra) = message.get_mut("extra").and_then(Value::as_object_mut) else {
            continue;
        };
        extra.remove("raw_output");
        if let Some(observations) = extra.get_mut("observations").and_then(Value::as_array_mut) {
            for observation in observations {
                if let Some(observation) = observation.as_object_mut() {
                    observation.remove("raw_output");
                }
            }
        }
    }
}

/// The image an instance runs in: `task.yaml` metadata plus the fixed cleanroom tag.
pub fn instance_image(instance: &Value) -> String {
    let image_name = instance
        .get("image_name")
        .and_then(Value::as_str)
        .unwrap_or_default();
    format!("{image_name}:{IMAGE_TAG}")
}

pub fn copy_submission_from_docker(
    executable: &str,
    container_id: &str,
    source: &str,
    destination: &Path,
) -> Result<()> {
    if let Some(parent) = destination.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let status = crate::environment::process::command_for(executable)
        .args([
            "cp",
            &format!("{container_id}:{source}"),
            &destination.display().to_string(),
        ])
        .status()
        .with_context(|| format!("failed to invoke {executable} cp"))?;
    if !status.success() {
        bail!("{executable} cp failed with {status}");
    }
    Ok(())
}
