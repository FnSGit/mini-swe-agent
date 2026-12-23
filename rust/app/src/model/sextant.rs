use crate::model::actions::{
    actions_to_value, bash_tool, format_observation_messages, parse_toolcall_actions,
};
use crate::model::{Model, SharedModelStats};
use crate::trajectory::{JsonMap, Message};
use anyhow::{Context, Result, bail};
use async_trait::async_trait;
use reqwest::header::HeaderMap;
use serde_json::{Map, Value, json};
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
        }
    }
}

pub struct SextantModel {
    config: SextantModelConfig,
    client: reqwest::Client,
    stats: SharedModelStats,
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
        })
    }

    pub fn stats(&self) -> SharedModelStats {
        self.stats.clone()
    }

    pub fn config(&self) -> &SextantModelConfig {
        &self.config
    }

    fn url(&self, path: &str) -> String {
        format!(
            "{}/{}",
            self.config.base_url.trim_end_matches('/'),
            path.trim_start_matches('/')
        )
    }

    fn request_body(&self, messages: &[Message], kwargs: &Value, text_only: bool) -> Value {
        let mut body = Map::new();
        body.insert(
            "model".into(),
            Value::String(self.config.model_name.clone()),
        );
        body.insert(
            "messages".into(),
            Value::Array(messages.iter().map(Message::to_value).collect()),
        );
        if self.config.model_kind != crate::model::ModelKind::Textbased {
            body.insert("tools".into(), Value::Array(vec![bash_tool()]));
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
        Value::Object(body)
    }

    async fn send(&self, body: Value) -> Result<(HeaderMap, Value)> {
        let response = self
            .client
            .post(self.url("/v1/chat/completions"))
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
        let cost =
            (input_tokens * input + cache_tokens * cache + output_tokens * output) / 1_000_000.0;
        if cost <= 0.0 {
            bail!("Cost must be > 0.0, got {cost}");
        }
        Ok(cost)
    }
}

#[async_trait]
impl Model for SextantModel {
    async fn query(&self, messages: &[Message], kwargs: &Value) -> Result<Message> {
        let body = self.request_body(messages, kwargs, false);
        let (headers, response) = self.send(body).await?;
        let cost = self.calculate_cost(&response, &headers).await?;
        {
            let mut stats = self.stats.lock().unwrap();
            stats.record(cost);
        }
        let choice = response
            .get("choices")
            .and_then(Value::as_array)
            .and_then(|choices| choices.first())
            .context("response has no choices")?;
        let message_value = choice
            .get("message")
            .cloned()
            .context("response choice has no message")?;
        let tool_calls = message_value
            .get("tool_calls")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let actions = parse_toolcall_actions(&tool_calls)?;
        let mut message = Message::from_value(message_value)?;
        let mut extra = JsonMap::new();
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

    async fn query_text(&self, messages: &[Message]) -> Result<Message> {
        let body = self.request_body(messages, &json!({}), true);
        let (headers, response) = self.send(body).await?;
        let cost = self.calculate_cost(&response, &headers).await?;
        {
            let mut stats = self.stats.lock().unwrap();
            stats.record(cost);
        }
        let content = response
            .get("choices")
            .and_then(Value::as_array)
            .and_then(|choices| choices.first())
            .and_then(|choice| choice.get("message"))
            .and_then(|message| message.get("content"))
            .cloned()
            .unwrap_or_else(|| json!(""));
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

    fn format_observation_messages(
        &self,
        message: &Message,
        outputs: &[Value],
        template_vars: &Value,
    ) -> Vec<Message> {
        let template = self
            .config
            .model_kwargs
            .get("observation_template")
            .and_then(Value::as_str)
            .unwrap_or(crate::model::actions::DEFAULT_OBSERVATION_TEMPLATE);
        format_observation_messages(message, outputs, template, template_vars)
    }

    fn context_window(&self) -> usize {
        self.config.context_window.unwrap_or(1_000_000)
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
                        }
                    },
                    "model_type": "minisweagent.models.sextant.SextantModel"
                }
            }
        })
    }
}
