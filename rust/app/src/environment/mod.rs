pub mod bubblewrap;
pub mod contree;
pub mod docker;
pub mod local;
pub mod modal;
pub mod process;
pub mod singularity;
pub mod swerex;

use async_trait::async_trait;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

pub use bubblewrap::{BubblewrapEnvironment, BubblewrapEnvironmentConfig};
pub use contree::{ContreeConfig, ContreeEnvironment};
pub use docker::{DockerEnvironment, DockerEnvironmentConfig};
pub use local::{LocalEnvironment, LocalEnvironmentConfig};
pub use modal::{SwerexModalConfig, SwerexModalEnvironment};
pub use singularity::{SingularityEnvironment, SingularityEnvironmentConfig};
pub use swerex::{SweRexConfig, SweRexEnvironment, SwerexDockerConfig, SwerexDockerEnvironment};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Action {
    pub command: String,
}

impl Action {
    pub fn new(command: impl Into<String>) -> Self {
        Self {
            command: command.into(),
        }
    }

    pub fn from_value(value: &Value) -> Self {
        Self {
            command: value
                .get("command")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct ExecOptions {
    pub cwd: Option<PathBuf>,
    pub timeout: Option<Duration>,
    pub env: BTreeMap<String, String>,
}

#[derive(Clone, Debug)]
pub struct ExecutionOutput {
    pub output: String,
    pub returncode: i32,
    pub exception_info: String,
    pub extra: Value,
    pub submitted: Option<String>,
}

impl ExecutionOutput {
    pub fn success(output: String, returncode: i32) -> Self {
        Self {
            output,
            returncode,
            exception_info: String::new(),
            extra: Value::Object(Map::new()),
            submitted: None,
        }
    }

    pub fn failure(
        output: String,
        exception_info: String,
        exception_type: &str,
        exception: String,
    ) -> Self {
        let mut extra = Map::new();
        extra.insert(
            "exception_type".into(),
            Value::String(exception_type.into()),
        );
        extra.insert("exception".into(), Value::String(exception));
        Self {
            output,
            returncode: -1,
            exception_info,
            extra: Value::Object(extra),
            submitted: None,
        }
    }

    pub fn to_value(&self) -> Value {
        let mut map = Map::new();
        map.insert("output".into(), Value::String(self.output.clone()));
        map.insert("returncode".into(), json!(self.returncode));
        map.insert(
            "exception_info".into(),
            Value::String(self.exception_info.clone()),
        );
        if self.extra.as_object().is_some_and(|m| !m.is_empty()) {
            map.insert("extra".into(), self.extra.clone());
        }
        Value::Object(map)
    }
}

#[async_trait]
pub trait Environment: Send + Sync {
    async fn execute(&self, action: &Action, options: &ExecOptions) -> ExecutionOutput;

    fn get_template_vars(&self) -> Value;

    fn serialize(&self) -> Value;
}

fn detect_submit(output: &str) -> Option<String> {
    let trimmed = output.trim_start();
    let mut lines = trimmed.split_inclusive('\n');
    let first = lines.next()?;
    if first.trim() == "COMPLETE_TASK_AND_SUBMIT_FINAL_OUTPUT" {
        Some(lines.collect())
    } else {
        None
    }
}

pub(crate) fn apply_submit_marker(mut output: ExecutionOutput) -> ExecutionOutput {
    if output.returncode == 0 {
        output.submitted = detect_submit(&output.output);
    }
    output
}
