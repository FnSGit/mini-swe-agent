use crate::trajectory::Message;
use async_trait::async_trait;
use serde_json::Value;

pub mod actions;
pub mod deterministic;
pub mod sextant;
pub mod stats;

pub use actions::{
    Action, FormatError, actions_to_value, bash_tool, parse_toolcall_actions,
};
pub use deterministic::{DeterministicModel, DeterministicModelConfig};
pub use sextant::{CostTracking, SextantModel, SextantModelConfig};
pub use stats::{ModelStats, SharedModelStats, shared_stats};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelKind {
    Chat,
    Responses,
    Textbased,
    Deterministic,
}

pub fn model_kind_from_class(spec: &str) -> ModelKind {
    let lower = spec.to_ascii_lowercase();
    if lower.contains("deterministic") {
        ModelKind::Deterministic
    } else if lower.contains("textbased") {
        ModelKind::Textbased
    } else if lower.contains("response") {
        ModelKind::Responses
    } else {
        ModelKind::Chat
    }
}

#[async_trait]
pub trait Model: Send + Sync {
    async fn query(&self, messages: &[Message], kwargs: &Value) -> anyhow::Result<Message>;

    async fn query_text(&self, messages: &[Message]) -> anyhow::Result<Message>;

    fn format_message(
        &self,
        role: &str,
        content: Value,
        extra: crate::trajectory::JsonMap,
    ) -> Message {
        Message::new(role, content).with_extra(extra)
    }

    fn format_observation_messages(
        &self,
        message: &Message,
        outputs: &[Value],
        template_vars: &Value,
    ) -> Vec<Message>;

    fn context_window(&self) -> usize;

    async fn resolve_context_window(&self) -> anyhow::Result<usize> {
        Ok(self.context_window())
    }

    fn get_template_vars(&self) -> Value;

    fn serialize(&self) -> Value;
}
