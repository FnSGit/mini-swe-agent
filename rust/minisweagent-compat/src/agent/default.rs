use crate::agent::session::{SessionPhase, SessionState};
use crate::config::recursive_merge;
use crate::context::{ContextConfig, ContextManager};
use crate::environment::Environment;
use crate::model::{LegacyModelAdapter, Model, actions::bash_tool};
use crate::trajectory::{AGENT_TYPE, Message, write_trajectory};
use anyhow::{Context, Result};
use minijinja::{Environment as JinjaEnvironment, UndefinedBehavior};
use minisweagent_core::{
    Action, AgentRuntime, CancelToken, Environment as CoreEnvironment, ExecOptions, NoopEventSink,
    ObservationFormatter, RunConfig, StandardLimits, TemplateRenderer, Tool, ToolCall, ToolContext,
    ToolError, ToolRegistry, ToolResult, ToolSpec,
};
use serde_json::{Map, Value, json};
use std::marker::PhantomData;
use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

pub use minisweagent_core::StreamSink;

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
    pub session_path: Option<PathBuf>,
    pub stream: bool,
    pub parallel_tool_calls: bool,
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
            session_path: None,
            stream: false,
            parallel_tool_calls: false,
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
        if self.stream {
            map.insert("stream".into(), json!(true));
        }
        if self.parallel_tool_calls {
            map.insert("parallel_tool_calls".into(), json!(true));
        }
        if let Some(path) = &self.session_path {
            map.insert("session_path".into(), json!(path.display().to_string()));
        }
        Value::Object(map)
    }
}

pub struct BashTool {
    env: Arc<dyn CoreEnvironment>,
}

impl BashTool {
    pub fn new(env: Arc<dyn CoreEnvironment>) -> Self {
        Self { env }
    }
}

#[async_trait::async_trait]
impl Tool for BashTool {
    fn spec(&self) -> ToolSpec {
        let tool = bash_tool();
        let function = &tool["function"];
        ToolSpec {
            name: function["name"].as_str().unwrap_or("bash").into(),
            description: function["description"].as_str().unwrap_or_default().into(),
            input_schema: function["parameters"].clone(),
        }
    }

    async fn execute(
        &self,
        call: &ToolCall,
        ctx: &ToolContext,
    ) -> std::result::Result<ToolResult, ToolError> {
        let command = call
            .arguments
            .get("command")
            .and_then(Value::as_str)
            .ok_or_else(|| ToolError::new("Missing 'command' argument in bash tool call."))?;
        ctx.cancel
            .check()
            .map_err(|error| ToolError::new(error.to_string()))?;
        let output = self
            .env
            .execute(
                &Action::new(command),
                &ExecOptions {
                    cwd: ctx.cwd.clone(),
                    timeout: ctx.timeout,
                    env: ctx.env.clone(),
                },
            )
            .await;
        Ok(ToolResult {
            output: output.output,
            returncode: output.returncode,
            exception_info: output.exception_info,
            submitted: output.submitted,
            metadata: output.extra,
        })
    }
}

pub struct JinjaTemplateRenderer;

impl TemplateRenderer for JinjaTemplateRenderer {
    fn render(&self, template: &str, vars: &Value) -> Result<String> {
        let mut env = JinjaEnvironment::new();
        env.set_undefined_behavior(UndefinedBehavior::Strict);
        env.add_template_owned("template", template.to_string())
            .context("invalid template")?;
        env.get_template("template")?
            .render(vars)
            .context("template rendering failed")
    }
}

pub struct LegacyObservationFormatter<M> {
    model: Arc<M>,
}

impl<M> LegacyObservationFormatter<M> {
    pub fn new(model: Arc<M>) -> Self {
        Self { model }
    }
}

impl<M: Model> ObservationFormatter for LegacyObservationFormatter<M> {
    fn format(
        &self,
        message: &Message,
        results: &[ToolResult],
        template_vars: &Value,
    ) -> Vec<Message> {
        let outputs = results.iter().map(ToolResult::to_value).collect::<Vec<_>>();
        self.model
            .format_observation_messages(message, &outputs, template_vars)
    }
}

/// Compatibility wrapper around the core runtime.
pub struct DefaultAgent<M: Model + 'static, E: Environment + 'static> {
    pub config: AgentConfig,
    pub runtime: AgentRuntime,
    pub session_id: String,
    marker: PhantomData<(M, E)>,
}

impl<M: Model + 'static, E: Environment + 'static> Deref for DefaultAgent<M, E> {
    type Target = AgentRuntime;

    fn deref(&self) -> &Self::Target {
        &self.runtime
    }
}

impl<M: Model + 'static, E: Environment + 'static> DerefMut for DefaultAgent<M, E> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.runtime
    }
}

impl<M: Model + 'static, E: Environment + 'static> DefaultAgent<M, E> {
    pub fn new(model: M, env: E, config: AgentConfig) -> Result<Self> {
        let context = ContextManager::new(config.context.clone())?;
        let model = Arc::new(model);
        let env = Arc::new(env) as Arc<dyn CoreEnvironment>;
        let mut tools = ToolRegistry::new();
        tools.register(BashTool::new(env.clone()));
        let run_config = RunConfig {
            system_template: config.system_template.clone(),
            instance_template: config.instance_template.clone(),
            step_limit: config.step_limit,
            cost_limit: config.cost_limit,
            wall_time_limit_seconds: config.wall_time_limit_seconds,
            max_consecutive_format_errors: config.max_consecutive_format_errors,
            stream: config.stream,
            parallel_tool_calls: config.parallel_tool_calls,
            template_vars: config.to_value(),
        };
        let runtime_model: Arc<dyn minisweagent_core::Model> =
            Arc::new(LegacyModelAdapter::new(model.clone()));
        let runtime = AgentRuntime::builder(runtime_model, env)
            .tools(tools)
            .context(Box::new(context))
            .limits(Box::new(StandardLimits {
                step_limit: config.step_limit,
                cost_limit: config.cost_limit,
                wall_time_limit_seconds: config.wall_time_limit_seconds,
            }))
            .events(Arc::new(NoopEventSink))
            .renderer(Arc::new(JinjaTemplateRenderer))
            .formatter(Arc::new(LegacyObservationFormatter::new(model)))
            .config(run_config)
            .cancel(CancelToken::default())
            .build()?;
        Ok(Self {
            config,
            runtime,
            session_id: uuid::Uuid::new_v4().to_string(),
            marker: PhantomData,
        })
    }

    pub fn set_stream_sink(&mut self, sink: Box<dyn StreamSink>) {
        self.runtime.set_stream_sink(sink);
    }

    pub fn get_template_vars(&self, kwargs: &Value) -> Value {
        self.runtime.get_template_vars(kwargs)
    }

    pub fn add_messages(&mut self, messages: Vec<Message>) -> Vec<Message> {
        self.runtime.add_messages(messages)
    }

    pub fn start(&mut self, task: &str, extra_vars: Value) -> Result<()> {
        self.runtime.start(task, extra_vars)?;
        self.save_session(self.config.session_path.as_deref())
    }

    pub async fn run(&mut self, task: &str, extra_vars: Value) -> Result<Value> {
        let _ = self.model.resolve_context_window().await;
        self.start(task, extra_vars)?;
        self.run_loop().await
    }

    async fn run_loop(&mut self) -> Result<Value> {
        loop {
            match self.step().await {
                Ok(_) => self.n_consecutive_format_errors = 0,
                Err(error) => self.handle_step_error(error)?,
            }
            self.save(self.config.output_path.as_deref(), json!({}))?;
            if self
                .messages
                .last()
                .is_some_and(|message| message.role == "exit")
            {
                self.phase = SessionPhase::Finished;
                self.save(self.config.output_path.as_deref(), json!({}))?;
                break;
            }
        }
        Ok(self.last_extra())
    }

    pub async fn resume(&mut self, path: &Path) -> Result<Value> {
        self.load_session(path)?;
        let _ = self.model.resolve_context_window().await;
        if self.phase == SessionPhase::Finished {
            return Ok(self.last_extra());
        }
        if self.phase == SessionPhase::AwaitingTools {
            match self.execute_pending_tools().await {
                Ok(_) => {}
                Err(error) => self.handle_step_error(error)?,
            }
            self.save(self.config.output_path.as_deref(), json!({}))?;
            if self
                .messages
                .last()
                .is_some_and(|message| message.role == "exit")
            {
                self.phase = SessionPhase::Finished;
                self.save(self.config.output_path.as_deref(), json!({}))?;
                return Ok(self.last_extra());
            }
        }
        self.run_loop().await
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
        self.execute_actions(message).await
    }

    pub(crate) async fn query(&mut self) -> Result<Message> {
        let message = self.runtime.query().await?;
        self.save_session(self.config.session_path.as_deref())?;
        Ok(message)
    }

    pub(crate) async fn execute_actions(&mut self, message: Message) -> Result<Vec<Message>> {
        let added = self.runtime.execute_message_tools(message).await?;
        self.save_session(self.config.session_path.as_deref())?;
        Ok(added)
    }

    pub(crate) async fn execute_pending_tools(&mut self) -> Result<Vec<Message>> {
        let added = self.runtime.execute_pending_tools().await?;
        self.save_session(self.config.session_path.as_deref())?;
        Ok(added)
    }

    pub(crate) fn handle_step_error(&mut self, error: anyhow::Error) -> Result<()> {
        let result = self.runtime.handle_step_error(error);
        if result.is_err() {
            self.save(self.config.output_path.as_deref(), json!({}))?;
        }
        result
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

    pub fn session_state(&self) -> SessionState {
        let mut state = SessionState::new(self.task.clone(), self.extra_vars.clone());
        state.id = self.session_id.clone();
        state.phase = self.phase;
        state.messages = self.messages.iter().map(Message::to_value).collect();
        state.cost = self.cost;
        state.n_calls = self.n_calls;
        state.n_consecutive_format_errors = self.n_consecutive_format_errors;
        state.elapsed_seconds = self.elapsed_seconds();
        state.output_path = self
            .config
            .output_path
            .as_ref()
            .map(|path| path.display().to_string());
        state
    }

    pub fn save_session(&self, path: Option<&Path>) -> Result<()> {
        let Some(path) = path else {
            return Ok(());
        };
        self.session_state().save(path)
    }

    pub fn load_session(&mut self, path: &Path) -> Result<()> {
        let state = SessionState::load(path)?;
        self.messages = state
            .messages
            .iter()
            .cloned()
            .map(Message::from_value)
            .collect::<Result<Vec<_>>>()?;
        self.cost = state.cost;
        self.n_calls = state.n_calls;
        self.n_consecutive_format_errors = state.n_consecutive_format_errors;
        self.elapsed_offset = state.elapsed_seconds;
        self.start_time = Instant::now();
        self.task = state.task.clone();
        self.extra_vars = state.extra_vars.clone();
        self.session_id = state.id.clone();
        self.phase = state.phase;
        let mut vars = state.extra_vars.as_object().cloned().unwrap_or_default();
        vars.insert("task".into(), json!(state.task));
        self.extra_template_vars = Value::Object(vars);
        if self.config.session_path.is_none() {
            self.config.session_path = Some(path.to_path_buf());
        }
        if self.config.output_path.is_none()
            && let Some(output_path) = state.output_path
        {
            self.config.output_path = Some(PathBuf::from(output_path));
        }
        Ok(())
    }

    pub fn save(&self, path: Option<&Path>, extra: Value) -> Result<Value> {
        let data = self.serialize(extra);
        if let Some(path) = path {
            write_trajectory(path, &data)?;
        }
        self.save_session(self.config.session_path.as_deref())?;
        Ok(data)
    }
}
