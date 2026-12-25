use crate::model::actions::{
    actions_from_tool_calls, actions_to_value, bash_tool_spec, parse_tool_calls,
    tool_calls_to_value,
};
use crate::model::sextant::CostTracking;
use crate::model::stream::{
    AnthropicStreamAccumulator, OpenAiChatAccumulator, consume_sse, is_event_stream,
};
use crate::model::{SharedModelStats, ThinkingLevel};
use crate::trajectory::{JsonMap, Message};
use anyhow::{Context, Result, bail};
use async_trait::async_trait;
use reqwest::header::HeaderMap;
use serde_json::{Map, Value, json};
use std::time::SystemTime;

const DEFAULT_CONTEXT_WINDOW: usize = 128_000;
const DEFAULT_ANTHROPIC_MAX_TOKENS: u64 = 4096;
const ANTHROPIC_VERSION: &str = "2023-06-01";

/// Keys in `model_kwargs` that belong to the agent config rather than the provider request body.
const CONFIG_ONLY_KEYS: &[&str] = &[
    "action_regex",
    "api_base",
    "api_key",
    "base_url",
    "context_window",
    "cost_per_call",
    "cost_tracking",
    "custom_llm_provider",
    "format_error_template",
    "litellm_model_registry",
    "model_class",
    "model_name",
    "multimodal_regex",
    "observation_template",
    "pricing",
    "protocol",
    "set_cache_control",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderProtocol {
    OpenAiChat,
    AnthropicMessages,
}

impl ProviderProtocol {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OpenAiChat => "openai",
            Self::AnthropicMessages => "anthropic",
        }
    }
}

/// Per-million-token prices, matching sextant's `/admin/api/model-prices` units.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelPricing {
    pub input: f64,
    pub output: f64,
    pub cache: f64,
}

#[derive(Clone, Debug)]
pub struct ProviderModelConfig {
    pub protocol: ProviderProtocol,
    pub base_url: String,
    pub model_name: String,
    pub model_kwargs: Value,
    pub context_window: Option<usize>,
    pub cost_tracking: CostTracking,
    pub api_key: Option<String>,
    pub pricing: Option<ModelPricing>,
    pub cost_per_call: Option<f64>,
    pub thinking_level: Option<ThinkingLevel>,
}

impl ProviderModelConfig {
    pub fn new(protocol: ProviderProtocol) -> Self {
        Self {
            protocol,
            base_url: match protocol {
                ProviderProtocol::OpenAiChat => "https://api.openai.com/v1".into(),
                ProviderProtocol::AnthropicMessages => "https://api.anthropic.com".into(),
            },
            model_name: String::new(),
            model_kwargs: Value::Object(Map::new()),
            context_window: None,
            cost_tracking: CostTracking::Default,
            api_key: None,
            pricing: None,
            cost_per_call: None,
            thinking_level: None,
        }
    }
}

pub struct ProviderModel {
    config: ProviderModelConfig,
    client: reqwest::Client,
    stats: SharedModelStats,
}

impl ProviderModel {
    pub fn new(config: ProviderModelConfig, stats: SharedModelStats) -> Result<Self> {
        let client = reqwest::Client::builder()
            .build()
            .context("failed to build HTTP client")?;
        Ok(Self {
            config,
            client,
            stats,
        })
    }

    pub fn stats(&self) -> SharedModelStats {
        self.stats.clone()
    }

    pub fn config(&self) -> &ProviderModelConfig {
        &self.config
    }

    fn endpoint_url(&self) -> String {
        let base = self.config.base_url.trim_end_matches('/');
        match self.config.protocol {
            ProviderProtocol::OpenAiChat => {
                if base.ends_with("/chat/completions") {
                    base.to_string()
                } else if base.ends_with("/v1") {
                    format!("{base}/chat/completions")
                } else {
                    format!("{base}/v1/chat/completions")
                }
            }
            ProviderProtocol::AnthropicMessages => {
                if base.ends_with("/messages") {
                    base.to_string()
                } else if base.ends_with("/v1") {
                    format!("{base}/messages")
                } else {
                    format!("{base}/v1/messages")
                }
            }
        }
    }

    fn api_model_name(&self) -> String {
        let prefix = match self.config.protocol {
            ProviderProtocol::OpenAiChat => "openai/",
            ProviderProtocol::AnthropicMessages => "anthropic/",
        };
        self.config
            .model_name
            .strip_prefix(prefix)
            .unwrap_or(&self.config.model_name)
            .to_string()
    }

    fn filtered_model_kwargs(&self) -> Map<String, Value> {
        let mut out = Map::new();
        if let Some(extra) = self.config.model_kwargs.as_object() {
            for (key, value) in extra {
                if !CONFIG_ONLY_KEYS.contains(&key.as_str()) {
                    out.insert(key.clone(), value.clone());
                }
            }
        }
        out
    }

    fn request_body(
        &self,
        messages: &[Message],
        kwargs: &Value,
        text_only: bool,
        stream: bool,
    ) -> Result<Value> {
        self.request_body_with_tools(messages, &[], kwargs, text_only, stream)
    }

    fn request_body_with_tools(
        &self,
        messages: &[Message],
        tools: &[minisweagent_core::ToolSpec],
        kwargs: &Value,
        text_only: bool,
        stream: bool,
    ) -> Result<Value> {
        let mut body = Map::new();
        body.insert("model".into(), Value::String(self.api_model_name()));
        match self.config.protocol {
            ProviderProtocol::OpenAiChat => {
                body.insert(
                    "messages".into(),
                    Value::Array(messages.iter().map(api_message).collect()),
                );
                // query_text keeps tools declared (needed for tool-call history) but forbids calls,
                // matching the original litellm model.
                let tool_specs = if tools.is_empty() {
                    vec![bash_tool_spec()]
                } else {
                    tools.to_vec()
                };
                body.insert(
                    "tools".into(),
                    Value::Array(
                        tool_specs
                            .iter()
                            .map(minisweagent_core::ToolSpec::to_openai_value)
                            .collect(),
                    ),
                );
                if text_only {
                    body.insert("tool_choice".into(), Value::String("none".into()));
                }
                if let Some(level) = self.config.thinking_level
                    && let Some(effort) = level.openai_effort()
                {
                    body.insert("reasoning_effort".into(), json!(effort));
                }
            }
            ProviderProtocol::AnthropicMessages => {
                let (system, api_messages) = anthropic_messages(messages)?;
                body.insert("max_tokens".into(), json!(DEFAULT_ANTHROPIC_MAX_TOKENS));
                match self.config.thinking_level {
                    Some(ThinkingLevel::Off) => {
                        // Explicit off must override models that enable thinking by default.
                        body.insert("thinking".into(), json!({"type": "disabled"}));
                    }
                    Some(level) => {
                        if let Some(effort) = level.anthropic_effort() {
                            body.insert("thinking".into(), json!({"type": "adaptive"}));
                            body.insert("output_config".into(), json!({"effort": effort}));
                        }
                    }
                    None => {}
                }
                if let Some(system) = system {
                    body.insert("system".into(), Value::String(system));
                }
                body.insert("messages".into(), Value::Array(api_messages));
                if !text_only {
                    let tool_specs = if tools.is_empty() {
                        vec![bash_tool_spec()]
                    } else {
                        tools.to_vec()
                    };
                    body.insert(
                        "tools".into(),
                        Value::Array(
                            tool_specs
                                .iter()
                                .map(minisweagent_core::ToolSpec::to_anthropic_value)
                                .collect(),
                        ),
                    );
                }
            }
        }
        for (key, value) in self.filtered_model_kwargs() {
            body.insert(key, value);
        }
        if let Some(extra) = kwargs.as_object() {
            for (key, value) in extra {
                body.insert(key.clone(), value.clone());
            }
        }
        if stream {
            body.insert("stream".into(), Value::Bool(true));
            if self.config.protocol == ProviderProtocol::OpenAiChat
                && !body.contains_key("stream_options")
            {
                body.insert("stream_options".into(), json!({"include_usage": true}));
            }
        }
        Ok(Value::Object(body))
    }

    fn build_request(&self, body: &Value) -> reqwest::RequestBuilder {
        let mut request = self.client.post(self.endpoint_url()).json(body);
        match self.config.protocol {
            ProviderProtocol::OpenAiChat => {
                if let Some(key) = self.config.api_key.as_deref().filter(|key| !key.is_empty()) {
                    request = request.bearer_auth(key);
                }
            }
            ProviderProtocol::AnthropicMessages => {
                request = request.header("anthropic-version", ANTHROPIC_VERSION);
                if let Some(key) = self.config.api_key.as_deref().filter(|key| !key.is_empty()) {
                    request = request.header("x-api-key", key);
                }
            }
        }
        request
    }

    async fn send(&self, body: Value) -> Result<(HeaderMap, Value)> {
        let response = self
            .build_request(&body)
            .send()
            .await
            .context("provider request failed")?;
        let status = response.status();
        let headers = response.headers().clone();
        let text = response
            .text()
            .await
            .context("failed to read provider response")?;
        if !status.is_success() {
            bail!("provider returned HTTP {status}: {text}");
        }
        let value: Value = serde_json::from_str(&text)
            .with_context(|| format!("provider returned invalid JSON: {text}"))?;
        Ok((headers, value))
    }

    async fn send_stream(
        &self,
        body: Value,
        on_token: &mut dyn crate::model::stream::TokenSink,
    ) -> Result<(HeaderMap, Value)> {
        let mut response = self
            .build_request(&body)
            .send()
            .await
            .context("provider request failed")?;
        let status = response.status();
        let headers = response.headers().clone();
        if !status.is_success() {
            let text = response
                .text()
                .await
                .context("failed to read provider error response")?;
            bail!("provider returned HTTP {status}: {text}");
        }
        if !is_event_stream(&headers) {
            let text = response
                .text()
                .await
                .context("failed to read provider response")?;
            let value: Value = serde_json::from_str(&text)
                .with_context(|| format!("provider returned invalid JSON: {text}"))?;
            return Ok((headers, value));
        }
        let response_value = match self.config.protocol {
            ProviderProtocol::OpenAiChat => {
                let mut accumulator = OpenAiChatAccumulator::default();
                consume_sse(&mut response, |_, data| {
                    if accumulator.consume(data, on_token)? {
                        Ok(true)
                    } else {
                        Ok(false)
                    }
                })
                .await?;
                accumulator.build_response()
            }
            ProviderProtocol::AnthropicMessages => {
                let mut accumulator = AnthropicStreamAccumulator::default();
                consume_sse(&mut response, |event, data| {
                    Ok(accumulator.consume(event, data, on_token)?)
                })
                .await?;
                accumulator.build_response()
            }
        };
        Ok((headers, response_value))
    }

    async fn process_response(
        &self,
        headers: HeaderMap,
        response: Value,
        allow_generic_tools: bool,
    ) -> Result<Message> {
        let cost = self.calculate_cost(&response, &headers).await?;
        self.stats.lock().unwrap().record(cost)?;
        let message_value = self.response_message(&response)?;
        let tool_calls = message_value
            .get("tool_calls")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let calls = parse_tool_calls(&tool_calls).map_err(|error| error.with_cost(cost))?;
        let actions = if !allow_generic_tools || calls.iter().all(|call| call.name == "bash") {
            actions_from_tool_calls(&calls).map_err(|error| error.with_cost(cost))?
        } else {
            Vec::new()
        };
        let mut message = Message::from_value(message_value)?;
        let mut extra = JsonMap::new();
        extra.insert("tool_calls".into(), tool_calls_to_value(&calls));
        extra.insert("actions".into(), actions_to_value(&actions));
        extra.insert("response".into(), response);
        extra.insert("cost".into(), json!(cost));
        extra.insert("timestamp".into(), Self::timestamp());
        message.extra = extra;
        Ok(message)
    }

    async fn calculate_cost(&self, response: &Value, headers: &HeaderMap) -> Result<f64> {
        let result = self.try_calculate_cost(response, headers);
        match result {
            Ok(cost) => Ok(cost),
            Err(error) if self.config.cost_tracking == CostTracking::IgnoreErrors => {
                eprintln!("Warning: cost calculation failed: {error}");
                Ok(0.0)
            }
            Err(error) => Err(error),
        }
    }

    fn try_calculate_cost(&self, response: &Value, headers: &HeaderMap) -> Result<f64> {
        // Some OpenAI-compatible gateways (for example OpenRouter with usage accounting) return
        // the actual cost directly; prefer it when present.
        if let Some(cost) = response
            .pointer("/usage/cost")
            .and_then(Value::as_f64)
            .filter(|cost| *cost > 0.0)
        {
            return Ok(cost);
        }
        if let Some(cost) = self.config.cost_per_call {
            if cost <= 0.0 {
                bail!("Cost must be > 0.0, got {cost}");
            }
            return Ok(cost);
        }
        let pricing = self
            .config
            .pricing
            .as_ref()
            .context("no pricing configured (set model.pricing or model.cost_per_call, or cost_tracking: ignore_errors)")?;
        let usage = response
            .get("usage")
            .and_then(Value::as_object)
            .context("response is missing usage")?;
        let input_tokens = usage
            .get("prompt_tokens")
            .or_else(|| usage.get("input_tokens"))
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        let output_tokens = usage
            .get("completion_tokens")
            .or_else(|| usage.get("output_tokens"))
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        let cache_tokens = usage
            .get("prompt_tokens_details")
            .and_then(|value| value.get("cached_tokens"))
            .or_else(|| usage.get("cache_read_input_tokens"))
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        // Keep the header parameter for symmetry with sextant's response-based accounting; some
        // gateways report the model in a response header, but the body usage is authoritative here.
        let _ = headers;
        let uncached_tokens = (input_tokens - cache_tokens).max(0.0);
        let cost = (uncached_tokens * pricing.input
            + cache_tokens * pricing.cache
            + output_tokens * pricing.output)
            / 1_000_000.0;
        if cost <= 0.0 {
            bail!("Cost must be > 0.0, got {cost}");
        }
        Ok(cost)
    }

    fn timestamp() -> Value {
        json!(
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .map(|duration| duration.as_secs_f64())
                .unwrap_or(0.0)
        )
    }

    fn response_message(&self, response: &Value) -> Result<Value> {
        match self.config.protocol {
            ProviderProtocol::OpenAiChat => openai_message(response),
            ProviderProtocol::AnthropicMessages => anthropic_response_message(response),
        }
    }

    fn response_text(&self, response: &Value) -> String {
        match self.config.protocol {
            ProviderProtocol::OpenAiChat => openai_message(response)
                .ok()
                .and_then(|message| message.get("content").cloned())
                .and_then(|content| content.as_str().map(str::to_string))
                .unwrap_or_default(),
            ProviderProtocol::AnthropicMessages => anthropic_response_text(response),
        }
    }
}

fn api_message(message: &Message) -> Value {
    let mut map = Map::new();
    map.insert("role".into(), Value::String(message.role.clone()));
    map.insert("content".into(), message.content.clone());
    for (key, value) in &message.fields {
        if key != "role" && key != "content" && key != "extra" {
            map.insert(key.clone(), value.clone());
        }
    }
    Value::Object(map)
}

fn openai_message(response: &Value) -> Result<Value> {
    response
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|choices| choices.first())
        .context("response has no choices")?
        .get("message")
        .cloned()
        .context("response choice has no message")
}

fn anthropic_response_message(response: &Value) -> Result<Value> {
    let content = response
        .get("content")
        .and_then(Value::as_array)
        .context("response has no content")?;
    let mut texts = Vec::new();
    let mut tool_calls = Vec::new();
    for block in content {
        match block.get("type").and_then(Value::as_str) {
            Some("text") => {
                if let Some(text) = block.get("text").and_then(Value::as_str) {
                    texts.push(text.to_string());
                }
            }
            Some("tool_use") => {
                let input = block.get("input").cloned().unwrap_or_else(|| json!({}));
                let arguments = serde_json::to_string(&input).unwrap_or_else(|_| "{}".into());
                tool_calls.push(json!({
                    "id": block.get("id").cloned().unwrap_or(Value::Null),
                    "type": "function",
                    "function": {
                        "name": block.get("name").cloned().unwrap_or(Value::Null),
                        "arguments": arguments
                    }
                }));
            }
            _ => {}
        }
    }
    let mut value = json!({"role": "assistant", "content": texts.join("")});
    if !tool_calls.is_empty() {
        value["tool_calls"] = Value::Array(tool_calls);
    }
    Ok(value)
}

fn anthropic_response_text(response: &Value) -> String {
    response
        .get("content")
        .and_then(Value::as_array)
        .map(|blocks| {
            blocks
                .iter()
                .filter(|block| block.get("type").and_then(Value::as_str) == Some("text"))
                .filter_map(|block| block.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join("")
        })
        .unwrap_or_default()
}

fn content_text(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .filter_map(|block| block.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join(""),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn anthropic_messages(messages: &[Message]) -> Result<(Option<String>, Vec<Value>)> {
    let mut system_parts = Vec::new();
    let mut converted = Vec::new();
    let mut pending_tool_results = Vec::new();
    for message in messages {
        match message.role.as_str() {
            "system" => {
                let text = content_text(&message.content);
                if !text.is_empty() {
                    system_parts.push(text);
                }
            }
            "tool" => {
                let tool_use_id = message
                    .fields
                    .get("tool_call_id")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                pending_tool_results.push(json!({
                    "type": "tool_result",
                    "tool_use_id": tool_use_id,
                    "content": content_text(&message.content)
                }));
            }
            "assistant" => {
                if !pending_tool_results.is_empty() {
                    converted.push(json!({
                        "role": "user",
                        "content": std::mem::take(&mut pending_tool_results)
                    }));
                }
                let mut blocks = Vec::new();
                // Anthropic requires prior thinking blocks to be sent back before other blocks.
                if let Some(content) = message
                    .extra
                    .get("response")
                    .and_then(|response| response.get("content"))
                    .and_then(Value::as_array)
                {
                    for block in content {
                        if matches!(
                            block.get("type").and_then(Value::as_str),
                            Some("thinking" | "redacted_thinking")
                        ) {
                            blocks.push(block.clone());
                        }
                    }
                }
                let text = content_text(&message.content);
                if !text.is_empty() {
                    blocks.push(json!({"type": "text", "text": text}));
                }
                if let Some(tool_calls) = message.fields.get("tool_calls").and_then(Value::as_array)
                {
                    for call in tool_calls {
                        let function = call.get("function").cloned().unwrap_or(Value::Null);
                        let arguments = function
                            .get("arguments")
                            .and_then(Value::as_str)
                            .unwrap_or("{}");
                        let input = serde_json::from_str::<Value>(arguments)
                            .ok()
                            .filter(Value::is_object)
                            .unwrap_or_else(|| json!({}));
                        blocks.push(json!({
                            "type": "tool_use",
                            "id": call.get("id").cloned().unwrap_or(Value::Null),
                            "name": function.get("name").cloned().unwrap_or(Value::Null),
                            "input": input
                        }));
                    }
                }
                if blocks.is_empty() {
                    blocks.push(json!({"type": "text", "text": ""}));
                }
                converted.push(json!({"role": "assistant", "content": blocks}));
            }
            _ => {
                if !pending_tool_results.is_empty() {
                    converted.push(json!({
                        "role": "user",
                        "content": std::mem::take(&mut pending_tool_results)
                    }));
                }
                converted.push(json!({
                    "role": "user",
                    "content": message.content.clone()
                }));
            }
        }
    }
    if !pending_tool_results.is_empty() {
        converted.push(json!({
            "role": "user",
            "content": pending_tool_results
        }));
    }
    let system = (!system_parts.is_empty()).then(|| system_parts.join("\n\n"));
    Ok((system, converted))
}

#[async_trait]
impl minisweagent_core::Model for ProviderModel {
    async fn query(&self, messages: &[Message], kwargs: &Value) -> Result<Message> {
        let body = self.request_body(messages, kwargs, false, false)?;
        let (headers, response) = self.send(body).await?;
        self.process_response(headers, response, false).await
    }

    async fn query_with_tools(
        &self,
        messages: &[Message],
        tools: &[minisweagent_core::ToolSpec],
        kwargs: &Value,
    ) -> Result<Message> {
        let body = self.request_body_with_tools(messages, tools, kwargs, false, false)?;
        let (headers, response) = self.send(body).await?;
        self.process_response(headers, response, true).await
    }

    async fn query_stream(
        &self,
        messages: &[Message],
        kwargs: &Value,
        on_token: &mut dyn crate::model::stream::TokenSink,
    ) -> Result<Message> {
        let body = self.request_body(messages, kwargs, false, true)?;
        let (headers, response) = self.send_stream(body, on_token).await?;
        self.process_response(headers, response, false).await
    }

    async fn query_stream_with_tools(
        &self,
        messages: &[Message],
        tools: &[minisweagent_core::ToolSpec],
        kwargs: &Value,
        on_token: &mut dyn crate::model::stream::TokenSink,
    ) -> Result<Message> {
        let body = self.request_body_with_tools(messages, tools, kwargs, false, true)?;
        let (headers, response) = self.send_stream(body, on_token).await?;
        self.process_response(headers, response, true).await
    }

    async fn query_text(&self, messages: &[Message]) -> Result<Message> {
        let body = self.request_body(messages, &json!({}), true, false)?;
        let (headers, response) = self.send(body).await?;
        let cost = self.calculate_cost(&response, &headers).await?;
        self.stats.lock().unwrap().record(cost)?;
        let mut extra = JsonMap::new();
        extra.insert("response".into(), response.clone());
        extra.insert("cost".into(), json!(cost));
        extra.insert("timestamp".into(), Self::timestamp());
        Ok(
            Message::new("assistant", Value::String(self.response_text(&response)))
                .with_extra(extra),
        )
    }

    fn context_window(&self) -> usize {
        self.config.context_window.unwrap_or(DEFAULT_CONTEXT_WINDOW)
    }

    async fn resolve_context_window(&self) -> Result<usize> {
        Ok(self.context_window())
    }

    fn get_template_vars(&self) -> Value {
        self.serialize()["info"]["config"]["model"].clone()
    }

    fn serialize(&self) -> Value {
        let pricing = self.config.pricing.as_ref().map(|pricing| {
            json!({
                "input": pricing.input,
                "output": pricing.output,
                "cache": pricing.cache
            })
        });
        json!({
            "info": {
                "config": {
                    "model": {
                        "model_name": self.config.model_name.clone(),
                        "base_url": self.config.base_url.clone(),
                        "model_kwargs": self.config.model_kwargs.clone(),
                        "context_window": self.config.context_window,
                        "cost_tracking": match self.config.cost_tracking {
                            CostTracking::Default => "default",
                            CostTracking::IgnoreErrors => "ignore_errors",
                        },
                        "protocol": self.config.protocol.as_str(),
                        "pricing": pricing,
                        "cost_per_call": self.config.cost_per_call,
                        "thinking_level": self.config.thinking_level.map(|level| level.as_str())
                    },
                    "model_type": "minisweagent.models.litellm_model.LitellmModel"
                }
            }
        })
    }
}
