use async_trait::async_trait;
use minisweagent_rs::agent::{AgentConfig, DefaultAgent};
use minisweagent_rs::context::ContextConfig;
use minisweagent_rs::environment::{LocalEnvironment, LocalEnvironmentConfig};
use minisweagent_rs::model::{DeterministicModel, DeterministicModelConfig, FormatError, Model};
use minisweagent_rs::trajectory::Message;
use serde_json::{Map, Value, json};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

fn action_message(commands: &[&str], cost: f64) -> Message {
    let mut extra = Map::new();
    extra.insert(
        "actions".into(),
        json!(commands
            .iter()
            .enumerate()
            .map(|(index, command)| json!({"command": command, "tool_call_id": format!("call_{index}")}))
            .collect::<Vec<_>>()),
    );
    extra.insert("cost".into(), json!(cost));
    Message::new("assistant", json!("working")).with_extra(extra)
}

fn config(output_path: Option<PathBuf>) -> AgentConfig {
    AgentConfig {
        system_template: "You are helpful.".into(),
        instance_template: "Task: {{task}}".into(),
        step_limit: 0,
        cost_limit: 10.0,
        wall_time_limit_seconds: 0,
        max_consecutive_format_errors: 3,
        output_path,
        context: ContextConfig::default(),
        ..AgentConfig::default()
    }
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

#[tokio::test]
async fn run_executes_actions_submits_and_saves_compatible_trajectory() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("traj.json");
    let model = model(vec![
        action_message(&["echo hello"], 1.0),
        action_message(
            &["printf 'COMPLETE_TASK_AND_SUBMIT_FINAL_OUTPUT\\nfinal\\n'"],
            1.0,
        ),
    ]);
    let mut agent = DefaultAgent::new(model, env(), config(Some(path.clone()))).unwrap();
    let result = agent.run("你好🙂", json!({})).await.unwrap();
    assert_eq!(result["exit_status"], "Submitted");
    assert_eq!(result["submission"], "final\n");
    assert_eq!(agent.n_calls, 2);
    assert_eq!(agent.cost, 2.0);
    assert_eq!(agent.messages[0].role, "system");
    assert_eq!(agent.messages[1].role, "user");
    assert_eq!(agent.messages[2].role, "assistant");
    assert_eq!(agent.messages[3].role, "tool");
    assert_eq!(agent.messages.last().unwrap().role, "exit");

    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("mini-swe-agent-1.1"));
    assert!(text.contains("minisweagent.agents.default.DefaultAgent"));
    assert!(text.contains("minisweagent.models.test_models.DeterministicModel"));
    assert!(text.contains("minisweagent.environments.local.LocalEnvironment"));
    assert!(text.contains("\\u4f60\\u597d\\ud83d\\ude42"));
    let saved: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(saved["info"]["exit_status"], "Submitted");
    assert_eq!(saved["info"]["model_stats"]["api_calls"], 2);
}

#[tokio::test]
async fn step_limit_produces_limits_exceeded() {
    let mut cfg = config(None);
    cfg.step_limit = 1;
    let mut agent =
        DefaultAgent::new(model(vec![action_message(&["echo hi"], 1.0)]), env(), cfg).unwrap();
    let result = agent.run("task", json!({})).await.unwrap();
    assert_eq!(result["exit_status"], "LimitsExceeded");
    assert_eq!(agent.n_calls, 1);
}

#[tokio::test]
async fn cost_limit_produces_limits_exceeded() {
    let mut cfg = config(None);
    cfg.cost_limit = 0.5;
    let mut agent =
        DefaultAgent::new(model(vec![action_message(&["echo hi"], 1.0)]), env(), cfg).unwrap();
    let result = agent.run("task", json!({})).await.unwrap();
    assert_eq!(result["exit_status"], "LimitsExceeded");
}

struct FormatErrorModel {
    calls: AtomicUsize,
}

#[async_trait]
impl Model for FormatErrorModel {
    async fn query(&self, _messages: &[Message], _kwargs: &Value) -> anyhow::Result<Message> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Err(anyhow::anyhow!(FormatError::new("bad tool call")))
    }

    async fn query_text(&self, _messages: &[Message]) -> anyhow::Result<Message> {
        Ok(Message::new("assistant", json!("summary")))
    }

    fn format_observation_messages(
        &self,
        _message: &Message,
        _outputs: &[Value],
        _template_vars: &Value,
    ) -> Vec<Message> {
        Vec::new()
    }

    fn context_window(&self) -> usize {
        100000
    }

    fn get_template_vars(&self) -> Value {
        json!({})
    }

    fn serialize(&self) -> Value {
        json!({"info": {"config": {"model_type": "test.FormatErrorModel"}}})
    }
}

#[tokio::test]
async fn repeated_format_errors_exit_with_repeated_format_error() {
    let mut cfg = config(None);
    cfg.max_consecutive_format_errors = 2;
    let mut agent = DefaultAgent::new(
        FormatErrorModel {
            calls: AtomicUsize::new(0),
        },
        env(),
        cfg,
    )
    .unwrap();
    let result = agent.run("task", json!({})).await.unwrap();
    assert_eq!(result["exit_status"], "RepeatedFormatError");
    assert_eq!(agent.n_consecutive_format_errors, 2);
    assert!(agent.messages.iter().any(|m| m.role == "exit"));
}

struct FailingModel;

#[async_trait]
impl Model for FailingModel {
    async fn query(&self, _messages: &[Message], _kwargs: &Value) -> anyhow::Result<Message> {
        Err(anyhow::anyhow!("boom"))
    }

    async fn query_text(&self, _messages: &[Message]) -> anyhow::Result<Message> {
        Ok(Message::new("assistant", json!("summary")))
    }

    fn format_observation_messages(
        &self,
        _message: &Message,
        _outputs: &[Value],
        _template_vars: &Value,
    ) -> Vec<Message> {
        Vec::new()
    }

    fn context_window(&self) -> usize {
        100000
    }

    fn get_template_vars(&self) -> Value {
        json!({})
    }

    fn serialize(&self) -> Value {
        json!({"info": {"config": {"model_type": "test.FailingModel"}}})
    }
}

#[tokio::test]
async fn uncaught_exception_is_saved_and_returned_as_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("traj.json");
    let mut agent = DefaultAgent::new(FailingModel, env(), config(Some(path.clone()))).unwrap();
    let error = agent.run("task", json!({})).await.unwrap_err();
    assert!(error.to_string().contains("boom"));
    assert_eq!(agent.messages.last().unwrap().role, "exit");
    assert!(path.exists());
}

struct SlowModel;

#[async_trait]
impl Model for SlowModel {
    async fn query(&self, _messages: &[Message], _kwargs: &Value) -> anyhow::Result<Message> {
        tokio::time::sleep(Duration::from_millis(1100)).await;
        Ok(action_message(&["echo hi"], 1.0))
    }

    async fn query_text(&self, _messages: &[Message]) -> anyhow::Result<Message> {
        Ok(Message::new("assistant", json!("summary")))
    }

    fn format_observation_messages(
        &self,
        _message: &Message,
        _outputs: &[Value],
        _template_vars: &Value,
    ) -> Vec<Message> {
        Vec::new()
    }

    fn context_window(&self) -> usize {
        100000
    }

    fn get_template_vars(&self) -> Value {
        json!({})
    }

    fn serialize(&self) -> Value {
        json!({"info": {"config": {"model_type": "test.SlowModel"}}})
    }
}

#[tokio::test]
async fn wall_time_limit_produces_time_exceeded() {
    let mut cfg = config(None);
    cfg.wall_time_limit_seconds = 1;
    let mut agent = DefaultAgent::new(SlowModel, env(), cfg).unwrap();
    let result = agent.run("task", json!({})).await.unwrap();
    assert_eq!(result["exit_status"], "TimeExceeded");
}
