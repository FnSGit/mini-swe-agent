use async_trait::async_trait;
use minisweagent_core::{
    CompactContext, ContextInput, ContextPolicy, FullContext, Message, Model, TemplateRenderer,
    TruncateContext,
};
use serde_json::{Value, json};
use std::sync::Arc;

struct SummaryModel;

#[async_trait]
impl Model for SummaryModel {
    async fn query(&self, _messages: &[Message], _kwargs: &Value) -> anyhow::Result<Message> {
        Ok(Message::new("assistant", json!("unused")))
    }

    async fn query_text(&self, _messages: &[Message]) -> anyhow::Result<Message> {
        Ok(Message::new("assistant", json!("summary")))
    }

    fn context_window(&self) -> usize {
        1000
    }

    fn get_template_vars(&self) -> Value {
        json!({})
    }

    fn serialize(&self) -> Value {
        json!({})
    }
}

struct SummaryRenderer;

impl TemplateRenderer for SummaryRenderer {
    fn render(&self, template: &str, vars: &Value) -> anyhow::Result<String> {
        Ok(template.replace(
            "{{ summary }}",
            vars["summary"].as_str().unwrap_or_default(),
        ))
    }
}

fn assistant_with_tokens(content: &str, tokens: u64) -> Message {
    let mut extra = serde_json::Map::new();
    extra.insert(
        "response".into(),
        json!({"usage": {"total_tokens": tokens}}),
    );
    Message::new("assistant", json!(content)).with_extra(extra)
}

#[tokio::test]
async fn full_context_returns_every_message() {
    let messages = vec![
        Message::new("system", json!("s")),
        Message::new("user", json!("u")),
    ];
    let mut context = FullContext;
    let result = context
        .prepare(
            ContextInput {
                messages: &messages,
                context_window: 10,
                template_vars: &json!({}),
            },
            &SummaryModel,
        )
        .await
        .unwrap();
    assert_eq!(result.messages, messages);
    assert_eq!(context.serialize(), json!({}));
}

#[tokio::test]
async fn truncate_context_drops_oldest_turn_and_tracks_state() {
    let mut messages = vec![
        Message::new("system", json!("s")),
        Message::new("user", json!("task")),
    ];
    messages.extend([
        assistant_with_tokens(&format!("old {}", "x".repeat(500)), 950),
        Message::new("tool", json!("old output")),
        assistant_with_tokens(&format!("new {}", "x".repeat(500)), 950),
        Message::new("tool", json!("new output")),
    ]);
    let mut context = TruncateContext::new(0.9, 0.1);
    let result = context
        .prepare(
            ContextInput {
                messages: &messages,
                context_window: 1000,
                template_vars: &json!({}),
            },
            &SummaryModel,
        )
        .await
        .unwrap();
    assert!(result.truncated);
    assert_eq!(
        result.messages,
        vec![
            messages[0].clone(),
            messages[1].clone(),
            messages[4].clone(),
            messages[5].clone()
        ]
    );
    assert_eq!(
        context.serialize(),
        json!({"info": {"context": {"start": 4, "n_truncations": 1}}})
    );
}

#[tokio::test]
async fn compact_context_creates_summary_and_tracks_state() {
    let messages = vec![
        Message::new("system", json!("s")),
        Message::new("user", json!("task")),
        assistant_with_tokens("work", 950),
        Message::new("tool", json!("output")),
    ];
    let mut context = CompactContext::new(
        0.9,
        "summarize",
        "summary: {{ summary }}",
        Arc::new(SummaryRenderer),
    );
    let result = context
        .prepare(
            ContextInput {
                messages: &messages,
                context_window: 1000,
                template_vars: &json!({"task": "task"}),
            },
            &SummaryModel,
        )
        .await
        .unwrap();
    assert!(result.compacted);
    assert_eq!(result.new_message.unwrap().content, "summary: summary");
    assert_eq!(
        context.serialize(),
        json!({"info": {"context": {"start": 4, "n_compactions": 1}}})
    );
}
