use crate::model::actions::{
    DEFAULT_OBSERVATION_TEMPLATE, format_observation_messages as format_observations,
};
use crate::model::{Model, SharedModelStats, shared_stats};
use crate::trajectory::{JsonMap, Message};
use anyhow::{Result, bail};
use async_trait::async_trait;
use serde_json::{Value, json};
use std::sync::Mutex;

#[derive(Clone, Debug)]
pub struct DeterministicModelConfig {
    pub outputs: Vec<Message>,
    pub model_name: String,
    pub cost_per_call: f64,
    pub context_window: usize,
    pub query_text_output: String,
    pub observation_template: String,
    pub multimodal_regex: String,
}

impl Default for DeterministicModelConfig {
    fn default() -> Self {
        Self {
            outputs: Vec::new(),
            model_name: "deterministic".into(),
            cost_per_call: 1.0,
            context_window: 1_000_000,
            query_text_output: "Summary of the work so far.".into(),
            observation_template: DEFAULT_OBSERVATION_TEMPLATE.into(),
            multimodal_regex: String::new(),
        }
    }
}

pub struct DeterministicModel {
    config: DeterministicModelConfig,
    current_index: Mutex<usize>,
    stats: SharedModelStats,
}

impl DeterministicModel {
    pub fn new(config: DeterministicModelConfig) -> Result<Self> {
        Ok(Self {
            config,
            current_index: Mutex::new(0),
            stats: shared_stats(),
        })
    }

    pub fn stats(&self) -> SharedModelStats {
        self.stats.clone()
    }

    pub fn config(&self) -> &DeterministicModelConfig {
        &self.config
    }
}

#[async_trait]
impl Model for DeterministicModel {
    async fn query(&self, _messages: &[Message], _kwargs: &Value) -> Result<Message> {
        let index = {
            let mut current = self.current_index.lock().unwrap();
            let index = *current;
            *current += 1;
            index
        };
        let output =
            self.config.outputs.get(index).cloned().ok_or_else(|| {
                anyhow::anyhow!("deterministic model exhausted at output {index}")
            })?;
        self.stats
            .lock()
            .unwrap()
            .record(self.config.cost_per_call)?;
        Ok(output)
    }

    async fn query_stream(
        &self,
        messages: &[Message],
        kwargs: &Value,
        on_token: &mut dyn crate::model::stream::TokenSink,
    ) -> Result<Message> {
        let message = self.query(messages, kwargs).await?;
        if let Some(text) = message.content.as_str() {
            for character in text.chars() {
                on_token.on_token(&character.to_string());
            }
        }
        Ok(message)
    }

    async fn query_text(&self, _messages: &[Message]) -> Result<Message> {
        self.stats
            .lock()
            .unwrap()
            .record(self.config.cost_per_call)?;
        let mut extra = JsonMap::new();
        extra.insert("cost".into(), json!(self.config.cost_per_call));
        Ok(Message::new("assistant", json!(self.config.query_text_output)).with_extra(extra))
    }

    fn format_observation_messages(
        &self,
        message: &Message,
        outputs: &[Value],
        template_vars: &Value,
    ) -> Vec<Message> {
        format_observations(
            message,
            outputs,
            &self.config.observation_template,
            template_vars,
        )
    }

    fn context_window(&self) -> usize {
        self.config.context_window
    }

    fn get_template_vars(&self) -> Value {
        self.serialize()["info"]["config"]["model"].clone()
    }

    fn serialize(&self) -> Value {
        json!({
            "info": {
                "config": {
                    "model": {
                        "outputs": self.config.outputs.iter().map(Message::to_value).collect::<Vec<_>>(),
                        "model_name": self.config.model_name,
                        "cost_per_call": self.config.cost_per_call,
                        "observation_template": self.config.observation_template,
                        "multimodal_regex": self.config.multimodal_regex,
                        "query_text_output": self.config.query_text_output,
                        "context_window": self.config.context_window
                    },
                    "model_type": "minisweagent.models.test_models.DeterministicModel"
                }
            }
        })
    }
}

#[allow(dead_code)]
fn ensure_nonempty_outputs(outputs: &[Message]) -> Result<()> {
    if outputs.is_empty() {
        bail!("deterministic model requires at least one output");
    }
    Ok(())
}
