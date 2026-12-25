use crate::model::SharedModelStats;
use crate::model::actions::{
    actions_from_tool_calls, actions_to_value, bash_tool_spec, parse_tool_calls,
    tool_calls_to_value,
};
use crate::model::stream::{
    OpenAiChatAccumulator, ResponsesStreamAccumulator, consume_sse, is_event_stream,
};
use crate::trajectory::{JsonMap, Message};
use anyhow::{Context, Result, bail};
use async_trait::async_trait;
use reqwest::header::HeaderMap;
use serde_json::{Map, Value, json};
use std::sync::Mutex;
use std::time::SystemTime;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CostTracking {
    Default,
    IgnoreErrors,
}

#[derive(Clone, Debug)]
pub struct SextantModelConfig {
    pub base_url: String,
    pub model_name: String,
    pub model_kwargs: Value,
    pub context_window: Option<usize>,
    pub cost_tracking: CostTracking,
    pub admin_token: Option<String>,
    pub model_kind: crate::model::ModelKind,
    pub thinking_level: Option<crate::model::ThinkingLevel>,
}

impl Default for SextantModelConfig {
    fn default() -> Self {
        Self {
            base_url: "http://127.0.0.1:24080".into(),
            model_name: String::new(),
            model_kwargs: Value::Object(Map::new()),
            context_window: None,
            cost_tracking: CostTracking::Default,
            admin_token: None,
            model_kind: crate::model::ModelKind::Chat,
            thinking_level: None,
        }
    }
}

fn response_to_message(response: &Value) -> Message {
    let mut texts = Vec::new();
    let mut tool_calls = Vec::new();
    if let Some(output) = response.get("output").and_then(Value::as_array) {
        for item in output {
            match item.get("type").and_then(Value::as_str) {
                Some("message") => {
                    if let Some(parts) = item.get("content").and_then(Value::as_array) {
                        for part in parts {
                            if let Some(text) = part.get("text").and_then(Value::as_str) {
                                texts.push(text.to_string());
                            }
                        }
                    }
                }
                Some("function_call") => {
                    tool_calls.push(json!({
                        "id": item.get("call_id").cloned().unwrap_or(Value::Null),
                        "type": "function",
                        "function": {
                            "name": item.get("name").cloned().unwrap_or(Value::Null),
                            "arguments": item.get("arguments").cloned().unwrap_or(Value::Null)
                        }
                    }));
                }
                _ => {}
            }
        }
    }
    let mut value = json!({"role": "assistant", "content": texts.join("")});
    if !tool_calls.is_empty() {
        value["tool_calls"] = Value::Array(tool_calls);
    }
    Message::from_value(value).unwrap_or_else(|_| Message::new("assistant", json!("")))
}

pub struct SextantModel {
    config: SextantModelConfig,
    client: reqwest::Client,
    stats: SharedModelStats,
    resolved_context_window: Mutex<Option<usize>>,
}

impl SextantModel {
    pub fn new(config: SextantModelConfig, stats: SharedModelStats) -> Result<Self> {
        let client = reqwest::Client::builder()
            .build()
            .context("failed to build HTTP client")?;
        Ok(Self {
            config,
            client,
            stats,
            resolved_context_window: Mutex::new(None),
        })
    }

    pub fn stats(&self) -> SharedModelStats {
        self.stats.clone()
    }

    pub fn config(&self) -> &SextantModelConfig {
        &self.config
    }

    pub fn set_model_kind_for_test(&mut self, kind: crate::model::ModelKind) {
        self.config.model_kind = kind;
    }

    pub fn set_thinking_level_for_test(&mut self, level: Option<crate::model::ThinkingLevel>) {
        self.config.thinking_level = level;
    }

    fn url(&self, path: &str) -> String {
        format!(
            "{}/{}",
            self.config.base_url.trim_end_matches('/'),
            path.trim_start_matches('/')
        )
    }

    fn request_body(
        &self,
        messages: &[Message],
        kwargs: &Value,
        text_only: bool,
        stream: bool,
    ) -> Value {
        self.request_body_with_tools(messages, &[], kwargs, text_only, stream)
    }

    fn request_body_with_tools(
        &self,
        messages: &[Message],
        tools: &[minisweagent_core::ToolSpec],
        kwargs: &Value,
        text_only: bool,
        stream: bool,
    ) -> Value {
        let mut body = Map::new();
        body.insert(
            "model".into(),
            Value::String(self.config.model_name.clone()),
        );
        let is_responses = self.config.model_kind == crate::model::ModelKind::Responses;
        let key = if is_responses { "input" } else { "messages" };
        body.insert(
            key.into(),
            Value::Array(messages.iter().map(Message::to_value).collect()),
        );
        if self.config.model_kind != crate::model::ModelKind::Textbased {
            let tool_specs = if tools.is_empty() {
                vec![bash_tool_spec()]
            } else {
                tools.to_vec()
            };
            let tools = tool_specs
                .iter()
                .map(|tool| {
                    if is_responses {
                        tool.to_responses_value()
                    } else {
                        tool.to_openai_value()
                    }
                })
                .collect::<Vec<_>>();
            body.insert("tools".into(), Value::Array(tools));
        }
        if let Some(level) = self.config.thinking_level
            && let Some(effort) = level.sextant_effort()
        {
            if is_responses {
                body.insert("reasoning".into(), json!({"effort": effort}));
            } else {
                body.insert("reasoning_effort".into(), json!(effort));
            }
        }
        if let Some(extra) = self.config.model_kwargs.as_object() {
            for (key, value) in extra {
                body.insert(key.clone(), value.clone());
            }
        }
        if let Some(extra) = kwargs.as_object() {
            for (key, value) in extra {
                body.insert(key.clone(), value.clone());
            }
        }
        if text_only {
            body.insert("tool_choice".into(), Value::String("none".into()));
        }
        if stream {
            body.insert("stream".into(), Value::Bool(true));
            if self.config.model_kind != crate::model::ModelKind::Responses
                && !body.contains_key("stream_options")
            {
                body.insert("stream_options".into(), json!({"include_usage": true}));
            }
        }
        Value::Object(body)
    }

    async fn send(&self, path: &str, body: Value) -> Result<(HeaderMap, Value)> {
        let response = self
            .client
            .post(self.url(path))
            .json(&body)
            .send()
            .await
            .context("sextant request failed")?;
        let status = response.status();
        let headers = response.headers().clone();
        let text = response
            .text()
            .await
            .context("failed to read sextant response")?;
        if !status.is_success() {
            bail!("sextant returned HTTP {status}: {text}");
        }
        let value: Value = serde_json::from_str(&text)
            .with_context(|| format!("sextant returned invalid JSON: {text}"))?;
        Ok((headers, value))
    }

    async fn send_stream(
        &self,
        path: &str,
        body: Value,
        on_token: &mut dyn crate::model::stream::TokenSink,
    ) -> Result<(HeaderMap, Value)> {
        let mut response = self
            .client
            .post(self.url(path))
            .json(&body)
            .send()
            .await
            .context("sextant request failed")?;
        let status = response.status();
        let headers = response.headers().clone();
        if !status.is_success() {
            let text = response
                .text()
                .await
                .context("failed to read sextant error response")?;
            bail!("sextant returned HTTP {status}: {text}");
        }
        if !is_event_stream(&headers) {
            let text = response
                .text()
                .await
                .context("failed to read sextant response")?;
            let value: Value = serde_json::from_str(&text)
                .with_context(|| format!("sextant returned invalid JSON: {text}"))?;
            return Ok((headers, value));
        }
        let response_value = if self.config.model_kind == crate::model::ModelKind::Responses {
            let mut accumulator = ResponsesStreamAccumulator::default();
            consume_sse(&mut response, |_, data| {
                Ok(accumulator.consume(data, on_token)?)
            })
            .await?;
            accumulator.build_response()
        } else {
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
        let message_value = if self.config.model_kind == crate::model::ModelKind::Responses {
            response_to_message(&response).to_value()
        } else {
            response
                .get("choices")
                .and_then(Value::as_array)
                .and_then(|choices| choices.first())
                .context("response has no choices")?
                .get("message")
                .cloned()
                .context("response choice has no message")?
        };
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
        extra.insert(
            "timestamp".into(),
            json!(
                SystemTime::now()
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .map(|d| d.as_secs_f64())
                    .unwrap_or(0.0)
            ),
        );
        message.extra = extra;
        Ok(message)
    }

    async fn calculate_cost(&self, response: &Value, headers: &HeaderMap) -> Result<f64> {
        let result = self.try_calculate_cost(response, headers).await;
        match result {
            Ok(cost) => Ok(cost),
            Err(error) if self.config.cost_tracking == CostTracking::IgnoreErrors => {
                eprintln!("Warning: cost calculation failed: {error}");
                Ok(0.0)
            }
            Err(error) => Err(error),
        }
    }

    async fn try_calculate_cost(&self, response: &Value, headers: &HeaderMap) -> Result<f64> {
        let provider = headers
            .get("x-sextant-provider")
            .and_then(|v| v.to_str().ok())
            .context("missing x-sextant-provider response header")?;
        let model = headers
            .get("x-sextant-model")
            .and_then(|v| v.to_str().ok())
            .context("missing x-sextant-model response header")?;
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
            .and_then(|v| v.get("cached_tokens"))
            .or_else(|| usage.get("cache_read_input_tokens"))
            .and_then(Value::as_f64)
            .unwrap_or(0.0);

        let mut request = self.client.get(self.url("/admin/api/model-prices"));
        if let Some(token) = &self.config.admin_token {
            request = request.bearer_auth(token);
        }
        let response = request
            .send()
            .await
            .context("failed to fetch model prices")?;
        let status = response.status();
        let text = response.text().await?;
        if !status.is_success() {
            bail!("model-prices returned HTTP {status}: {text}");
        }
        let prices: Value =
            serde_json::from_str(&text).context("model-prices returned invalid JSON")?;
        let row = prices
            .get("prices")
            .and_then(Value::as_array)
            .and_then(|rows| {
                rows.iter().find(|row| {
                    row.get("provider").and_then(Value::as_str) == Some(provider)
                        && row.get("model").and_then(Value::as_str) == Some(model)
                })
            })
            .context(format!("no price for {provider}/{model}"))?;
        let currency = row.get("currency").and_then(Value::as_str).unwrap_or("USD");
        if !currency.eq_ignore_ascii_case("USD") {
            bail!("unsupported price currency {currency} for {provider}/{model}");
        }
        let input = row
            .get("input")
            .and_then(Value::as_f64)
            .context("missing input price")?;
        let cache = row.get("cache").and_then(Value::as_f64).unwrap_or(0.0);
        let output = row
            .get("output")
            .and_then(Value::as_f64)
            .context("missing output price")?;
        let uncached_tokens = (input_tokens - cache_tokens).max(0.0);
        let cost =
            (uncached_tokens * input + cache_tokens * cache + output_tokens * output) / 1_000_000.0;
        if cost <= 0.0 {
            bail!("Cost must be > 0.0, got {cost}");
        }
        Ok(cost)
    }
}

#[async_trait]
impl minisweagent_core::Model for SextantModel {
    async fn query(&self, messages: &[Message], kwargs: &Value) -> Result<Message> {
        let body = self.request_body(messages, kwargs, false, false);
        let path = if self.config.model_kind == crate::model::ModelKind::Responses {
            "/v1/responses"
        } else {
            "/v1/chat/completions"
        };
        let (headers, response) = self.send(path, body).await?;
        self.process_response(headers, response, false).await
    }

    async fn query_with_tools(
        &self,
        messages: &[Message],
        tools: &[minisweagent_core::ToolSpec],
        kwargs: &Value,
    ) -> Result<Message> {
        let body = self.request_body_with_tools(messages, tools, kwargs, false, false);
        let path = if self.config.model_kind == crate::model::ModelKind::Responses {
            "/v1/responses"
        } else {
            "/v1/chat/completions"
        };
        let (headers, response) = self.send(path, body).await?;
        self.process_response(headers, response, true).await
    }

    async fn query_stream(
        &self,
        messages: &[Message],
        kwargs: &Value,
        on_token: &mut dyn crate::model::stream::TokenSink,
    ) -> Result<Message> {
        let body = self.request_body(messages, kwargs, false, true);
        let path = if self.config.model_kind == crate::model::ModelKind::Responses {
            "/v1/responses"
        } else {
            "/v1/chat/completions"
        };
        let (headers, response) = self.send_stream(path, body, on_token).await?;
        self.process_response(headers, response, false).await
    }

    async fn query_stream_with_tools(
        &self,
        messages: &[Message],
        tools: &[minisweagent_core::ToolSpec],
        kwargs: &Value,
        on_token: &mut dyn crate::model::stream::TokenSink,
    ) -> Result<Message> {
        let body = self.request_body_with_tools(messages, tools, kwargs, false, true);
        let path = if self.config.model_kind == crate::model::ModelKind::Responses {
            "/v1/responses"
        } else {
            "/v1/chat/completions"
        };
        let (headers, response) = self.send_stream(path, body, on_token).await?;
        self.process_response(headers, response, true).await
    }

    async fn query_text(&self, messages: &[Message]) -> Result<Message> {
        let body = self.request_body(messages, &json!({}), true, false);
        let path = if self.config.model_kind == crate::model::ModelKind::Responses {
            "/v1/responses"
        } else {
            "/v1/chat/completions"
        };
        let (headers, response) = self.send(path, body).await?;
        let cost = self.calculate_cost(&response, &headers).await?;
        self.stats.lock().unwrap().record(cost)?;
        let content = if self.config.model_kind == crate::model::ModelKind::Responses {
            response_to_message(&response).content
        } else {
            response
                .get("choices")
                .and_then(Value::as_array)
                .and_then(|choices| choices.first())
                .and_then(|choice| choice.get("message"))
                .and_then(|message| message.get("content"))
                .cloned()
                .unwrap_or_else(|| json!(""))
        };
        let mut extra = JsonMap::new();
        extra.insert("response".into(), response);
        extra.insert("cost".into(), json!(cost));
        extra.insert(
            "timestamp".into(),
            json!(
                SystemTime::now()
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .map(|d| d.as_secs_f64())
                    .unwrap_or(0.0)
            ),
        );
        Ok(Message::new("assistant", content).with_extra(extra))
    }

    fn context_window(&self) -> usize {
        self.config
            .context_window
            .or_else(|| *self.resolved_context_window.lock().unwrap())
            .unwrap_or(1_000_000)
    }

    async fn resolve_context_window(&self) -> Result<usize> {
        if let Some(window) = self.config.context_window {
            return Ok(window);
        }
        let response = self
            .client
            .get(self.url("/v1/models"))
            .send()
            .await
            .context("failed to fetch sextant models")?;
        let status = response.status();
        let text = response.text().await?;
        if !status.is_success() {
            bail!("sextant /v1/models returned HTTP {status}: {text}");
        }
        let value: Value = serde_json::from_str(&text).context("invalid /v1/models JSON")?;
        let model = value
            .get("data")
            .and_then(Value::as_array)
            .and_then(|rows| {
                rows.iter().find(|row| {
                    row.get("id").and_then(Value::as_str) == Some(self.config.model_name.as_str())
                        || row.get("tier").and_then(Value::as_str)
                            == Some(self.config.model_name.as_str())
                })
            })
            .with_context(|| format!("model {} not found in /v1/models", self.config.model_name))?;
        let window = model
            .get("context_window")
            .and_then(Value::as_u64)
            .context("model is missing context_window")?;
        *self.resolved_context_window.lock().unwrap() = Some(window as usize);
        Ok(window as usize)
    }

    fn get_template_vars(&self) -> Value {
        self.serialize()["info"]["config"]["model"].clone()
    }

    fn serialize(&self) -> Value {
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
                        "thinking_level": self.config.thinking_level.map(|level| level.as_str())
                    },
                    "model_type": "minisweagent.models.sextant.SextantModel"
                }
            }
        })
    }
}
