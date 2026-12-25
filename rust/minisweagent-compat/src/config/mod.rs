mod builtin;
pub mod merge;

use anyhow::{Context, Result, bail};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

pub use merge::{recursive_merge, unset};

pub fn builtin_config_dir() -> PathBuf {
    PathBuf::from("minisweagent/config")
}

fn normalized_spec(config_spec: &str) -> PathBuf {
    let mut spec = PathBuf::from(config_spec);
    if spec.extension().and_then(|ext| ext.to_str()) != Some("yaml") {
        spec.set_extension("yaml");
    }
    spec
}

fn candidate_paths(config_spec: &str) -> Vec<PathBuf> {
    let spec = normalized_spec(config_spec);
    let builtin = builtin_config_dir();
    let config_dir = std::env::var_os("MSWEA_CONFIG_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    vec![
        PathBuf::from(config_spec),
        config_dir.join(&spec),
        builtin.join(&spec),
        builtin.join("extra").join(&spec),
        builtin.join("benchmarks").join(&spec),
    ]
}

/// Relative names tried in the embedded builtin table, in Python's candidate order.
fn builtin_candidates(config_spec: &str) -> Vec<String> {
    let spec = normalized_spec(config_spec);
    let builtin = builtin_config_dir();
    let relative = spec.strip_prefix(&builtin).map_or_else(
        |_| spec.display().to_string(),
        |path| path.display().to_string(),
    );
    vec![
        relative.clone(),
        format!("extra/{relative}"),
        format!("benchmarks/{relative}"),
    ]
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

/// Parses one `KEY=VALUE` dotenv line, the way python-dotenv does for the files this app writes.
pub fn parse_dotenv_line(line: &str) -> Option<(String, String)> {
    let line = line.trim_end_matches(['\r', '\n']);
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return None;
    }
    let trimmed = trimmed.strip_prefix("export ").unwrap_or(trimmed);
    let (key, value) = trimmed.split_once('=')?;
    let key = key.trim();
    if key.is_empty() {
        return None;
    }
    let value = value.trim();
    let decoded = if value.len() >= 2 && value.starts_with('\'') && value.ends_with('\'') {
        decode_quoted(&value[1..value.len() - 1], '\'')
    } else if value.len() >= 2 && value.starts_with('"') && value.ends_with('"') {
        decode_quoted(&value[1..value.len() - 1], '"')
    } else {
        value.split(" #").next().unwrap_or(value).trim().to_string()
    };
    Some((key.to_string(), decoded))
}

fn decode_quoted(text: &str, quote: char) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some(next) if next == quote || next == '\\' => out.push(next),
                Some(next) => {
                    out.push('\\');
                    out.push(next);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

pub fn load_dotenv_file(path: &Path, override_existing: bool) {
    let Ok(text) = std::fs::read_to_string(path) else {
        return;
    };
    for line in text.lines() {
        let Some((key, value)) = parse_dotenv_line(line) else {
            continue;
        };
        if override_existing || std::env::var_os(&key).is_none() {
            // SAFETY: startup runs before any other thread is spawned by this binary.
            unsafe { std::env::set_var(key, value) };
        }
    }
}

pub fn reload_config() {
    load_dotenv_file(&global_config_file(), true);
}

/// The package import side effects: create the config directory, print the startup banner
/// unless `MSWEA_SILENT_STARTUP` is set, and load the global `.env`.
pub fn startup() {
    let _ = std::fs::create_dir_all(global_config_dir());
    let file = global_config_file();
    let silent = std::env::var("MSWEA_SILENT_STARTUP")
        .map(|value| !value.is_empty())
        .unwrap_or(false);
    if !silent {
        let text = format!(
            "This is mini-swe-agent version 3.1.0.\nCheck the v2 migration guide at https://klieret.short.gy/mini-v2-migration\nLoading global config from '{}'",
            file.display()
        );
        #[cfg(feature = "cli")]
        {
            let width = crate::cli::logging::console_width();
            for line in crate::cli::logging::wrap_console(&text, width) {
                println!("{line}");
            }
        }
        #[cfg(not(feature = "cli"))]
        println!("{text}");
    }
    load_dotenv_file(&file, false);
}

pub fn get_config_path(config_spec: &str) -> Result<PathBuf> {
    let candidates = candidate_paths(config_spec);
    for candidate in &candidates {
        if candidate.exists() {
            return Ok(candidate.clone());
        }
    }
    bail!(
        "Could not find config file for {} (tried: {:?})",
        normalized_spec(config_spec).display(),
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
    let candidates = candidate_paths(config_spec);
    for candidate in &candidates {
        if candidate.exists() {
            let text = std::fs::read_to_string(candidate)
                .with_context(|| format!("failed to read config {}", candidate.display()))?;
            return serde_yaml_ng::from_str(&text)
                .with_context(|| format!("failed to parse YAML config {}", candidate.display()));
        }
    }
    for relative in builtin_candidates(config_spec) {
        if let Some(text) = builtin::find(&relative) {
            return serde_yaml_ng::from_str(text)
                .with_context(|| format!("failed to parse builtin YAML config {relative}"));
        }
    }
    bail!(
        "Could not find config file for {} (tried: {:?})",
        normalized_spec(config_spec).display(),
        candidates
    )
}

pub fn config_dir_exists(path: &Path) -> bool {
    path.is_dir()
}
