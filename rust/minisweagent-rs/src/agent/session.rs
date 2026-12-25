use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

pub const SESSION_FORMAT: &str = "mini-swe-agent-session-1";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionPhase {
    #[default]
    Running,
    AwaitingTools,
    Finished,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SessionState {
    pub format: String,
    pub id: String,
    pub task: String,
    pub extra_vars: Value,
    pub phase: SessionPhase,
    pub messages: Vec<Value>,
    pub cost: f64,
    pub n_calls: u64,
    pub n_consecutive_format_errors: u32,
    pub elapsed_seconds: f64,
    pub output_path: Option<String>,
    pub updated_at: f64,
}

impl SessionState {
    pub fn new(task: impl Into<String>, extra_vars: Value) -> Self {
        Self {
            format: SESSION_FORMAT.to_string(),
            id: uuid::Uuid::new_v4().to_string(),
            task: task.into(),
            extra_vars,
            phase: SessionPhase::Running,
            messages: Vec::new(),
            cost: 0.0,
            n_calls: 0,
            n_consecutive_format_errors: 0,
            elapsed_seconds: 0.0,
            output_path: None,
            updated_at: now(),
        }
    }

    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("failed to read session {}", path.display()))?;
        let value: Value = serde_json::from_str(&text)
            .with_context(|| format!("failed to parse session {}", path.display()))?;
        let format = value
            .get("format")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if format != SESSION_FORMAT {
            bail!(
                "unsupported session format in {}: {}",
                path.display(),
                if format.is_empty() {
                    "<missing>"
                } else {
                    format
                }
            );
        }
        serde_json::from_value(value).with_context(|| format!("invalid session {}", path.display()))
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("failed to create {}", parent.display()))?;
        }
        let mut state = self.clone();
        state.updated_at = now();
        let text = serde_json::to_string_pretty(&state).context("failed to serialize session")?;
        let temp = path.with_extension(format!("tmp.{}", std::process::id()));
        std::fs::write(&temp, text)
            .with_context(|| format!("failed to write session {}", temp.display()))?;
        if let Err(error) = std::fs::rename(&temp, path) {
            // Windows cannot replace an existing file with rename; fall back to remove + rename.
            if path.exists() {
                std::fs::remove_file(path)
                    .with_context(|| format!("failed to replace session {}", path.display()))?;
                std::fs::rename(&temp, path)
                    .with_context(|| format!("failed to replace session {}", path.display()))?;
            } else {
                return Err(error)
                    .with_context(|| format!("failed to rename session {}", path.display()));
            }
        }
        Ok(())
    }
}

fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs_f64())
        .unwrap_or(0.0)
}
