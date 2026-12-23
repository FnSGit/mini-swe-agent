pub mod merge;

use anyhow::{Context, Result, bail};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

pub use merge::{recursive_merge, unset};

pub fn builtin_config_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src/minisweagent/config")
}

pub fn global_config_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("MSWEA_GLOBAL_CONFIG_DIR") {
        return PathBuf::from(dir);
    }
    if let Some(dir) = std::env::var_os("XDG_CONFIG_HOME") {
        return PathBuf::from(dir).join("mini-swe-agent");
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join(".config").join("mini-swe-agent");
    }
    PathBuf::from(".mini-swe-agent")
}

pub fn global_config_file() -> PathBuf {
    global_config_dir().join(".env")
}

pub fn get_config_path(config_spec: &str) -> Result<PathBuf> {
    let mut spec = PathBuf::from(config_spec);
    if spec.extension().and_then(|ext| ext.to_str()) != Some("yaml") {
        spec.set_extension("yaml");
    }
    let builtin = builtin_config_dir();
    let config_dir = std::env::var_os("MSWEA_CONFIG_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let candidates = [
        PathBuf::from(config_spec),
        config_dir.join(&spec),
        builtin.join(&spec),
        builtin.join("extra").join(&spec),
        builtin.join("benchmarks").join(&spec),
    ];
    for candidate in &candidates {
        if candidate.exists() {
            return Ok(candidate.clone());
        }
    }
    bail!(
        "Could not find config file for {} (tried: {:?})",
        spec.display(),
        candidates
    )
}

fn key_value_spec_to_nested_dict(config_spec: &str) -> Result<Value> {
    let (key, raw_value) = config_spec
        .split_once('=')
        .context("config spec is missing '='")?;
    let value =
        serde_json::from_str(raw_value).unwrap_or_else(|_| Value::String(raw_value.to_string()));
    let keys: Vec<&str> = key.split('.').collect();
    if keys.iter().any(|part| part.is_empty()) {
        bail!("Invalid config spec {config_spec:?}: empty config key");
    }
    let mut root = Map::new();
    let mut current = &mut root;
    for part in &keys[..keys.len() - 1] {
        let entry = current
            .entry((*part).to_string())
            .or_insert_with(|| Value::Object(Map::new()));
        if !entry.is_object() {
            *entry = Value::Object(Map::new());
        }
        current = entry.as_object_mut().expect("object inserted above");
    }
    current.insert(keys[keys.len() - 1].to_string(), value);
    Ok(Value::Object(root))
}

pub fn get_config_from_spec(config_spec: &str) -> Result<Value> {
    if config_spec.contains('=') {
        return key_value_spec_to_nested_dict(config_spec);
    }
    let path = get_config_path(config_spec)?;
    let text = std::fs::read_to_string(&path)
        .with_context(|| format!("failed to read config {}", path.display()))?;
    serde_yaml_ng::from_str(&text)
        .with_context(|| format!("failed to parse YAML config {}", path.display()))
}

pub fn config_dir_exists(path: &Path) -> bool {
    path.is_dir()
}
