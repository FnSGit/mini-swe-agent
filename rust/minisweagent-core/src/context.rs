use crate::{Message, Model};
use async_trait::async_trait;
use serde_json::Value;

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

#[async_trait]
pub trait ContextPolicy: Send + Sync {
    async fn prepare(
        &mut self,
        input: ContextInput<'_>,
        model: &dyn Model,
    ) -> anyhow::Result<ContextResult>;

    fn serialize(&self) -> Value;
}
