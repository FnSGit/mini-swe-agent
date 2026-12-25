use crate::{JsonMap, Message, ToolSpec};
use async_trait::async_trait;
use llm_stream::TokenSink;
use serde_json::Value;

#[async_trait]
pub trait Model: Send + Sync {
    async fn query(&self, messages: &[Message], kwargs: &Value) -> anyhow::Result<Message>;

    async fn query_with_tools(
        &self,
        messages: &[Message],
        _tools: &[ToolSpec],
        kwargs: &Value,
    ) -> anyhow::Result<Message> {
        self.query(messages, kwargs).await
    }

    async fn query_text(&self, messages: &[Message]) -> anyhow::Result<Message>;

    async fn query_stream(
        &self,
        messages: &[Message],
        kwargs: &Value,
        on_token: &mut dyn TokenSink,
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
        tools: &[ToolSpec],
        kwargs: &Value,
        on_token: &mut dyn TokenSink,
    ) -> anyhow::Result<Message> {
        let _ = tools;
        self.query_stream(messages, kwargs, on_token).await
    }

    fn format_message(&self, role: &str, content: Value, extra: JsonMap) -> Message {
        Message::new(role, content).with_extra(extra)
    }

    fn context_window(&self) -> usize;

    async fn resolve_context_window(&self) -> anyhow::Result<usize> {
        Ok(self.context_window())
    }

    fn get_template_vars(&self) -> Value;

    fn serialize(&self) -> Value;
}
