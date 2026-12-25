pub mod compact;
pub mod full;
pub mod truncate;

use anyhow::{Context, Result};
use async_trait::async_trait;
pub use minisweagent_core::{
    CHARS_PER_TOKEN, ContextInput, ContextResult, DEFAULT_PROMPT_TEMPLATE,
    DEFAULT_SUMMARY_TEMPLATE, N_PRESERVED_MESSAGES, TruncateContext, estimate_context_tokens,
    estimate_tokens, find_truncation_start, get_total_tokens, is_assistant_message,
    preserved_prefix,
};
use minisweagent_core::{
    CompactContext, ContextPolicy, FullContext, JsonMap, Message, Model as CoreModel, ToolSpec,
};
use serde_json::Value;
use std::sync::Arc;

use crate::model::Model as LegacyModel;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ContextKind {
    Full,
    Truncate,
    #[default]
    Compact,
}

#[derive(Clone, Debug)]
pub struct ContextConfig {
    pub kind: ContextKind,
    pub threshold: f64,
    pub keep_ratio: f64,
    pub prompt_template: String,
    pub summary_template: String,
}

impl Default for ContextConfig {
    fn default() -> Self {
        Self {
            kind: ContextKind::Compact,
            threshold: 0.9,
            keep_ratio: 0.5,
            prompt_template: DEFAULT_PROMPT_TEMPLATE.into(),
            summary_template: DEFAULT_SUMMARY_TEMPLATE.into(),
        }
    }
}

pub struct ContextManager {
    config: ContextConfig,
    policy: Box<dyn ContextPolicy>,
}

impl ContextManager {
    pub fn new(config: ContextConfig) -> Result<Self> {
        let policy: Box<dyn ContextPolicy> = match config.kind {
            ContextKind::Full => Box::new(FullContext),
            ContextKind::Truncate => {
                Box::new(TruncateContext::new(config.threshold, config.keep_ratio))
            }
            ContextKind::Compact => Box::new(CompactContext::new(
                config.threshold,
                config.prompt_template.clone(),
                config.summary_template.clone(),
                Arc::new(ContextTemplateRenderer),
            )),
        };
        Ok(Self { config, policy })
    }

    pub fn config(&self) -> &ContextConfig {
        &self.config
    }

    pub async fn prepare(
        &mut self,
        input: ContextInput<'_>,
        model: &dyn LegacyModel,
    ) -> Result<ContextResult> {
        self.policy.prepare(input, &LegacyModelRef(model)).await
    }

    pub fn serialize(&self) -> Value {
        self.policy.serialize()
    }
}

#[async_trait]
impl ContextPolicy for ContextManager {
    async fn prepare(
        &mut self,
        input: ContextInput<'_>,
        model: &dyn CoreModel,
    ) -> Result<ContextResult> {
        self.policy.prepare(input, model).await
    }

    fn serialize(&self) -> Value {
        ContextManager::serialize(self)
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct ContextTemplateRenderer;

impl minisweagent_core::TemplateRenderer for ContextTemplateRenderer {
    fn render(&self, template: &str, vars: &Value) -> Result<String> {
        let mut env = minijinja::Environment::new();
        env.set_undefined_behavior(minijinja::UndefinedBehavior::Strict);
        env.add_template_owned("template", template.to_string())
            .context("invalid template")?;
        env.get_template("template")?
            .render(vars)
            .context("template rendering failed")
    }
}

struct LegacyModelRef<'a>(&'a dyn LegacyModel);

#[async_trait]
impl CoreModel for LegacyModelRef<'_> {
    async fn query(&self, messages: &[Message], kwargs: &Value) -> Result<Message> {
        self.0.query(messages, kwargs).await
    }

    async fn query_with_tools(
        &self,
        messages: &[Message],
        tools: &[ToolSpec],
        kwargs: &Value,
    ) -> Result<Message> {
        self.0.query_with_tools(messages, tools, kwargs).await
    }

    async fn query_text(&self, messages: &[Message]) -> Result<Message> {
        self.0.query_text(messages).await
    }

    async fn query_stream(
        &self,
        messages: &[Message],
        kwargs: &Value,
        on_token: &mut dyn llm_stream::TokenSink,
    ) -> Result<Message> {
        self.0.query_stream(messages, kwargs, on_token).await
    }

    async fn query_stream_with_tools(
        &self,
        messages: &[Message],
        tools: &[ToolSpec],
        kwargs: &Value,
        on_token: &mut dyn llm_stream::TokenSink,
    ) -> Result<Message> {
        self.0
            .query_stream_with_tools(messages, tools, kwargs, on_token)
            .await
    }

    fn format_message(&self, role: &str, content: Value, extra: JsonMap) -> Message {
        self.0.format_message(role, content, extra)
    }

    fn context_window(&self) -> usize {
        self.0.context_window()
    }

    async fn resolve_context_window(&self) -> Result<usize> {
        self.0.resolve_context_window().await
    }

    fn get_template_vars(&self) -> Value {
        self.0.get_template_vars()
    }

    fn serialize(&self) -> Value {
        self.0.serialize()
    }
}
