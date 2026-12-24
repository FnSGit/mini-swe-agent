use crate::config::recursive_merge;
use crate::context::{ContextConfig, ContextInput, ContextManager};
use crate::environment::{Action, Environment, ExecOptions};
use crate::model::{FormatError, Model};
use crate::trajectory::{AGENT_TYPE, JsonMap, Message, write_trajectory};
use anyhow::{Context, Result};
use minijinja::{Environment as JinjaEnvironment, UndefinedBehavior};
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(Clone, Debug)]
pub struct AgentConfig {
    pub system_template: String,
    pub instance_template: String,
    pub step_limit: u64,
    pub cost_limit: f64,
    pub wall_time_limit_seconds: u64,
    pub max_consecutive_format_errors: u32,
    pub output_path: Option<PathBuf>,
    pub context: ContextConfig,
    /// The raw `context` dict from the config, serialized as Python's `AgentConfig` does.
    pub context_value: Value,
    /// Dotted compatibility path of the agent class (`DefaultAgent`, `InteractiveAgent`).
    pub agent_type: String,
    /// Extra agent config fields such as the interactive `mode` and `confirm_exit`.
    pub extra_config: Map<String, Value>,
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            system_template: String::new(),
            instance_template: String::new(),
            step_limit: 0,
            cost_limit: 3.0,
            wall_time_limit_seconds: 0,
            max_consecutive_format_errors: 3,
            output_path: None,
            context: ContextConfig::default(),
            context_value: Value::Object(Map::new()),
            agent_type: AGENT_TYPE.to_string(),
            extra_config: Map::new(),
        }
    }
}

impl AgentConfig {
    pub fn to_value(&self) -> Value {
        let mut map = Map::new();
        map.insert("system_template".into(), json!(self.system_template));
        map.insert("instance_template".into(), json!(self.instance_template));
        map.insert("step_limit".into(), json!(self.step_limit));
        map.insert("cost_limit".into(), json!(self.cost_limit));
        map.insert(
            "wall_time_limit_seconds".into(),
            json!(self.wall_time_limit_seconds),
        );
        map.insert(
            "max_consecutive_format_errors".into(),
            json!(self.max_consecutive_format_errors),
        );
        map.insert(
            "output_path".into(),
            self.output_path
                .as_ref()
                .map_or(Value::Null, |path| json!(path.display().to_string())),
        );
        map.insert("context".into(), self.context_value.clone());
        for (key, value) in &self.extra_config {
            map.insert(key.clone(), value.clone());
        }
        Value::Object(map)
    }
}

pub struct DefaultAgent<M: Model, E: Environment> {
    pub config: AgentConfig,
    pub messages: Vec<Message>,
    pub model: M,
    pub env: E,
    pub cost: f64,
    pub n_calls: u64,
    pub n_consecutive_format_errors: u32,
    pub context: ContextManager,
    pub(crate) extra_template_vars: Value,
    pub(crate) start_time: Instant,
}

impl<M: Model, E: Environment> DefaultAgent<M, E> {
    pub fn new(model: M, env: E, config: AgentConfig) -> Result<Self> {
        let context = ContextManager::new(config.context.clone())?;
        Ok(Self {
            config,
            messages: Vec::new(),
            model,
            env,
            cost: 0.0,
            n_calls: 0,
            n_consecutive_format_errors: 0,
            context,
            extra_template_vars: Value::Object(Map::new()),
            start_time: Instant::now(),
        })
    }

    pub fn get_template_vars(&self, kwargs: &Value) -> Value {
        recursive_merge(&[
            self.config.to_value(),
            self.env.get_template_vars(),
            self.model.get_template_vars(),
            json!({
                "n_model_calls": self.n_calls,
                "model_cost": self.cost,
                "elapsed_seconds": self.start_time.elapsed().as_secs()
            }),
            self.extra_template_vars.clone(),
            kwargs.clone(),
        ])
    }

    pub(crate) fn render_template(&self, template: &str, kwargs: &Value) -> Result<String> {
        let vars = self.get_template_vars(kwargs);
        let mut env = JinjaEnvironment::new();
        env.set_undefined_behavior(UndefinedBehavior::Strict);
        env.add_template_owned("template", template.to_string())
            .context("invalid template")?;
        env.get_template("template")?
            .render(vars)
            .context("template rendering failed")
    }

    pub fn add_messages(&mut self, messages: Vec<Message>) -> Vec<Message> {
        self.messages.extend(messages.iter().cloned());
        messages
    }

    pub(crate) fn exit_message(exit_status: &str, content: &str, submission: &str) -> Message {
        let mut extra = JsonMap::new();
        extra.insert("exit_status".into(), json!(exit_status));
        extra.insert("submission".into(), json!(submission));
        Message::new("exit", json!(content)).with_extra(extra)
    }

    pub(crate) fn handle_step_error(&mut self, error: anyhow::Error) -> Result<()> {
        if let Some(format_error) = error.downcast_ref::<FormatError>() {
            self.n_consecutive_format_errors += 1;
            self.cost += format_error.cost;
            let mut extra = JsonMap::new();
            extra.insert("interrupt_type".into(), json!("FormatError"));
            self.add_messages(vec![
                Message::new("user", json!(format_error.message)).with_extra(extra),
            ]);
            let limit = self.config.max_consecutive_format_errors;
            if limit > 0 && self.n_consecutive_format_errors >= limit {
                self.add_messages(vec![Self::exit_message(
                    "RepeatedFormatError",
                    "RepeatedFormatError",
                    "",
                )]);
            }
            return Ok(());
        }
        self.handle_uncaught_exception(&error);
        self.save(self.config.output_path.as_deref(), json!({}))?;
        Err(error)
    }

    fn handle_uncaught_exception(&mut self, error: &anyhow::Error) -> Vec<Message> {
        let mut extra = JsonMap::new();
        extra.insert("exit_status".into(), json!("Error"));
        extra.insert("submission".into(), json!(""));
        extra.insert("exception_str".into(), json!(error.to_string()));
        self.add_messages(vec![
            Message::new("exit", json!(error.to_string())).with_extra(extra),
        ])
    }

    pub(crate) fn begin_run(&mut self, task: &str, extra_vars: Value) -> Result<()> {
        let mut vars = extra_vars.as_object().cloned().unwrap_or_default();
        vars.insert("task".into(), json!(task));
        self.extra_template_vars = Value::Object(vars);
        self.messages.clear();
        let system = self.render_template(&self.config.system_template, &json!({}))?;
        let instance = self.render_template(&self.config.instance_template, &json!({}))?;
        self.add_messages(vec![
            self.model
                .format_message("system", json!(system), JsonMap::new()),
            self.model
                .format_message("user", json!(instance), JsonMap::new()),
        ]);
        Ok(())
    }

    pub async fn run(&mut self, task: &str, extra_vars: Value) -> Result<Value> {
        let _ = self.model.resolve_context_window().await;
        self.begin_run(task, extra_vars)?;
        loop {
            match self.step().await {
                Ok(_) => self.n_consecutive_format_errors = 0,
                Err(error) => self.handle_step_error(error)?,
            }
            self.save(self.config.output_path.as_deref(), json!({}))?;
            if self.messages.last().is_some_and(|m| m.role == "exit") {
                break;
            }
        }
        Ok(self
            .messages
            .last()
            .map(|message| Value::Object(message.extra.clone()))
            .unwrap_or_else(|| json!({})))
    }

    pub async fn step(&mut self) -> Result<Vec<Message>> {
        let message = self.query().await?;
        self.execute_actions(message).await
    }

    pub(crate) async fn query(&mut self) -> Result<Message> {
        let elapsed = self.start_time.elapsed().as_secs();
        if (self.config.step_limit > 0 && self.n_calls >= self.config.step_limit)
            || (self.config.cost_limit > 0.0 && self.cost >= self.config.cost_limit)
        {
            let message = Self::exit_message("LimitsExceeded", "LimitsExceeded", "");
            self.add_messages(vec![message.clone()]);
            return Ok(message);
        }
        if self.config.wall_time_limit_seconds > 0 && elapsed >= self.config.wall_time_limit_seconds
        {
            let message = Self::exit_message("TimeExceeded", "TimeExceeded", "");
            self.add_messages(vec![message.clone()]);
            return Ok(message);
        }
        self.n_calls += 1;
        let template_vars = self.get_template_vars(&json!({}));
        let context_window = self.model.context_window();
        let input = ContextInput {
            messages: &self.messages,
            context_window,
            template_vars: &template_vars,
        };
        let context_result = self.context.prepare(input, &self.model).await?;
        if let Some(response) = context_result.summary_response {
            self.n_calls += 1;
            self.cost += response
                .extra
                .get("cost")
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
        }
        if let Some(new_message) = context_result.new_message {
            self.add_messages(vec![new_message]);
        }
        let message = self
            .model
            .query(&context_result.messages, &json!({}))
            .await?;
        self.cost += message
            .extra
            .get("cost")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        self.add_messages(vec![message.clone()]);
        Ok(message)
    }

    pub(crate) async fn execute_actions(&mut self, message: Message) -> Result<Vec<Message>> {
        let actions = message
            .extra
            .get("actions")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if actions.is_empty() {
            return Ok(Vec::new());
        }
        let mut outputs = Vec::with_capacity(actions.len());
        for action in actions {
            let action = Action::from_value(&action);
            let output = self.env.execute(&action, &ExecOptions::default()).await;
            if let Some(submission) = output.submitted.clone() {
                let exit = Self::exit_message("Submitted", &submission, &submission);
                self.add_messages(vec![exit.clone()]);
                return Ok(vec![exit]);
            }
            outputs.push(output.to_value());
        }
        let vars = self.get_template_vars(&json!({}));
        let observations = self
            .model
            .format_observation_messages(&message, &outputs, &vars);
        Ok(self.add_messages(observations))
    }

    pub fn serialize(&self, extra: Value) -> Value {
        let last_extra = self
            .messages
            .last()
            .map(|message| &message.extra)
            .cloned()
            .unwrap_or_default();
        let exit_status = last_extra
            .get("exit_status")
            .and_then(Value::as_str)
            .unwrap_or("");
        let submission = last_extra
            .get("submission")
            .and_then(Value::as_str)
            .unwrap_or("");
        let data = json!({
            "info": {
                "model_stats": {
                    "instance_cost": self.cost,
                    "api_calls": self.n_calls
                },
                "config": {
                    "agent": self.config.to_value(),
                    "agent_type": self.config.agent_type
                },
                "mini_version": "3.1.0",
                "exit_status": exit_status,
                "submission": submission
            },
            "messages": self.messages.iter().map(Message::to_value).collect::<Vec<_>>(),
            "trajectory_format": "mini-swe-agent-1.1"
        });
        recursive_merge(&[
            data,
            self.model.serialize(),
            self.env.serialize(),
            self.context.serialize(),
            extra,
        ])
    }

    pub fn save(&self, path: Option<&Path>, extra: Value) -> Result<Value> {
        let data = self.serialize(extra);
        if let Some(path) = path {
            write_trajectory(path, &data)?;
        }
        Ok(data)
    }
}
