use crate::{JsonMap, Message};
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunPhase {
    #[default]
    Running,
    AwaitingTools,
    Finished,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct RunState {
    pub phase: RunPhase,
    pub cost: f64,
    pub n_calls: u64,
    pub n_consecutive_format_errors: u32,
    pub elapsed_seconds: u64,
}

pub trait RunLimits: Send + Sync {
    fn check(&self, state: &RunState) -> Option<Message>;
}

#[derive(Clone, Copy, Debug)]
pub struct StandardLimits {
    pub step_limit: u64,
    pub cost_limit: f64,
    pub wall_time_limit_seconds: u64,
}

impl Default for StandardLimits {
    fn default() -> Self {
        Self {
            step_limit: 0,
            cost_limit: 3.0,
            wall_time_limit_seconds: 0,
        }
    }
}

impl RunLimits for StandardLimits {
    fn check(&self, state: &RunState) -> Option<Message> {
        if (self.step_limit > 0 && state.n_calls >= self.step_limit)
            || (self.cost_limit > 0.0 && state.cost >= self.cost_limit)
        {
            return Some(exit_message("LimitsExceeded", "LimitsExceeded", ""));
        }
        if self.wall_time_limit_seconds > 0 && state.elapsed_seconds >= self.wall_time_limit_seconds
        {
            return Some(exit_message("TimeExceeded", "TimeExceeded", ""));
        }
        None
    }
}

pub fn exit_message(exit_status: &str, content: &str, submission: &str) -> Message {
    let mut extra = JsonMap::new();
    extra.insert("exit_status".into(), json!(exit_status));
    extra.insert("submission".into(), json!(submission));
    Message::new("exit", Value::String(content.into())).with_extra(extra)
}
