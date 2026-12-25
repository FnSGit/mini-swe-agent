use crate::trajectory::Message;
use async_trait::async_trait;
use serde_json::Value;
use std::sync::Arc;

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
impl minisweagent_core::Model for AnyModel {
    async fn query(&self, messages: &[Message], kwargs: &Value) -> anyhow::Result<Message> {
        match self {
            Self::Deterministic(model) => Model::query(model, messages, kwargs).await,
            Self::Provider(model) => Model::query(model, messages, kwargs).await,
            Self::Sextant(model) => Model::query(model, messages, kwargs).await,
        }
    }

    async fn query_with_tools(
        &self,
        messages: &[Message],
        tools: &[minisweagent_core::ToolSpec],
        kwargs: &Value,
    ) -> anyhow::Result<Message> {
        match self {
            Self::Deterministic(model) => {
                Model::query_with_tools(model, messages, tools, kwargs).await
            }
            Self::Provider(model) => Model::query_with_tools(model, messages, tools, kwargs).await,
            Self::Sextant(model) => Model::query_with_tools(model, messages, tools, kwargs).await,
        }
    }

    async fn query_text(&self, messages: &[Message]) -> anyhow::Result<Message> {
        match self {
            Self::Deterministic(model) => Model::query_text(model, messages).await,
            Self::Provider(model) => Model::query_text(model, messages).await,
            Self::Sextant(model) => Model::query_text(model, messages).await,
        }
    }

    async fn query_stream(
        &self,
        messages: &[Message],
        kwargs: &Value,
        on_token: &mut dyn crate::model::stream::TokenSink,
    ) -> anyhow::Result<Message> {
        match self {
            Self::Deterministic(model) => {
                Model::query_stream(model, messages, kwargs, on_token).await
            }
            Self::Provider(model) => Model::query_stream(model, messages, kwargs, on_token).await,
            Self::Sextant(model) => Model::query_stream(model, messages, kwargs, on_token).await,
        }
    }

    async fn query_stream_with_tools(
        &self,
        messages: &[Message],
        tools: &[minisweagent_core::ToolSpec],
        kwargs: &Value,
        on_token: &mut dyn crate::model::stream::TokenSink,
    ) -> anyhow::Result<Message> {
        match self {
            Self::Deterministic(model) => {
                Model::query_stream_with_tools(model, messages, tools, kwargs, on_token).await
            }
            Self::Provider(model) => {
                Model::query_stream_with_tools(model, messages, tools, kwargs, on_token).await
            }
            Self::Sextant(model) => {
                Model::query_stream_with_tools(model, messages, tools, kwargs, on_token).await
            }
        }
    }

    fn format_message(
        &self,
        role: &str,
        content: Value,
        extra: crate::trajectory::JsonMap,
    ) -> Message {
        match self {
            Self::Deterministic(model) => Model::format_message(model, role, content, extra),
            Self::Provider(model) => Model::format_message(model, role, content, extra),
            Self::Sextant(model) => Model::format_message(model, role, content, extra),
        }
    }

    fn context_window(&self) -> usize {
        match self {
            Self::Deterministic(model) => Model::context_window(model),
            Self::Provider(model) => Model::context_window(model),
            Self::Sextant(model) => Model::context_window(model),
        }
    }

    async fn resolve_context_window(&self) -> anyhow::Result<usize> {
        match self {
            Self::Deterministic(model) => Model::resolve_context_window(model).await,
            Self::Provider(model) => Model::resolve_context_window(model).await,
            Self::Sextant(model) => Model::resolve_context_window(model).await,
        }
    }

    fn get_template_vars(&self) -> Value {
        match self {
            Self::Deterministic(model) => Model::get_template_vars(model),
            Self::Provider(model) => Model::get_template_vars(model),
            Self::Sextant(model) => Model::get_template_vars(model),
        }
    }

    fn serialize(&self) -> Value {
        match self {
            Self::Deterministic(model) => Model::serialize(model),
            Self::Provider(model) => Model::serialize(model),
            Self::Sextant(model) => Model::serialize(model),
        }
    }
}

/// Compatibility model contract used by the existing CLI and custom test models.
#[async_trait]
pub trait Model: Send + Sync {
    async fn query(&self, messages: &[Message], kwargs: &Value) -> anyhow::Result<Message>;

    async fn query_with_tools(
        &self,
        messages: &[Message],
        tools: &[minisweagent_core::ToolSpec],
        kwargs: &Value,
    ) -> anyhow::Result<Message> {
        let _ = tools;
        self.query(messages, kwargs).await
    }

    async fn query_text(&self, messages: &[Message]) -> anyhow::Result<Message>;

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

    async fn query_stream_with_tools(
        &self,
        messages: &[Message],
        tools: &[minisweagent_core::ToolSpec],
        kwargs: &Value,
        on_token: &mut dyn crate::model::stream::TokenSink,
    ) -> anyhow::Result<Message> {
        let _ = tools;
        self.query_stream(messages, kwargs, on_token).await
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
    ) -> Vec<Message> {
        let vars =
            crate::config::recursive_merge(&[self.get_template_vars(), template_vars.clone()]);
        let template = vars
            .get("observation_template")
            .or_else(|| {
                vars.get("model_kwargs")
                    .and_then(|value| value.get("observation_template"))
            })
            .and_then(Value::as_str)
            .unwrap_or(actions::DEFAULT_OBSERVATION_TEMPLATE);
        actions::format_observation_messages(message, outputs, template, &vars)
    }

    fn context_window(&self) -> usize;

    async fn resolve_context_window(&self) -> anyhow::Result<usize> {
        Ok(self.context_window())
    }

    fn get_template_vars(&self) -> Value;

    fn serialize(&self) -> Value;
}

macro_rules! impl_legacy_model {
    ($ty:ty) => {
        #[async_trait]
        impl Model for $ty {
            async fn query(&self, messages: &[Message], kwargs: &Value) -> anyhow::Result<Message> {
                <$ty as minisweagent_core::Model>::query(self, messages, kwargs).await
            }

            async fn query_with_tools(
                &self,
                messages: &[Message],
                tools: &[minisweagent_core::ToolSpec],
                kwargs: &Value,
            ) -> anyhow::Result<Message> {
                <$ty as minisweagent_core::Model>::query_with_tools(self, messages, tools, kwargs)
                    .await
            }

            async fn query_text(&self, messages: &[Message]) -> anyhow::Result<Message> {
                <$ty as minisweagent_core::Model>::query_text(self, messages).await
            }

            async fn query_stream(
                &self,
                messages: &[Message],
                kwargs: &Value,
                on_token: &mut dyn crate::model::stream::TokenSink,
            ) -> anyhow::Result<Message> {
                <$ty as minisweagent_core::Model>::query_stream(self, messages, kwargs, on_token)
                    .await
            }

            async fn query_stream_with_tools(
                &self,
                messages: &[Message],
                tools: &[minisweagent_core::ToolSpec],
                kwargs: &Value,
                on_token: &mut dyn crate::model::stream::TokenSink,
            ) -> anyhow::Result<Message> {
                <$ty as minisweagent_core::Model>::query_stream_with_tools(
                    self, messages, tools, kwargs, on_token,
                )
                .await
            }

            fn context_window(&self) -> usize {
                <$ty as minisweagent_core::Model>::context_window(self)
            }

            async fn resolve_context_window(&self) -> anyhow::Result<usize> {
                <$ty as minisweagent_core::Model>::resolve_context_window(self).await
            }

            fn get_template_vars(&self) -> Value {
                <$ty as minisweagent_core::Model>::get_template_vars(self)
            }

            fn serialize(&self) -> Value {
                <$ty as minisweagent_core::Model>::serialize(self)
            }
        }
    };
}

impl_legacy_model!(AnyModel);
impl_legacy_model!(DeterministicModel);
impl_legacy_model!(ProviderModel);
impl_legacy_model!(SextantModel);

pub struct LegacyModelAdapter<M> {
    inner: Arc<M>,
}

impl<M> LegacyModelAdapter<M> {
    pub fn new(inner: Arc<M>) -> Self {
        Self { inner }
    }
}

#[async_trait]
impl<M: Model> minisweagent_core::Model for LegacyModelAdapter<M> {
    async fn query(&self, messages: &[Message], kwargs: &Value) -> anyhow::Result<Message> {
        self.inner.query(messages, kwargs).await
    }

    async fn query_with_tools(
        &self,
        messages: &[Message],
        tools: &[minisweagent_core::ToolSpec],
        kwargs: &Value,
    ) -> anyhow::Result<Message> {
        self.inner.query_with_tools(messages, tools, kwargs).await
    }

    async fn query_text(&self, messages: &[Message]) -> anyhow::Result<Message> {
        self.inner.query_text(messages).await
    }

    async fn query_stream(
        &self,
        messages: &[Message],
        kwargs: &Value,
        on_token: &mut dyn crate::model::stream::TokenSink,
    ) -> anyhow::Result<Message> {
        self.inner.query_stream(messages, kwargs, on_token).await
    }

    async fn query_stream_with_tools(
        &self,
        messages: &[Message],
        tools: &[minisweagent_core::ToolSpec],
        kwargs: &Value,
        on_token: &mut dyn crate::model::stream::TokenSink,
    ) -> anyhow::Result<Message> {
        self.inner
            .query_stream_with_tools(messages, tools, kwargs, on_token)
            .await
    }

    fn context_window(&self) -> usize {
        self.inner.context_window()
    }

    async fn resolve_context_window(&self) -> anyhow::Result<usize> {
        self.inner.resolve_context_window().await
    }

    fn get_template_vars(&self) -> Value {
        self.inner.get_template_vars()
    }

    fn serialize(&self) -> Value {
        self.inner.serialize()
    }
}
