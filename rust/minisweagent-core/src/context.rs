use crate::{JsonMap, Message, Model, TemplateRenderer, to_compact_json};
use async_trait::async_trait;
use serde_json::{Value, json};
use std::sync::Arc;

pub const N_PRESERVED_MESSAGES: usize = 2;
pub const CHARS_PER_TOKEN: usize = 4;

pub const DEFAULT_PROMPT_TEMPLATE: &str = "Your context window is almost full, so the conversation so far will be replaced by a summary that you write now.\nWrite a detailed summary that allows you to continue working on the task without repeating any work that has already been done. It should be detailed enough to answer specific questions about what you did, what you found out, and why.\n\nOrganize your summary into these sections:\n\n1. Task: what the user asked you to do, including all requirements and constraints.\n2. Approach: your overall plan and the steps you took.\n3. Key decisions: important choices you made and why.\n4. Files: every file you created, modified, inspected, or deleted, with paths.\n5. Progress: what is done, what remains, and any blockers.\n6. Errors: errors encountered and how you resolved them.\n7. Commands: important commands run and their results.\n8. State: current environment state, running processes, and relevant variable values.";

pub const DEFAULT_SUMMARY_TEMPLATE: &str = "[Context compaction] Your earlier work on this task was replaced by the summary below to free up context space. The task description above still applies, and the state of the environment (files, installed packages, etc.) is unchanged. Continue working on the task from where you left off.\n\n<summary>\n{{ summary }}\n</summary>";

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

#[derive(Clone, Copy, Debug, Default)]
pub struct FullContext;

#[async_trait]
impl ContextPolicy for FullContext {
    async fn prepare(
        &mut self,
        input: ContextInput<'_>,
        _model: &dyn Model,
    ) -> anyhow::Result<ContextResult> {
        Ok(ContextResult::unchanged(input.messages.to_vec()))
    }

    fn serialize(&self) -> Value {
        json!({})
    }
}

#[derive(Clone, Debug)]
pub struct TruncateContext {
    pub threshold: f64,
    pub keep_ratio: f64,
    pub start: usize,
    pub n_truncations: usize,
}

impl TruncateContext {
    pub fn new(threshold: f64, keep_ratio: f64) -> Self {
        Self {
            threshold,
            keep_ratio,
            start: N_PRESERVED_MESSAGES,
            n_truncations: 0,
        }
    }
}

#[async_trait]
impl ContextPolicy for TruncateContext {
    async fn prepare(
        &mut self,
        input: ContextInput<'_>,
        _model: &dyn Model,
    ) -> anyhow::Result<ContextResult> {
        let messages = visible_messages(input.messages, self.start);
        let tokens = estimate_context_tokens(&messages);
        let threshold = self.threshold * input.context_window as f64;
        if tokens.is_none() || (tokens.unwrap() as f64) < threshold {
            return Ok(ContextResult::unchanged(messages));
        }
        let budget = (self.keep_ratio * input.context_window as f64) as i64;
        let Some(new_start) = find_truncation_start(input.messages, self.start, budget) else {
            return Ok(ContextResult::unchanged(messages));
        };
        if new_start <= self.start {
            return Ok(ContextResult::unchanged(messages));
        }
        self.start = new_start;
        self.n_truncations += 1;
        let mut result = preserved_prefix(input.messages);
        result.extend(input.messages[self.start..].iter().cloned());
        Ok(ContextResult {
            messages: result,
            new_message: None,
            summary_response: None,
            truncated: true,
            compacted: false,
        })
    }

    fn serialize(&self) -> Value {
        json!({
            "info": {"context": {"start": self.start, "n_truncations": self.n_truncations}}
        })
    }
}

#[derive(Clone)]
pub struct CompactContext {
    pub threshold: f64,
    pub prompt_template: String,
    pub summary_template: String,
    pub renderer: Arc<dyn TemplateRenderer>,
    pub start: usize,
    pub n_compactions: usize,
}

impl CompactContext {
    pub fn new(
        threshold: f64,
        prompt_template: impl Into<String>,
        summary_template: impl Into<String>,
        renderer: Arc<dyn TemplateRenderer>,
    ) -> Self {
        Self {
            threshold,
            prompt_template: prompt_template.into(),
            summary_template: summary_template.into(),
            renderer,
            start: N_PRESERVED_MESSAGES,
            n_compactions: 0,
        }
    }
}

#[async_trait]
impl ContextPolicy for CompactContext {
    async fn prepare(
        &mut self,
        input: ContextInput<'_>,
        model: &dyn Model,
    ) -> anyhow::Result<ContextResult> {
        let messages = visible_messages(input.messages, self.start);
        let tokens = estimate_context_tokens(&messages);
        let threshold = self.threshold * input.context_window as f64;
        if tokens.is_none() || (tokens.unwrap() as f64) < threshold {
            return Ok(ContextResult::unchanged(messages));
        }
        let prompt = self
            .renderer
            .render(&self.prompt_template, input.template_vars)?;
        let request = model.format_message("user", Value::String(prompt), JsonMap::new());
        let mut query_messages = messages.clone();
        query_messages.push(request.clone());
        let response = model.query_text(&query_messages).await?;
        let summary = response
            .content
            .as_str()
            .unwrap_or_default()
            .trim()
            .to_string();
        if summary.is_empty() {
            return Ok(ContextResult {
                messages,
                new_message: None,
                summary_response: Some(response),
                truncated: false,
                compacted: false,
            });
        }
        let mut summary_context = input.template_vars.as_object().cloned().unwrap_or_default();
        summary_context.insert("summary".into(), Value::String(summary));
        let content = self
            .renderer
            .render(&self.summary_template, &Value::Object(summary_context))?;
        let mut extra = JsonMap::new();
        extra.insert(
            "compaction".into(),
            json!({
                "replaced_messages": [self.start, input.messages.len()],
                "request": request.to_value(),
                "response": response.to_value()
            }),
        );
        let new_message = Message::new("user", Value::String(content)).with_extra(extra);
        self.start = input.messages.len();
        self.n_compactions += 1;
        Ok(ContextResult {
            messages,
            new_message: Some(new_message),
            summary_response: Some(response),
            truncated: false,
            compacted: true,
        })
    }

    fn serialize(&self) -> Value {
        json!({
            "info": {"context": {"start": self.start, "n_compactions": self.n_compactions}}
        })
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
    (to_compact_json(&payload).len() / CHARS_PER_TOKEN) as i64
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

fn visible_messages(messages: &[Message], start: usize) -> Vec<Message> {
    let mut visible = preserved_prefix(messages);
    if start < messages.len() {
        visible.extend(messages[start..].iter().cloned());
    }
    visible
}

pub fn find_truncation_start(
    messages: &[Message],
    start: usize,
    budget_tokens: i64,
) -> Option<usize> {
    let start = start.max(N_PRESERVED_MESSAGES);
    let candidates: Vec<usize> = (start..messages.len())
        .filter(|index| is_assistant_message(&messages[*index]))
        .collect();
    if candidates.is_empty() {
        return None;
    }
    let mut cut = *candidates.last().expect("non-empty candidates");
    let mut kept_tokens: i64 = messages[cut..].iter().map(estimate_tokens).sum();
    for (prev, current) in candidates[..candidates.len() - 1]
        .iter()
        .rev()
        .zip(candidates[1..].iter().rev())
    {
        kept_tokens += messages[*prev..*current]
            .iter()
            .map(estimate_tokens)
            .sum::<i64>();
        if kept_tokens > budget_tokens {
            break;
        }
        cut = *prev;
    }
    (cut > start).then_some(cut)
}
