use crate::trajectory::Message;
use async_trait::async_trait;
use serde_json::Value;

pub mod actions;
pub mod deterministic;
pub mod provider;
pub mod sextant;
pub mod stats;
pub mod stream;

pub use actions::{Action, FormatError, actions_to_value, bash_tool, parse_toolcall_actions};
pub use deterministic::{DeterministicModel, DeterministicModelConfig};
pub use provider::{ModelPricing, ProviderModel, ProviderModelConfig, ProviderProtocol};
pub use sextant::{CostTracking, SextantModel, SextantModelConfig};
pub use stats::{ModelStats, SharedModelStats, shared_stats};

/// Cross-protocol thinking/reasoning level, aligned with sextant's `off..max` scale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThinkingLevel {
    Off,
    Minimal,
    Low,
    Medium,
    High,
    Xhigh,
    Max,
}

impl ThinkingLevel {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "off" | "none" | "disabled" => Some(Self::Off),
            "minimal" => Some(Self::Minimal),
            "low" => Some(Self::Low),
            "medium" => Some(Self::Medium),
            "high" => Some(Self::High),
            "xhigh" | "x-high" => Some(Self::Xhigh),
            "max" => Some(Self::Max),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Minimal => "minimal",
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Xhigh => "xhigh",
            Self::Max => "max",
        }
    }

    /// Sextant's Chat/Responses endpoints recognize the three standard effort strings.
    pub fn sextant_effort(self) -> Option<&'static str> {
        match self {
            Self::Off => None,
            Self::Minimal | Self::Low => Some("low"),
            Self::Medium => Some("medium"),
            Self::High | Self::Xhigh | Self::Max => Some("high"),
        }
    }

    /// OpenAI Chat Completions `reasoning_effort`; high levels collapse to `high`.
    pub fn openai_effort(self) -> Option<&'static str> {
        match self {
            Self::Off => None,
            Self::Minimal => Some("minimal"),
            Self::Low => Some("low"),
            Self::Medium => Some("medium"),
            Self::High | Self::Xhigh | Self::Max => Some("high"),
        }
    }

    /// Anthropic adaptive thinking `output_config.effort`; `Minimal` maps up to `low`.
    pub fn anthropic_effort(self) -> Option<&'static str> {
        match self {
            Self::Off => None,
            Self::Minimal | Self::Low => Some("low"),
            Self::Medium => Some("medium"),
            Self::High => Some("high"),
            Self::Xhigh => Some("xhigh"),
            Self::Max => Some("max"),
        }
    }
}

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

/// Concrete model chosen from a config's `model_class`; lets callers pick a model at runtime
/// without dynamic dispatch over the whole trait.
pub enum AnyModel {
    Deterministic(DeterministicModel),
    Provider(ProviderModel),
    Sextant(SextantModel),
}

impl AnyModel {
    pub fn model_name(&self) -> &str {
        match self {
            Self::Deterministic(_) => "deterministic",
            Self::Provider(model) => model.config().model_name.as_str(),
            Self::Sextant(model) => model.config().model_name.as_str(),
        }
    }
}

#[async_trait]
impl Model for AnyModel {
    async fn query(&self, messages: &[Message], kwargs: &Value) -> anyhow::Result<Message> {
        match self {
            Self::Deterministic(model) => model.query(messages, kwargs).await,
            Self::Provider(model) => model.query(messages, kwargs).await,
            Self::Sextant(model) => model.query(messages, kwargs).await,
        }
    }

    async fn query_text(&self, messages: &[Message]) -> anyhow::Result<Message> {
        match self {
            Self::Deterministic(model) => model.query_text(messages).await,
            Self::Provider(model) => model.query_text(messages).await,
            Self::Sextant(model) => model.query_text(messages).await,
        }
    }

    async fn query_stream(
        &self,
        messages: &[Message],
        kwargs: &Value,
        on_token: &mut dyn crate::model::stream::TokenSink,
    ) -> anyhow::Result<Message> {
        match self {
            Self::Deterministic(model) => model.query_stream(messages, kwargs, on_token).await,
            Self::Provider(model) => model.query_stream(messages, kwargs, on_token).await,
            Self::Sextant(model) => model.query_stream(messages, kwargs, on_token).await,
        }
    }

    fn format_message(
        &self,
        role: &str,
        content: Value,
        extra: crate::trajectory::JsonMap,
    ) -> Message {
        match self {
            Self::Deterministic(model) => model.format_message(role, content, extra),
            Self::Provider(model) => model.format_message(role, content, extra),
            Self::Sextant(model) => model.format_message(role, content, extra),
        }
    }

    fn format_observation_messages(
        &self,
        message: &Message,
        outputs: &[Value],
        template_vars: &Value,
    ) -> Vec<Message> {
        match self {
            Self::Deterministic(model) => {
                model.format_observation_messages(message, outputs, template_vars)
            }
            Self::Provider(model) => {
                model.format_observation_messages(message, outputs, template_vars)
            }
            Self::Sextant(model) => {
                model.format_observation_messages(message, outputs, template_vars)
            }
        }
    }

    fn context_window(&self) -> usize {
        match self {
            Self::Deterministic(model) => model.context_window(),
            Self::Provider(model) => model.context_window(),
            Self::Sextant(model) => model.context_window(),
        }
    }

    async fn resolve_context_window(&self) -> anyhow::Result<usize> {
        match self {
            Self::Deterministic(model) => model.resolve_context_window().await,
            Self::Provider(model) => model.resolve_context_window().await,
            Self::Sextant(model) => model.resolve_context_window().await,
        }
    }

    fn get_template_vars(&self) -> Value {
        match self {
            Self::Deterministic(model) => model.get_template_vars(),
            Self::Provider(model) => model.get_template_vars(),
            Self::Sextant(model) => model.get_template_vars(),
        }
    }

    fn serialize(&self) -> Value {
        match self {
            Self::Deterministic(model) => model.serialize(),
            Self::Provider(model) => model.serialize(),
            Self::Sextant(model) => model.serialize(),
        }
    }
}

#[async_trait]
pub trait Model: Send + Sync {
    async fn query(&self, messages: &[Message], kwargs: &Value) -> anyhow::Result<Message>;

    async fn query_text(&self, messages: &[Message]) -> anyhow::Result<Message>;

    /// Sends one model request and forwards visible text deltas to `on_token` as they arrive.
    /// Models without a streaming protocol fall back to `query` and emit the final text once.
    async fn query_stream(
        &self,
        messages: &[Message],
        kwargs: &Value,
        on_token: &mut dyn crate::model::stream::TokenSink,
    ) -> anyhow::Result<Message> {
        let message = self.query(messages, kwargs).await?;
        if let Some(text) = message.content.as_str()
            && !text.is_empty()
        {
            on_token.on_token(text);
        }
        Ok(message)
    }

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
