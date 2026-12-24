pub mod compact;
pub mod full;
pub mod truncate;

pub use truncate::find_truncation_start;

use crate::model::Model;
use crate::trajectory::Message;
use anyhow::Result;
use serde_json::{Value, json};

pub const N_PRESERVED_MESSAGES: usize = 2;
pub const CHARS_PER_TOKEN: usize = 4;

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
            prompt_template: compact::DEFAULT_PROMPT_TEMPLATE.into(),
            summary_template: compact::DEFAULT_SUMMARY_TEMPLATE.into(),
        }
    }
}

pub struct ContextInput<'a> {
    pub messages: &'a [Message],
    pub context_window: usize,
    pub template_vars: &'a Value,
}

#[derive(Clone, Debug)]
pub struct ContextResult {
    pub messages: Vec<Message>,
    pub new_message: Option<Message>,
    pub summary_response: Option<Message>,
    pub truncated: bool,
    pub compacted: bool,
}

impl ContextResult {
    pub fn unchanged(messages: Vec<Message>) -> Self {
        Self {
            messages,
            new_message: None,
            summary_response: None,
            truncated: false,
            compacted: false,
        }
    }
}

pub struct ContextManager {
    pub(crate) config: ContextConfig,
    pub(crate) start: usize,
    pub(crate) n_truncations: usize,
    pub(crate) n_compactions: usize,
}

impl ContextManager {
    pub fn new(config: ContextConfig) -> Result<Self> {
        Ok(Self {
            config,
            start: N_PRESERVED_MESSAGES,
            n_truncations: 0,
            n_compactions: 0,
        })
    }

    pub fn config(&self) -> &ContextConfig {
        &self.config
    }

    pub async fn prepare(
        &mut self,
        input: ContextInput<'_>,
        model: &dyn Model,
    ) -> Result<ContextResult> {
        match self.config.kind {
            ContextKind::Full => Ok(full::prepare(input.messages)),
            ContextKind::Truncate => Ok(truncate::prepare(self, &input)),
            ContextKind::Compact => compact::prepare(self, &input, model).await,
        }
    }

    pub fn serialize(&self) -> Value {
        match self.config.kind {
            ContextKind::Full => json!({}),
            ContextKind::Truncate => json!({
                "info": {"context": {"start": self.start, "n_truncations": self.n_truncations}}
            }),
            ContextKind::Compact => json!({
                "info": {"context": {"start": self.start, "n_compactions": self.n_compactions}}
            }),
        }
    }
}

pub fn is_assistant_message(message: &Message) -> bool {
    message.role == "assistant"
        || message.fields.get("object").and_then(Value::as_str) == Some("response")
}

pub fn get_total_tokens(message: &Message) -> Option<i64> {
    let response = if message.fields.get("object").and_then(Value::as_str) == Some("response") {
        Some(message.to_value())
    } else {
        message.extra.get("response").cloned()
    };
    response?.get("usage")?.get("total_tokens")?.as_i64()
}

pub fn estimate_tokens(message: &Message) -> i64 {
    let payload = if message.fields.get("object").and_then(Value::as_str) == Some("response") {
        message
            .fields
            .get("output")
            .cloned()
            .unwrap_or_else(|| json!([]))
    } else {
        let mut value = message.to_value();
        if let Some(object) = value.as_object_mut() {
            object.remove("extra");
        }
        value
    };
    (crate::trajectory::to_python_compact_json(&payload).len() / CHARS_PER_TOKEN) as i64
}

pub fn estimate_context_tokens(messages: &[Message]) -> Option<i64> {
    for index in (0..messages.len()).rev() {
        if is_assistant_message(&messages[index]) {
            let tokens = get_total_tokens(&messages[index])?;
            let tail: i64 = messages[index + 1..].iter().map(estimate_tokens).sum();
            return Some(tokens + tail);
        }
    }
    None
}

pub fn preserved_prefix(messages: &[Message]) -> Vec<Message> {
    messages
        .iter()
        .take(N_PRESERVED_MESSAGES.min(messages.len()))
        .cloned()
        .collect()
}
