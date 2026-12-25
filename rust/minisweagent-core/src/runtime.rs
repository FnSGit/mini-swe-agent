use crate::{
    AgentEvent, CancelToken, ContextInput, ContextPolicy, Environment, EventSink, FormatError,
    Message, Model, RunLimits, RunPhase, StandardLimits, StreamSink, TemplateRenderer, ToolContext,
    ToolError, ToolRegistry, ToolResult,
};
use anyhow::{Context, Result};
use futures_util::future::join_all;
use serde_json::{Map, Value, json};
use std::sync::{Arc, Mutex};
use std::time::Instant;

#[derive(Clone, Debug)]
pub struct RunConfig {
    pub system_template: String,
    pub instance_template: String,
    pub step_limit: u64,
    pub cost_limit: f64,
    pub wall_time_limit_seconds: u64,
    pub max_consecutive_format_errors: u32,
    pub stream: bool,
    pub parallel_tool_calls: bool,
    pub template_vars: Value,
}

impl Default for RunConfig {
    fn default() -> Self {
        Self {
            system_template: String::new(),
            instance_template: String::new(),
            step_limit: 0,
            cost_limit: 3.0,
            wall_time_limit_seconds: 0,
            max_consecutive_format_errors: 3,
            stream: false,
            parallel_tool_calls: false,
            template_vars: Value::Object(Map::new()),
        }
    }
}

pub trait ObservationFormatter: Send + Sync {
    fn format(
        &self,
        message: &Message,
        results: &[ToolResult],
        template_vars: &Value,
    ) -> Vec<Message>;
}

pub struct AgentRuntimeBuilder {
    model: Arc<dyn Model>,
    env: Arc<dyn Environment>,
    tools: Option<ToolRegistry>,
    context: Option<Box<dyn ContextPolicy>>,
    limits: Option<Box<dyn RunLimits>>,
    events: Option<Arc<dyn EventSink>>,
    renderer: Option<Arc<dyn TemplateRenderer>>,
    formatter: Option<Arc<dyn ObservationFormatter>>,
    config: RunConfig,
    cancel: CancelToken,
}

impl AgentRuntimeBuilder {
    pub fn tools(mut self, tools: ToolRegistry) -> Self {
        self.tools = Some(tools);
        self
    }

    pub fn context(mut self, context: Box<dyn ContextPolicy>) -> Self {
        self.context = Some(context);
        self
    }

    pub fn limits(mut self, limits: Box<dyn RunLimits>) -> Self {
        self.limits = Some(limits);
        self
    }

    pub fn events(mut self, events: Arc<dyn EventSink>) -> Self {
        self.events = Some(events);
        self
    }

    pub fn renderer(mut self, renderer: Arc<dyn TemplateRenderer>) -> Self {
        self.renderer = Some(renderer);
        self
    }

    pub fn formatter(mut self, formatter: Arc<dyn ObservationFormatter>) -> Self {
        self.formatter = Some(formatter);
        self
    }

    pub fn config(mut self, config: RunConfig) -> Self {
        self.config = config;
        self
    }

    pub fn cancel(mut self, cancel: CancelToken) -> Self {
        self.cancel = cancel;
        self
    }

    pub fn build(self) -> Result<AgentRuntime> {
        Ok(AgentRuntime {
            model: self.model,
            env: self.env,
            tools: self.tools.context("tools are required")?,
            context: self.context.context("context policy is required")?,
            limits: self.limits.unwrap_or_else(|| {
                Box::new(StandardLimits {
                    step_limit: self.config.step_limit,
                    cost_limit: self.config.cost_limit,
                    wall_time_limit_seconds: self.config.wall_time_limit_seconds,
                })
            }),
            events: self
                .events
                .unwrap_or_else(|| Arc::new(crate::NoopEventSink)),
            renderer: self.renderer.context("template renderer is required")?,
            formatter: self
                .formatter
                .context("observation formatter is required")?,
            config: self.config,
            messages: Vec::new(),
            phase: RunPhase::Running,
            task: String::new(),
            extra_vars: Value::Object(Map::new()),
            extra_template_vars: Value::Object(Map::new()),
            cost: 0.0,
            n_calls: 0,
            n_consecutive_format_errors: 0,
            elapsed_offset: 0.0,
            start_time: Instant::now(),
            stream_sink: None,
            cancel: self.cancel,
        })
    }
}

pub struct AgentRuntime {
    pub model: Arc<dyn Model>,
    pub env: Arc<dyn Environment>,
    pub tools: ToolRegistry,
    pub context: Box<dyn ContextPolicy>,
    pub limits: Box<dyn RunLimits>,
    pub events: Arc<dyn EventSink>,
    pub renderer: Arc<dyn TemplateRenderer>,
    pub formatter: Arc<dyn ObservationFormatter>,
    pub config: RunConfig,
    pub messages: Vec<Message>,
    pub phase: RunPhase,
    pub task: String,
    pub extra_vars: Value,
    pub extra_template_vars: Value,
    pub cost: f64,
    pub n_calls: u64,
    pub n_consecutive_format_errors: u32,
    pub elapsed_offset: f64,
    pub start_time: Instant,
    pub stream_sink: Option<Arc<Mutex<Box<dyn StreamSink>>>>,
    pub cancel: CancelToken,
}

impl AgentRuntime {
    pub fn builder(model: Arc<dyn Model>, env: Arc<dyn Environment>) -> AgentRuntimeBuilder {
        AgentRuntimeBuilder {
            model,
            env,
            tools: None,
            context: None,
            limits: None,
            events: None,
            renderer: None,
            formatter: None,
            config: RunConfig::default(),
            cancel: CancelToken::default(),
        }
    }

    pub fn set_stream_sink(&mut self, sink: Box<dyn StreamSink>) {
        self.stream_sink = Some(Arc::new(Mutex::new(sink)));
    }

    pub fn elapsed_seconds(&self) -> f64 {
        self.elapsed_offset + self.start_time.elapsed().as_secs_f64()
    }

    pub fn get_template_vars(&self, kwargs: &Value) -> Value {
        merge_values(&[
            self.config.template_vars.clone(),
            self.env.get_template_vars(),
            self.model.get_template_vars(),
            json!({
                "n_model_calls": self.n_calls,
                "model_cost": self.cost,
                "elapsed_seconds": self.elapsed_seconds() as u64
            }),
            self.extra_template_vars.clone(),
            kwargs.clone(),
        ])
    }

    pub fn render_template(&self, template: &str, kwargs: &Value) -> Result<String> {
        self.renderer
            .render(template, &self.get_template_vars(kwargs))
    }

    pub fn add_messages(&mut self, messages: Vec<Message>) -> Vec<Message> {
        for message in &messages {
            self.events.on_event(&AgentEvent::MessageAdded {
                message: message.clone(),
            });
        }
        self.messages.extend(messages.iter().cloned());
        if self
            .messages
            .last()
            .is_some_and(|message| message.role == "exit")
        {
            self.phase = RunPhase::Finished;
            let status = self
                .messages
                .last()
                .and_then(Message::exit_status)
                .unwrap_or_default()
                .to_string();
            self.events.on_event(&AgentEvent::RunFinished { status });
        }
        messages
    }

    pub fn start(&mut self, task: &str, extra_vars: Value) -> Result<()> {
        let mut vars = extra_vars.as_object().cloned().unwrap_or_default();
        vars.insert("task".into(), json!(task));
        self.extra_template_vars = Value::Object(vars);
        self.task = task.to_string();
        self.extra_vars = extra_vars;
        self.phase = RunPhase::Running;
        self.elapsed_offset = 0.0;
        self.start_time = Instant::now();
        self.messages.clear();
        self.events
            .on_event(&AgentEvent::RunStarted { task: task.into() });
        let system = self.render_template(&self.config.system_template, &json!({}))?;
        let instance = self.render_template(&self.config.instance_template, &json!({}))?;
        self.add_messages(vec![
            self.model
                .format_message("system", json!(system), Map::new()),
            self.model
                .format_message("user", json!(instance), Map::new()),
        ]);
        Ok(())
    }

    pub async fn run(&mut self, task: &str, extra_vars: Value) -> Result<Value> {
        let _ = self.model.resolve_context_window().await;
        self.start(task, extra_vars)?;
        self.continue_run().await
    }

    pub async fn continue_run(&mut self) -> Result<Value> {
        loop {
            match self.step().await {
                Ok(_) => self.n_consecutive_format_errors = 0,
                Err(error) => self.handle_step_error(error)?,
            }
            if self
                .messages
                .last()
                .is_some_and(|message| message.role == "exit")
            {
                break;
            }
        }
        Ok(self.last_extra())
    }

    pub fn last_extra(&self) -> Value {
        self.messages
            .last()
            .map(|message| Value::Object(message.extra.clone()))
            .unwrap_or_else(|| json!({}))
    }

    pub async fn step(&mut self) -> Result<Vec<Message>> {
        let message = self.query().await?;
        if self
            .messages
            .last()
            .is_some_and(|message| message.role == "exit")
        {
            return Ok(Vec::new());
        }
        self.execute_message_tools(message).await
    }

    pub async fn execute_pending_tools(&mut self) -> Result<Vec<Message>> {
        let Some(message) = self
            .messages
            .iter()
            .rev()
            .find(|message| message.role == "assistant")
            .cloned()
        else {
            return Ok(Vec::new());
        };
        self.execute_message_tools(message).await
    }

    pub async fn query(&mut self) -> Result<Message> {
        if self.cancel.is_cancelled() {
            let message = crate::limits::exit_message("Cancelled", "Cancelled", "");
            self.add_messages(vec![message.clone()]);
            return Ok(message);
        }
        let state = crate::limits::RunState {
            phase: self.phase,
            cost: self.cost,
            n_calls: self.n_calls,
            n_consecutive_format_errors: self.n_consecutive_format_errors,
            elapsed_seconds: self.elapsed_seconds() as u64,
        };
        if let Some(message) = self.limits.check(&state) {
            self.add_messages(vec![message.clone()]);
            return Ok(message);
        }
        let template_vars = self.get_template_vars(&json!({}));
        let input = ContextInput {
            messages: &self.messages,
            context_window: self.model.context_window(),
            template_vars: &template_vars,
        };
        let context_result = self.context.prepare(input, self.model.as_ref()).await?;
        if self.cancel.is_cancelled() {
            let message = crate::limits::exit_message("Cancelled", "Cancelled", "");
            self.add_messages(vec![message.clone()]);
            return Ok(message);
        }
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
        self.events.on_event(&AgentEvent::ModelRequest {
            message_count: context_result.messages.len(),
        });
        if self.cancel.is_cancelled() {
            let message = crate::limits::exit_message("Cancelled", "Cancelled", "");
            self.add_messages(vec![message.clone()]);
            return Ok(message);
        }
        self.n_calls += 1;
        let message = if self.config.stream {
            let sink = self.stream_sink.clone();
            if let Some(sink) = sink.as_ref() {
                sink.lock().unwrap().on_start();
            }
            let result = {
                let mut forward = |token: &str| {
                    if let Some(sink) = sink.as_ref() {
                        sink.lock().unwrap().on_token(token);
                    }
                };
                self.model
                    .query_stream_with_tools(
                        &context_result.messages,
                        &self.tools.specs(),
                        &json!({}),
                        &mut forward,
                    )
                    .await
            };
            if let Some(sink) = sink.as_ref() {
                sink.lock().unwrap().on_end();
            }
            result?
        } else {
            self.model
                .query_with_tools(&context_result.messages, &self.tools.specs(), &json!({}))
                .await?
        };
        self.events.on_event(&AgentEvent::ModelResponse {
            message: message.clone(),
        });
        self.cost += message
            .extra
            .get("cost")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        let tool_calls = message.tool_calls()?;
        self.add_messages(vec![message.clone()]);
        self.phase = if message.role == "exit" {
            RunPhase::Finished
        } else if tool_calls.is_empty() {
            RunPhase::Running
        } else {
            RunPhase::AwaitingTools
        };
        Ok(message)
    }

    pub async fn execute_message_tools(&mut self, message: Message) -> Result<Vec<Message>> {
        let calls = message.tool_calls()?;
        if calls.is_empty() {
            return Ok(Vec::new());
        }
        if self.cancel.is_cancelled() {
            let exit = crate::limits::exit_message("Cancelled", "Cancelled", "");
            let added = self.add_messages(vec![exit]);
            return Ok(added);
        }
        for call in &calls {
            self.tools
                .validate(call)
                .map_err(|error| anyhow::Error::from(FormatError::new(error.to_string())))?;
        }
        let context = ToolContext {
            cancel: self.cancel.clone(),
            ..Default::default()
        };
        let outcomes = if self.config.parallel_tool_calls && calls.len() > 1 {
            let tools = &self.tools;
            let cancel = self.cancel.clone();
            let futures = calls.iter().map(|call| {
                let events = self.events.clone();
                events.on_event(&AgentEvent::ToolCallStarted { call: call.clone() });
                let context = context.clone();
                let cancel = cancel.clone();
                async move {
                    if cancel.is_cancelled() {
                        return Err(ToolError::new("Cancelled"));
                    }
                    tools.execute(call, &context).await
                }
            });
            join_all(futures).await
        } else {
            let mut outcomes = Vec::with_capacity(calls.len());
            for call in &calls {
                self.events
                    .on_event(&AgentEvent::ToolCallStarted { call: call.clone() });
                if self.cancel.is_cancelled() {
                    break;
                }
                let result = self.tools.execute(call, &context).await;
                outcomes.push(result);
            }
            outcomes
        };
        let mut results = Vec::with_capacity(outcomes.len());
        let mut first_error = None;
        for (index, result) in outcomes.into_iter().enumerate() {
            let call = calls[index].clone();
            let result = match result {
                Ok(result) => result,
                Err(error) => {
                    first_error.get_or_insert_with(|| {
                        anyhow::Error::from(FormatError::new(error.to_string()))
                    });
                    continue;
                }
            };
            self.events.on_event(&AgentEvent::ToolResult {
                call: call.clone(),
                result: result.clone(),
            });
            if let Some(submission) = result.submitted.clone() {
                let exit = crate::limits::exit_message("Submitted", &submission, &submission);
                let added = self.add_messages(vec![exit]);
                return Ok(added);
            }
            results.push(result);
        }
        if self.cancel.is_cancelled() {
            let vars = self.get_template_vars(&json!({}));
            let observations = self.formatter.format(&message, &results, &vars);
            self.add_messages(observations);
            let exit = crate::limits::exit_message("Cancelled", "Cancelled", "");
            let added = self.add_messages(vec![exit]);
            return Ok(added);
        }
        if let Some(error) = first_error {
            let vars = self.get_template_vars(&json!({}));
            let observations = self.formatter.format(&message, &results, &vars);
            self.add_messages(observations);
            self.phase = RunPhase::Running;
            return Err(error);
        }
        let vars = self.get_template_vars(&json!({}));
        let observations = self.formatter.format(&message, &results, &vars);
        let added = self.add_messages(observations);
        self.phase = RunPhase::Running;
        Ok(added)
    }

    pub fn handle_step_error(&mut self, error: anyhow::Error) -> Result<()> {
        if let Some(format_error) = error.downcast_ref::<FormatError>() {
            self.n_consecutive_format_errors += 1;
            self.cost += format_error.cost;
            let mut extra = Map::new();
            extra.insert("interrupt_type".into(), json!("FormatError"));
            self.add_messages(vec![
                Message::new("user", json!(format_error.message)).with_extra(extra),
            ]);
            self.phase = RunPhase::Running;
            let limit = self.config.max_consecutive_format_errors;
            if limit > 0 && self.n_consecutive_format_errors >= limit {
                self.add_messages(vec![crate::limits::exit_message(
                    "RepeatedFormatError",
                    "RepeatedFormatError",
                    "",
                )]);
                self.phase = RunPhase::Finished;
            }
            return Ok(());
        }
        let mut extra = Map::new();
        extra.insert("exit_status".into(), json!("Error"));
        extra.insert("submission".into(), json!(""));
        extra.insert("exception_str".into(), json!(error.to_string()));
        self.phase = RunPhase::Finished;
        self.add_messages(vec![
            Message::new("exit", json!(error.to_string())).with_extra(extra),
        ]);
        Err(error)
    }
}

// Kept local to avoid pulling the compatibility config merger into core.
fn merge_values(values: &[Value]) -> Value {
    let mut merged = Value::Object(Map::new());
    for value in values {
        merge_value(&mut merged, value);
    }
    merged
}

fn merge_value(target: &mut Value, value: &Value) {
    match (target, value) {
        (Value::Object(target), Value::Object(source)) => {
            for (key, value) in source {
                merge_value(target.entry(key.clone()).or_insert(Value::Null), value);
            }
        }
        (target, value) => *target = value.clone(),
    }
}
