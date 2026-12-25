use async_trait::async_trait;
use minisweagent_core::{
    AgentEvent, AgentRuntime, CancelToken, ContextInput, ContextPolicy, ContextResult, Environment,
    EventSink, ExecOptions, ExecutionOutput, Message, Model, RunConfig, RunLimits, StandardLimits,
    Tool, ToolCall, ToolContext, ToolError, ToolRegistry, ToolResult, ToolSpec,
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

struct EchoTool;

#[async_trait]
impl Tool for EchoTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "echo".into(),
            description: "Echo text".into(),
            input_schema: json!({
                "type": "object",
                "properties": {"text": {"type": "string"}},
                "required": ["text"]
            }),
        }
    }

    async fn execute(&self, call: &ToolCall, _ctx: &ToolContext) -> Result<ToolResult, ToolError> {
        Ok(ToolResult {
            output: call.arguments["text"].as_str().unwrap_or_default().into(),
            returncode: 0,
            exception_info: String::new(),
            submitted: None,
            metadata: json!({}),
        })
    }
}

struct UnusedEnvironment;

#[async_trait]
impl Environment for UnusedEnvironment {
    async fn execute(
        &self,
        _action: &minisweagent_core::Action,
        _options: &ExecOptions,
    ) -> ExecutionOutput {
        ExecutionOutput::failure("unused".into(), "unused".into(), "Unused", "unused".into())
    }

    fn get_template_vars(&self) -> Value {
        json!({})
    }

    fn serialize(&self) -> Value {
        json!({})
    }
}

struct TwoStepModel {
    calls: Mutex<u32>,
}

#[async_trait]
impl Model for TwoStepModel {
    async fn query(&self, _messages: &[Message], _kwargs: &Value) -> anyhow::Result<Message> {
        let mut calls = self.calls.lock().unwrap();
        *calls += 1;
        if *calls == 1 {
            let mut extra = serde_json::Map::new();
            extra.insert(
                "tool_calls".into(),
                json!([{
                    "id": "call_1",
                    "function": {"name": "echo", "arguments": "{\"text\":\"hello\"}"}
                }]),
            );
            Ok(Message::new("assistant", json!("")).with_extra(extra))
        } else {
            let mut extra = serde_json::Map::new();
            extra.insert("exit_status".into(), json!("EndTurn"));
            extra.insert("submission".into(), json!(""));
            Ok(Message::new("exit", json!("done")).with_extra(extra))
        }
    }

    async fn query_text(&self, _messages: &[Message]) -> anyhow::Result<Message> {
        Ok(Message::new("assistant", json!("summary")))
    }

    fn context_window(&self) -> usize {
        128_000
    }

    fn get_template_vars(&self) -> Value {
        json!({})
    }

    fn serialize(&self) -> Value {
        json!({})
    }
}

struct FullContext;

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

struct PlainRenderer;

impl minisweagent_core::TemplateRenderer for PlainRenderer {
    fn render(&self, template: &str, _vars: &Value) -> anyhow::Result<String> {
        Ok(template.to_string())
    }
}

struct PlainFormatter;

impl minisweagent_core::ObservationFormatter for PlainFormatter {
    fn format(
        &self,
        _message: &Message,
        results: &[minisweagent_core::ToolResult],
        _vars: &Value,
    ) -> Vec<Message> {
        results
            .iter()
            .map(|result| Message::new("user", json!(result.output.clone())))
            .collect()
    }
}

#[derive(Default)]
struct RecordingEvents(Mutex<Vec<AgentEvent>>);

impl EventSink for RecordingEvents {
    fn on_event(&self, event: &AgentEvent) {
        self.0.lock().unwrap().push(event.clone());
    }
}

fn runtime_with(
    model: Arc<dyn Model>,
    tools: ToolRegistry,
    limits: Box<dyn RunLimits>,
    cancel: CancelToken,
    events: Arc<dyn EventSink>,
) -> AgentRuntime {
    AgentRuntime::builder(model, Arc::new(UnusedEnvironment))
        .tools(tools)
        .context(Box::new(FullContext))
        .limits(limits)
        .events(events)
        .renderer(Arc::new(PlainRenderer))
        .formatter(Arc::new(PlainFormatter))
        .config(RunConfig::default())
        .cancel(cancel)
        .build()
        .unwrap()
}

#[tokio::test]
async fn runtime_executes_non_bash_tool_and_emits_lifecycle_events() {
    let events = Arc::new(RecordingEvents::default());
    let mut tools = ToolRegistry::new();
    tools.register(EchoTool);
    let mut runtime = AgentRuntime::builder(
        Arc::new(TwoStepModel {
            calls: Mutex::new(0),
        }),
        Arc::new(UnusedEnvironment),
    )
    .tools(tools)
    .context(Box::new(FullContext))
    .limits(Box::new(StandardLimits::default()))
    .events(events.clone())
    .renderer(Arc::new(PlainRenderer))
    .formatter(Arc::new(PlainFormatter))
    .config(RunConfig::default())
    .cancel(CancelToken::default())
    .build()
    .unwrap();
    runtime.set_stream_sink(Box::new(|_: &str| {}));
    let outcome = runtime.run("task", json!({})).await.unwrap();
    assert_eq!(outcome["exit_status"], "EndTurn");
    assert!(
        runtime
            .messages
            .iter()
            .any(|message| message.content == json!("hello"))
    );
    let recorded = events.0.lock().unwrap();
    assert!(
        recorded
            .iter()
            .any(|event| matches!(event, AgentEvent::ToolCallStarted { .. }))
    );
    assert!(
        recorded
            .iter()
            .any(|event| matches!(event, AgentEvent::ToolResult { .. }))
    );
    assert!(
        recorded
            .iter()
            .any(|event| matches!(event, AgentEvent::RunFinished { .. }))
    );
    let order = recorded
        .iter()
        .map(|event| match event {
            AgentEvent::RunStarted { .. } => "run_started",
            AgentEvent::ModelRequest { .. } => "model_request",
            AgentEvent::ModelResponse { .. } => "model_response",
            AgentEvent::ToolCallStarted { .. } => "tool_started",
            AgentEvent::ToolResult { .. } => "tool_result",
            AgentEvent::MessageAdded { .. } => "message_added",
            AgentEvent::RunFinished { .. } => "run_finished",
        })
        .collect::<Vec<_>>();
    assert_eq!(
        order,
        vec![
            "run_started",
            "message_added",
            "message_added",
            "model_request",
            "model_response",
            "message_added",
            "tool_started",
            "tool_result",
            "message_added",
            "model_request",
            "model_response",
            "message_added",
            "run_finished",
        ]
    );
}
struct LoopModel;

#[async_trait]
impl Model for LoopModel {
    async fn query(&self, _messages: &[Message], _kwargs: &Value) -> anyhow::Result<Message> {
        Ok(Message::new("assistant", json!("working")))
    }

    async fn query_text(&self, _messages: &[Message]) -> anyhow::Result<Message> {
        Ok(Message::new("assistant", json!("summary")))
    }

    fn context_window(&self) -> usize {
        128_000
    }

    fn get_template_vars(&self) -> Value {
        json!({})
    }

    fn serialize(&self) -> Value {
        json!({})
    }
}

struct FormatErrorModel;

#[async_trait]
impl Model for FormatErrorModel {
    async fn query(&self, _messages: &[Message], _kwargs: &Value) -> anyhow::Result<Message> {
        Err(minisweagent_core::FormatError::new("bad tool call").into())
    }

    async fn query_text(&self, _messages: &[Message]) -> anyhow::Result<Message> {
        Ok(Message::new("assistant", json!("summary")))
    }

    fn context_window(&self) -> usize {
        128_000
    }

    fn get_template_vars(&self) -> Value {
        json!({})
    }

    fn serialize(&self) -> Value {
        json!({})
    }
}

#[tokio::test]
async fn cancellation_stops_before_the_first_model_request() {
    let events = Arc::new(RecordingEvents::default());
    let cancel = CancelToken::default();
    cancel.cancel();
    let mut runtime = runtime_with(
        Arc::new(LoopModel),
        ToolRegistry::new(),
        Box::new(StandardLimits::default()),
        cancel,
        events.clone(),
    );
    let outcome = runtime.run("task", json!({})).await.unwrap();
    assert_eq!(outcome["exit_status"], "Cancelled");
    assert!(
        events
            .0
            .lock()
            .unwrap()
            .iter()
            .all(|event| !matches!(event, AgentEvent::ModelRequest { .. }))
    );
}

#[tokio::test]
async fn step_limit_emits_limits_exceeded() {
    let mut runtime = runtime_with(
        Arc::new(LoopModel),
        ToolRegistry::new(),
        Box::new(StandardLimits {
            step_limit: 1,
            ..Default::default()
        }),
        CancelToken::default(),
        Arc::new(RecordingEvents::default()),
    );
    let outcome = runtime.run("task", json!({})).await.unwrap();
    assert_eq!(outcome["exit_status"], "LimitsExceeded");
    assert_eq!(runtime.n_calls, 1);
}

#[tokio::test]
async fn repeated_format_errors_emit_repeated_format_error() {
    let config = RunConfig {
        max_consecutive_format_errors: 2,
        ..Default::default()
    };
    let mut runtime = runtime_with(
        Arc::new(FormatErrorModel),
        ToolRegistry::new(),
        Box::new(StandardLimits::default()),
        CancelToken::default(),
        Arc::new(RecordingEvents::default()),
    );
    runtime.config = config;
    let outcome = runtime.run("task", json!({})).await.unwrap();
    assert_eq!(outcome["exit_status"], "RepeatedFormatError");
    assert_eq!(runtime.n_consecutive_format_errors, 2);
}

#[tokio::test]
async fn unknown_tool_is_reported_as_a_format_error() {
    let mut runtime = runtime_with(
        Arc::new(TwoStepModel {
            calls: Mutex::new(0),
        }),
        ToolRegistry::new(),
        Box::new(StandardLimits::default()),
        CancelToken::default(),
        Arc::new(RecordingEvents::default()),
    );
    let outcome = runtime.run("task", json!({})).await.unwrap();
    assert_eq!(outcome["exit_status"], "EndTurn");
    assert!(runtime.messages.iter().any(|message| {
        message
            .content
            .as_str()
            .is_some_and(|text| text.contains("Unknown tool 'echo'."))
    }));
}
struct SequenceModel {
    messages: Mutex<std::collections::VecDeque<Message>>,
}

#[async_trait]
impl Model for SequenceModel {
    async fn query(&self, _messages: &[Message], _kwargs: &Value) -> anyhow::Result<Message> {
        Ok(self
            .messages
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| {
                let mut extra = serde_json::Map::new();
                extra.insert("exit_status".into(), json!("EndTurn"));
                extra.insert("submission".into(), json!(""));
                Message::new("exit", json!("done")).with_extra(extra)
            }))
    }

    async fn query_text(&self, _messages: &[Message]) -> anyhow::Result<Message> {
        Ok(Message::new("assistant", json!("summary")))
    }

    fn context_window(&self) -> usize {
        128_000
    }

    fn get_template_vars(&self) -> Value {
        json!({})
    }

    fn serialize(&self) -> Value {
        json!({})
    }
}

struct CancelOnRequest(CancelToken);

impl EventSink for CancelOnRequest {
    fn on_event(&self, event: &AgentEvent) {
        if matches!(event, AgentEvent::ModelRequest { .. }) {
            self.0.cancel();
        }
    }
}

struct CancelOnToolStart(CancelToken);

impl EventSink for CancelOnToolStart {
    fn on_event(&self, event: &AgentEvent) {
        if matches!(event, AgentEvent::ToolCallStarted { .. }) {
            self.0.cancel();
        }
    }
}
struct CountingTool {
    name: String,
    calls: Arc<std::sync::atomic::AtomicUsize>,
}

#[async_trait]
impl Tool for CountingTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: self.name.clone(),
            description: "Count calls".into(),
            input_schema: json!({"type": "object"}),
        }
    }

    async fn execute(&self, _call: &ToolCall, _ctx: &ToolContext) -> Result<ToolResult, ToolError> {
        self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(ToolResult {
            output: "ok".into(),
            returncode: 0,
            exception_info: String::new(),
            submitted: None,
            metadata: json!({}),
        })
    }
}

#[tokio::test]
async fn run_config_limits_apply_without_explicit_limits() {
    let mut runtime = AgentRuntime::builder(Arc::new(LoopModel), Arc::new(UnusedEnvironment))
        .tools(ToolRegistry::new())
        .context(Box::new(FullContext))
        .renderer(Arc::new(PlainRenderer))
        .formatter(Arc::new(PlainFormatter))
        .config(RunConfig {
            step_limit: 1,
            ..Default::default()
        })
        .build()
        .unwrap();
    let outcome = tokio::time::timeout(
        std::time::Duration::from_secs(1),
        runtime.run("task", json!({})),
    )
    .await
    .expect("RunConfig step limit must stop the loop")
    .unwrap();
    assert_eq!(outcome["exit_status"], "LimitsExceeded");
    assert_eq!(runtime.n_calls, 1);
}

#[tokio::test]
async fn top_level_tool_calls_are_parsed_and_damage_is_a_format_error() {
    let damaged = Message::from_value(json!({
        "role": "assistant",
        "content": "",
        "tool_calls": [{
            "id": "call_1",
            "function": {"name": "echo", "arguments": "{"}
        }]
    }))
    .unwrap();
    let mut runtime = runtime_with(
        Arc::new(SequenceModel {
            messages: Mutex::new(vec![damaged].into()),
        }),
        ToolRegistry::new(),
        Box::new(StandardLimits::default()),
        CancelToken::default(),
        Arc::new(RecordingEvents::default()),
    );
    let outcome = runtime.run("task", json!({})).await.unwrap();
    assert_eq!(outcome["exit_status"], "EndTurn");
    assert!(runtime.messages.iter().any(|message| {
        message
            .content
            .as_str()
            .is_some_and(|text| text.contains("Error parsing tool call arguments"))
    }));
}

#[tokio::test]
async fn cancellation_from_model_request_event_prevents_the_call() {
    let cancel = CancelToken::default();
    let mut runtime = runtime_with(
        Arc::new(LoopModel),
        ToolRegistry::new(),
        Box::new(StandardLimits::default()),
        cancel.clone(),
        Arc::new(CancelOnRequest(cancel)),
    );
    let outcome = runtime.run("task", json!({})).await.unwrap();
    assert_eq!(outcome["exit_status"], "Cancelled");
    assert_eq!(runtime.n_calls, 0);
}

#[tokio::test]
async fn cancellation_from_tool_start_event_prevents_dispatch() {
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let mut tools = ToolRegistry::new();
    tools.register(CountingTool {
        name: "echo".into(),
        calls: calls.clone(),
    });
    let message = Message::new("assistant", json!("")).with_extra(serde_json::Map::from_iter([(
        "tool_calls".into(),
        json!([{"id": "call_1", "function": {"name": "echo", "arguments": "{}"}}]),
    )]));
    let cancel = CancelToken::default();
    let mut runtime = runtime_with(
        Arc::new(SequenceModel {
            messages: Mutex::new(vec![message].into()),
        }),
        tools,
        Box::new(StandardLimits::default()),
        cancel.clone(),
        Arc::new(CancelOnToolStart(cancel)),
    );
    let outcome = runtime.run("task", json!({})).await.unwrap();
    assert_eq!(outcome["exit_status"], "Cancelled");
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 0);
}
#[tokio::test]
async fn unknown_tool_batch_is_rejected_before_side_effects() {
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let mut tools = ToolRegistry::new();
    tools.register(CountingTool {
        name: "echo".into(),
        calls: calls.clone(),
    });
    let message = Message::new("assistant", json!("")).with_extra(serde_json::Map::from_iter([(
        "tool_calls".into(),
        json!([
            {"id": "call_1", "function": {"name": "echo", "arguments": "{}"}},
            {"id": "call_2", "function": {"name": "missing", "arguments": "{}"}}
        ]),
    )]));
    let mut runtime = runtime_with(
        Arc::new(SequenceModel {
            messages: Mutex::new(vec![message].into()),
        }),
        tools,
        Box::new(StandardLimits::default()),
        CancelToken::default(),
        Arc::new(RecordingEvents::default()),
    );
    let outcome = runtime.run("task", json!({})).await.unwrap();
    assert_eq!(outcome["exit_status"], "EndTurn");
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 0);
    assert!(runtime.messages.iter().any(|message| {
        message
            .content
            .as_str()
            .is_some_and(|text| text.contains("Unknown tool 'missing'."))
    }));
}

#[tokio::test]
async fn core_does_not_execute_legacy_actions() {
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let mut tools = ToolRegistry::new();
    tools.register(CountingTool {
        name: "bash".into(),
        calls: calls.clone(),
    });
    let message = Message::new("assistant", json!("")).with_extra(serde_json::Map::from_iter([(
        "actions".into(),
        json!([{"command": "echo hi", "tool_call_id": "call_1"}]),
    )]));
    let mut runtime = runtime_with(
        Arc::new(SequenceModel {
            messages: Mutex::new(vec![message].into()),
        }),
        tools,
        Box::new(StandardLimits::default()),
        CancelToken::default(),
        Arc::new(RecordingEvents::default()),
    );
    let outcome = runtime.run("task", json!({})).await.unwrap();
    assert_eq!(outcome["exit_status"], "EndTurn");
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 0);
}

struct FailingTool;

#[async_trait]
impl Tool for FailingTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "fail".into(),
            description: "Fail".into(),
            input_schema: json!({"type": "object"}),
        }
    }

    async fn execute(&self, _call: &ToolCall, _ctx: &ToolContext) -> Result<ToolResult, ToolError> {
        Err(ToolError::new("boom"))
    }
}

#[tokio::test]
async fn tool_failure_keeps_completed_observations_and_clears_pending_phase() {
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let mut tools = ToolRegistry::new();
    tools.register(CountingTool {
        name: "echo".into(),
        calls: calls.clone(),
    });
    tools.register(FailingTool);
    let message = Message::new("assistant", json!("")).with_extra(serde_json::Map::from_iter([(
        "tool_calls".into(),
        json!([
            {"id": "call_1", "function": {"name": "echo", "arguments": "{}"}},
            {"id": "call_2", "function": {"name": "fail", "arguments": "{}"}}
        ]),
    )]));
    let mut runtime = runtime_with(
        Arc::new(SequenceModel {
            messages: Mutex::new(vec![message].into()),
        }),
        tools,
        Box::new(StandardLimits::default()),
        CancelToken::default(),
        Arc::new(RecordingEvents::default()),
    );
    runtime.start("task", json!({})).unwrap();
    let error = runtime.step().await.unwrap_err();
    assert!(error.to_string().contains("boom"));
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
    assert!(
        runtime
            .messages
            .iter()
            .any(|message| message.content == json!("ok"))
    );
    runtime.handle_step_error(error).unwrap();
    assert_eq!(runtime.phase, minisweagent_core::RunPhase::Running);
}

struct BarrierTool {
    barrier: Arc<tokio::sync::Barrier>,
}

#[async_trait]
impl Tool for BarrierTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "barrier".into(),
            description: "Wait for both calls".into(),
            input_schema: json!({"type": "object"}),
        }
    }

    async fn execute(&self, _call: &ToolCall, _ctx: &ToolContext) -> Result<ToolResult, ToolError> {
        self.barrier.wait().await;
        Ok(ToolResult {
            output: "released".into(),
            returncode: 0,
            exception_info: String::new(),
            submitted: None,
            metadata: json!({}),
        })
    }
}

struct ParallelModel {
    calls: Mutex<u32>,
}

#[async_trait]
impl Model for ParallelModel {
    async fn query(&self, _messages: &[Message], _kwargs: &Value) -> anyhow::Result<Message> {
        let mut calls = self.calls.lock().unwrap();
        *calls += 1;
        let mut extra = serde_json::Map::new();
        if *calls == 1 {
            extra.insert(
                "tool_calls".into(),
                json!([
                    {"id": "call_1", "function": {"name": "barrier", "arguments": "{}"}},
                    {"id": "call_2", "function": {"name": "barrier", "arguments": "{}"}}
                ]),
            );
            Ok(Message::new("assistant", json!("")).with_extra(extra))
        } else {
            extra.insert("exit_status".into(), json!("EndTurn"));
            extra.insert("submission".into(), json!(""));
            Ok(Message::new("exit", json!("done")).with_extra(extra))
        }
    }

    async fn query_text(&self, _messages: &[Message]) -> anyhow::Result<Message> {
        Ok(Message::new("assistant", json!("summary")))
    }

    fn context_window(&self) -> usize {
        128_000
    }

    fn get_template_vars(&self) -> Value {
        json!({})
    }

    fn serialize(&self) -> Value {
        json!({})
    }
}

#[tokio::test]
async fn parallel_tools_start_before_either_completes() {
    let barrier = Arc::new(tokio::sync::Barrier::new(2));
    let mut tools = ToolRegistry::new();
    tools.register(BarrierTool {
        barrier: barrier.clone(),
    });
    let mut runtime = runtime_with(
        Arc::new(ParallelModel {
            calls: Mutex::new(0),
        }),
        tools,
        Box::new(StandardLimits::default()),
        CancelToken::default(),
        Arc::new(RecordingEvents::default()),
    );
    runtime.config = RunConfig {
        parallel_tool_calls: true,
        ..Default::default()
    };
    let outcome = tokio::time::timeout(
        std::time::Duration::from_secs(1),
        runtime.run("task", json!({})),
    )
    .await
    .expect("parallel tools must not deadlock")
    .unwrap();
    assert_eq!(outcome["exit_status"], "EndTurn");
}
