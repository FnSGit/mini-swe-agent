use async_trait::async_trait;
use minisweagent_rs::agent::{AgentConfig, DefaultAgent, SessionPhase, SessionState, StreamSink};
use minisweagent_rs::context::{ContextConfig, ContextKind};
use minisweagent_rs::environment::{
    Action, Environment, ExecOptions, ExecutionOutput, LocalEnvironment, LocalEnvironmentConfig,
};
use minisweagent_rs::model::{
    CostTracking, DeterministicModel, DeterministicModelConfig, Model, ModelPricing, ProviderModel,
    ProviderModelConfig, ProviderProtocol, SextantModel, SextantModelConfig, SharedModelStats,
};
use minisweagent_rs::trajectory::{JsonMap, Message};
use serde_json::{Map, Value, json};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn stats() -> SharedModelStats {
    Arc::new(Mutex::new(Default::default()))
}

fn config(session_path: Option<PathBuf>, parallel: bool) -> AgentConfig {
    AgentConfig {
        system_template: "system".into(),
        instance_template: "Task: {{task}}".into(),
        step_limit: 0,
        cost_limit: 10.0,
        wall_time_limit_seconds: 0,
        max_consecutive_format_errors: 3,
        output_path: None,
        context: ContextConfig {
            kind: ContextKind::Full,
            ..ContextConfig::default()
        },
        context_value: json!({"context_class": "full"}),
        agent_type: minisweagent_rs::trajectory::AGENT_TYPE.into(),
        extra_config: Map::new(),
        session_path,
        stream: false,
        parallel_tool_calls: parallel,
    }
}

fn action_message(commands: &[&str], cost: f64) -> Message {
    let mut extra = JsonMap::new();
    extra.insert(
        "actions".into(),
        json!(
            commands
                .iter()
                .enumerate()
                .map(|(index, command)| {
                    json!({"command": command, "tool_call_id": format!("call_{index}")})
                })
                .collect::<Vec<_>>()
        ),
    );
    extra.insert("cost".into(), json!(cost));
    Message::new("assistant", json!("working")).with_extra(extra)
}

fn model(outputs: Vec<Message>) -> DeterministicModel {
    DeterministicModel::new(DeterministicModelConfig {
        outputs,
        model_name: "deterministic".into(),
        cost_per_call: 1.0,
        context_window: 100000,
        query_text_output: "summary".into(),
        observation_template: "{{ output.returncode }}:{{ output.output }}".into(),
        multimodal_regex: String::new(),
    })
    .unwrap()
}

fn env() -> LocalEnvironment {
    LocalEnvironment::new(LocalEnvironmentConfig::default()).unwrap()
}

fn sse_body(chunks: &[Value]) -> String {
    let mut body = chunks
        .iter()
        .map(|chunk| format!("data: {chunk}\n\n"))
        .collect::<String>();
    body.push_str("data: [DONE]\n\n");
    body
}

#[tokio::test]
async fn deterministic_query_stream_emits_visible_tokens() {
    let model = model(vec![Message::new("assistant", json!("hello"))]);
    let mut tokens = Vec::new();
    let message = model
        .query_stream(
            &[Message::new("user", json!("hi"))],
            &json!({}),
            &mut |token: &str| tokens.push(token.to_string()),
        )
        .await
        .unwrap();
    assert_eq!(message.content, json!("hello"));
    assert_eq!(tokens.concat(), "hello");
    assert!(tokens.len() > 1);
}

#[tokio::test]
async fn openai_stream_reassembles_text_tool_calls_and_usage() {
    let server = MockServer::start().await;
    let body = sse_body(&[
        json!({"choices": [{"delta": {"content": "hel"}}]}),
        json!({"choices": [{"delta": {
            "content": "lo",
            "tool_calls": [{
                "index": 0,
                "id": "call_1",
                "function": {"name": "bash", "arguments": "{\"command\":"}
            }]
        }}]}),
        json!({"choices": [{"delta": {
            "tool_calls": [{"index": 0, "function": {"arguments": "\"echo hi\"}"}}]
        }, "finish_reason": "tool_calls"}]}),
        json!({"choices": [], "usage": {"prompt_tokens": 10, "completion_tokens": 5}}),
    ]);
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(body, "text/event-stream"))
        .mount(&server)
        .await;

    let model = ProviderModel::new(
        ProviderModelConfig {
            protocol: ProviderProtocol::OpenAiChat,
            base_url: format!("{}/v1", server.uri()),
            model_name: "gpt-test".into(),
            model_kwargs: json!({}),
            context_window: Some(1000),
            cost_tracking: CostTracking::Default,
            api_key: None,
            pricing: Some(ModelPricing {
                input: 1.0,
                output: 2.0,
                cache: 0.5,
            }),
            cost_per_call: None,
            thinking_level: None,
        },
        stats(),
    )
    .unwrap();
    let mut tokens = Vec::new();
    let message = model
        .query_stream(
            &[Message::new("user", json!("hi"))],
            &json!({}),
            &mut |token: &str| tokens.push(token.to_string()),
        )
        .await
        .unwrap();
    assert_eq!(tokens, vec!["hel", "lo"]);
    assert_eq!(message.content, json!("hello"));
    assert_eq!(message.extra["actions"][0]["command"], "echo hi");
    assert!((message.extra["cost"].as_f64().unwrap() - 0.00002).abs() < 1e-12);

    let requests = server.received_requests().await.unwrap();
    let body: Value = serde_json::from_slice(&requests[0].body).unwrap();
    assert_eq!(body["stream"], true);
    assert_eq!(body["stream_options"]["include_usage"], true);
}

#[tokio::test]
async fn anthropic_stream_reassembles_text_and_tool_use() {
    let server = MockServer::start().await;
    let events = [
        json!({"type": "message_start", "message": {"usage": {"input_tokens": 10, "output_tokens": 0}}}),
        json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}}),
        json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "hel"}}),
        json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "lo"}}),
        json!({"type": "content_block_stop", "index": 0}),
        json!({"type": "content_block_start", "index": 1, "content_block": {"type": "tool_use", "id": "toolu_1", "name": "bash", "input": {}}}),
        json!({"type": "content_block_delta", "index": 1, "delta": {"type": "input_json_delta", "partial_json": "{\"command\":"}}),
        json!({"type": "content_block_delta", "index": 1, "delta": {"type": "input_json_delta", "partial_json": "\"echo hi\"}"}}),
        json!({"type": "content_block_stop", "index": 1}),
        json!({"type": "message_delta", "delta": {"stop_reason": "tool_use"}, "usage": {"output_tokens": 5}}),
        json!({"type": "message_stop"}),
    ];
    let mut body = String::new();
    for event in events {
        let kind = event["type"].as_str().unwrap();
        body.push_str(&format!("event: {kind}\ndata: {event}\n\n"));
    }
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(body, "text/event-stream"))
        .mount(&server)
        .await;

    let model = ProviderModel::new(
        ProviderModelConfig {
            protocol: ProviderProtocol::AnthropicMessages,
            base_url: server.uri(),
            model_name: "claude-test".into(),
            model_kwargs: json!({}),
            context_window: Some(1000),
            cost_tracking: CostTracking::Default,
            api_key: None,
            pricing: Some(ModelPricing {
                input: 1.0,
                output: 2.0,
                cache: 0.5,
            }),
            cost_per_call: None,
            thinking_level: None,
        },
        stats(),
    )
    .unwrap();
    let mut tokens = Vec::new();
    let message = model
        .query_stream(
            &[Message::new("user", json!("hi"))],
            &json!({}),
            &mut |token: &str| tokens.push(token.to_string()),
        )
        .await
        .unwrap();
    assert_eq!(tokens, vec!["hel", "lo"]);
    assert_eq!(message.content, json!("hello"));
    assert_eq!(message.extra["actions"][0]["command"], "echo hi");
    assert!((message.extra["cost"].as_f64().unwrap() - 0.00002).abs() < 1e-12);
    let requests = server.received_requests().await.unwrap();
    let body: Value = serde_json::from_slice(&requests[0].body).unwrap();
    assert_eq!(body["stream"], true);
}

#[tokio::test]
async fn sextant_chat_stream_uses_headers_and_price_lookup() {
    let server = MockServer::start().await;
    let body = sse_body(&[
        json!({"choices": [{"delta": {"content": "hel"}}]}),
        json!({"choices": [{"delta": {"content": "lo"}}]}),
        json!({"choices": [{"delta": {"tool_calls": [{
            "index": 0,
            "id": "call_1",
            "function": {"name": "bash", "arguments": "{\"command\":\"echo hi\"}"}
        }]}, "finish_reason": "tool_calls"}]}),
        json!({"choices": [], "usage": {"prompt_tokens": 10, "completion_tokens": 5}}),
    ]);
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("x-sextant-provider", "p")
                .insert_header("x-sextant-model", "m")
                .set_body_raw(body, "text/event-stream"),
        )
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/admin/api/model-prices"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "prices": [{"provider": "p", "model": "m", "input": 1.0, "cache": 0.5, "output": 2.0, "currency": "USD"}]
        })))
        .mount(&server)
        .await;

    let model = SextantModel::new(
        SextantModelConfig {
            base_url: server.uri(),
            model_name: "tier".into(),
            model_kwargs: json!({}),
            context_window: Some(1000),
            cost_tracking: CostTracking::Default,
            admin_token: None,
            model_kind: minisweagent_rs::model::ModelKind::Chat,
            thinking_level: None,
        },
        stats(),
    )
    .unwrap();
    let mut tokens = Vec::new();
    let message = model
        .query_stream(
            &[Message::new("user", json!("hi"))],
            &json!({}),
            &mut |token: &str| tokens.push(token.to_string()),
        )
        .await
        .unwrap();
    assert_eq!(tokens, vec!["hel", "lo"]);
    assert_eq!(message.extra["actions"][0]["command"], "echo hi");
    assert!((message.extra["cost"].as_f64().unwrap() - 0.00002).abs() < 1e-12);
    let requests = server.received_requests().await.unwrap();
    let request = requests
        .iter()
        .find(|request| request.url.path() == "/v1/chat/completions")
        .unwrap();
    let body: Value = serde_json::from_slice(&request.body).unwrap();
    assert_eq!(body["stream"], true);
}

#[tokio::test]
async fn sextant_responses_stream_uses_completed_response() {
    let server = MockServer::start().await;
    let completed = json!({
        "id": "resp_1",
        "output": [
            {"type": "message", "content": [{"type": "output_text", "text": "hello"}]},
            {"type": "function_call", "call_id": "call_1", "name": "bash", "arguments": "{\"command\":\"echo hi\"}"}
        ],
        "usage": {"input_tokens": 10, "output_tokens": 5}
    });
    let body = [
        json!({"type": "response.output_text.delta", "output_index": 0, "delta": "hel"}),
        json!({"type": "response.output_text.delta", "output_index": 0, "delta": "lo"}),
        json!({"type": "response.completed", "response": completed}),
    ]
    .iter()
    .map(|event| format!("data: {event}\n\n"))
    .collect::<String>();
    Mock::given(method("POST"))
        .and(path("/v1/responses"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("x-sextant-provider", "p")
                .insert_header("x-sextant-model", "m")
                .set_body_raw(body, "text/event-stream"),
        )
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/admin/api/model-prices"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "prices": [{"provider": "p", "model": "m", "input": 1.0, "cache": 0.5, "output": 2.0, "currency": "USD"}]
        })))
        .mount(&server)
        .await;

    let model = SextantModel::new(
        SextantModelConfig {
            base_url: server.uri(),
            model_name: "tier".into(),
            model_kwargs: json!({}),
            context_window: Some(1000),
            cost_tracking: CostTracking::Default,
            admin_token: None,
            model_kind: minisweagent_rs::model::ModelKind::Responses,
            thinking_level: None,
        },
        stats(),
    )
    .unwrap();
    let mut tokens = Vec::new();
    let message = model
        .query_stream(
            &[Message::new("user", json!("hi"))],
            &json!({}),
            &mut |token: &str| tokens.push(token.to_string()),
        )
        .await
        .unwrap();
    assert_eq!(tokens, vec!["hel", "lo"]);
    assert_eq!(message.extra["actions"][0]["command"], "echo hi");
}

struct ParallelEnv {
    barrier: Arc<tokio::sync::Barrier>,
    started: Arc<AtomicUsize>,
}

#[async_trait]
impl Environment for ParallelEnv {
    async fn execute(&self, action: &Action, _options: &ExecOptions) -> ExecutionOutput {
        self.started.fetch_add(1, Ordering::SeqCst);
        self.barrier.wait().await;
        ExecutionOutput::success(action.command.clone(), 0)
    }

    fn get_template_vars(&self) -> Value {
        json!({})
    }

    fn serialize(&self) -> Value {
        json!({})
    }
}

#[tokio::test]
async fn parallel_tool_execution_starts_both_actions_before_completion() {
    let started = Arc::new(AtomicUsize::new(0));
    let barrier = Arc::new(tokio::sync::Barrier::new(2));
    let environment = ParallelEnv {
        barrier: barrier.clone(),
        started: started.clone(),
    };
    let mut agent = DefaultAgent::new(
        model(vec![action_message(&["echo first", "echo second"], 1.0)]),
        environment,
        config(None, true),
    )
    .unwrap();
    agent.start("task", json!({})).unwrap();
    let added = tokio::time::timeout(Duration::from_secs(2), agent.step())
        .await
        .expect("parallel actions must not deadlock")
        .unwrap();
    assert_eq!(started.load(Ordering::SeqCst), 2);
    assert_eq!(added.len(), 2);
    assert_eq!(agent.messages[3].content, json!("0:echo first"));
    assert_eq!(agent.messages[4].content, json!("0:echo second"));
}

#[tokio::test]
async fn session_checkpoint_resumes_without_repeating_completed_step() {
    let dir = tempfile::tempdir().unwrap();
    let session_path = dir.path().join("session.json");
    let mut first = DefaultAgent::new(
        model(vec![action_message(&["echo first"], 1.0)]),
        env(),
        config(Some(session_path.clone()), false),
    )
    .unwrap();
    first.start("task", json!({"key": "value"})).unwrap();
    first.step().await.unwrap();

    let state = SessionState::load(&session_path).unwrap();
    assert_eq!(state.phase, SessionPhase::Running);
    assert_eq!(state.n_calls, 1);
    assert_eq!(state.cost, 1.0);
    assert_eq!(state.messages.len(), 4);
    assert_eq!(
        minisweagent_rs::inspector::load::load_trajectory(&session_path)
            .unwrap()
            .messages
            .len(),
        4
    );

    let mut resumed = DefaultAgent::new(
        model(vec![action_message(
            &["printf 'COMPLETE_TASK_AND_SUBMIT_FINAL_OUTPUT\\nfinal\\n'"],
            1.0,
        )]),
        env(),
        config(None, false),
    )
    .unwrap();
    let result = resumed.resume(&session_path).await.unwrap();
    assert_eq!(result["exit_status"], "Submitted");
    assert_eq!(result["submission"], "final\n");
    assert_eq!(resumed.n_calls, 2);
    assert_eq!(resumed.cost, 2.0);
    assert!(
        resumed
            .messages
            .iter()
            .any(|message| message.content == json!("0:first\n"))
    );
}

#[tokio::test]
async fn resume_finishes_pending_tool_actions_from_checkpoint() {
    let dir = tempfile::tempdir().unwrap();
    let session_path = dir.path().join("session.json");
    let mut state = SessionState::new("task", json!({}));
    state.phase = SessionPhase::AwaitingTools;
    state.n_calls = 1;
    state.messages = vec![
        Message::new("system", json!("system")).to_value(),
        Message::new("user", json!("task")).to_value(),
        action_message(&["echo pending"], 1.0).to_value(),
    ];
    state.save(&session_path).unwrap();

    let mut resumed = DefaultAgent::new(
        model(vec![action_message(
            &["printf 'COMPLETE_TASK_AND_SUBMIT_FINAL_OUTPUT\\ndone\\n'"],
            1.0,
        )]),
        env(),
        config(None, false),
    )
    .unwrap();
    let result = resumed.resume(&session_path).await.unwrap();
    assert_eq!(result["exit_status"], "Submitted");
    assert_eq!(result["submission"], "done\n");
    assert!(
        resumed
            .messages
            .iter()
            .any(|message| message.content == json!("0:pending\n"))
    );
    assert_eq!(resumed.n_calls, 2);
}

#[derive(Default)]
struct RecordingSink {
    events: Arc<Mutex<Vec<String>>>,
}

impl StreamSink for RecordingSink {
    fn on_start(&mut self) {
        self.events.lock().unwrap().push("start".into());
    }

    fn on_token(&mut self, token: &str) {
        self.events.lock().unwrap().push(format!("token:{token}"));
    }

    fn on_end(&mut self) {
        self.events.lock().unwrap().push("end".into());
    }
}

#[tokio::test]
async fn agent_stream_sink_receives_lifecycle_and_tokens() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let mut agent = DefaultAgent::new(
        model(vec![Message::new("assistant", json!("hello"))]),
        env(),
        AgentConfig {
            stream: true,
            ..config(None, false)
        },
    )
    .unwrap();
    agent.set_stream_sink(Box::new(RecordingSink {
        events: events.clone(),
    }));
    agent.start("task", json!({})).unwrap();
    agent.step().await.unwrap();
    let events = events.lock().unwrap();
    assert_eq!(events.first().map(String::as_str), Some("start"));
    assert_eq!(events.last().map(String::as_str), Some("end"));
    assert!(events.iter().any(|event| event == "token:h"));
    assert!(events.iter().any(|event| event == "token:o"));
}

#[test]
fn cli_resume_continues_saved_session_without_task_stdin() {
    let dir = tempfile::tempdir().unwrap();
    let session_path = dir.path().join("session.json");
    let trajectory = dir.path().join("trajectory.json");
    let config = dir.path().join("config.yaml");
    let mut state = SessionState::new("saved task", json!({"source": "session"}));
    state.messages = vec![
        Message::new("system", json!("system")).to_value(),
        Message::new("user", json!("saved task")).to_value(),
    ];
    state.save(&session_path).unwrap();
    std::fs::write(
        &config,
        "agent:\n  system_template: sys\n  instance_template: '{{task}}'\n  step_limit: 2\n  cost_limit: 10.0\n  mode: yolo\n  confirm_exit: false\n  context:\n    context_class: full\nmodel:\n  model_class: deterministic\n  model_name: deterministic\n  cost_per_call: 1.0\n  context_window: 100000\n  outputs:\n    - role: assistant\n      content: done\n      extra:\n        actions:\n          - command: 'echo COMPLETE_TASK_AND_SUBMIT_FINAL_OUTPUT'\n        cost: 1.0\nenvironment:\n  cwd: ''\n  timeout: 10\n",
    )
    .unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_mini-swe-agent"))
        .args([
            "mini",
            "-c",
            config.to_str().unwrap(),
            "--resume",
            session_path.to_str().unwrap(),
            "-y",
            "--exit-immediately",
            "-o",
            trajectory.to_str().unwrap(),
        ])
        .env("MSWEA_CONFIGURED", "true")
        .env("MSWEA_SILENT_STARTUP", "1")
        .env("MSWEA_GLOBAL_CONFIG_DIR", dir.path().join("global"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let saved: Value =
        serde_json::from_str(&std::fs::read_to_string(&trajectory).unwrap()).unwrap();
    assert_eq!(saved["info"]["exit_status"], "Submitted");
    let session = SessionState::load(&session_path).unwrap();
    assert_eq!(session.phase, SessionPhase::Finished);
    assert_eq!(session.n_calls, 1);
}

#[test]
fn cli_stream_prints_deterministic_tokens_once() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("config.yaml");
    let trajectory = dir.path().join("trajectory.json");
    std::fs::write(
        &config,
        "agent:\n  system_template: sys\n  instance_template: '{{task}}'\n  step_limit: 2\n  cost_limit: 10.0\n  mode: yolo\n  confirm_exit: false\n  context:\n    context_class: full\nmodel:\n  model_class: deterministic\n  model_name: deterministic\n  cost_per_call: 1.0\n  context_window: 100000\n  outputs:\n    - role: assistant\n      content: 'Finishing the task.'\n      extra:\n        actions:\n          - command: 'echo COMPLETE_TASK_AND_SUBMIT_FINAL_OUTPUT'\n        cost: 1.0\nenvironment:\n  cwd: ''\n  timeout: 10\n",
    )
    .unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_mini-swe-agent"))
        .args([
            "mini",
            "-c",
            config.to_str().unwrap(),
            "-t",
            "task",
            "-y",
            "--exit-immediately",
            "--stream",
            "-o",
            trajectory.to_str().unwrap(),
        ])
        .env("MSWEA_CONFIGURED", "true")
        .env("MSWEA_SILENT_STARTUP", "1")
        .env("MSWEA_GLOBAL_CONFIG_DIR", dir.path().join("global"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("streaming"), "stdout: {stdout}");
    assert_eq!(
        stdout.matches("Finishing the task.").count(),
        1,
        "stdout: {stdout}"
    );
    assert!(trajectory.exists());
}
#[tokio::test]
async fn python_trajectory_strips_canonical_tool_calls_but_session_keeps_them() {
    let dir = tempfile::tempdir().unwrap();
    let output_path = dir.path().join("run.traj.json");
    let session_path = dir.path().join("run.session.json");
    let mut config = config(Some(session_path.clone()), false);
    config.output_path = Some(output_path.clone());
    let mut agent = DefaultAgent::new(
        model(vec![action_message(
            &["echo COMPLETE_TASK_AND_SUBMIT_FINAL_OUTPUT"],
            1.0,
        )]),
        env(),
        config,
    )
    .unwrap();
    agent.run("task", json!({})).await.unwrap();

    let trajectory: Value = serde_json::from_slice(&std::fs::read(&output_path).unwrap()).unwrap();
    let assistant = trajectory["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|message| message["role"] == "assistant")
        .unwrap();
    assert!(assistant["extra"]["actions"].is_array());
    assert!(assistant["extra"].get("tool_calls").is_none());

    let session: Value = serde_json::from_slice(&std::fs::read(&session_path).unwrap()).unwrap();
    let assistant = session["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|message| message["role"] == "assistant")
        .unwrap();
    assert!(assistant["extra"]["tool_calls"].is_array());
}
