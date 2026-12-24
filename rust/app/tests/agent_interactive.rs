use async_trait::async_trait;
use minisweagent_rs::agent::AgentConfig;
use minisweagent_rs::agent::interactive::{
    InteractiveAgent, InteractiveConfig, InteractiveMode, PromptAction, UserPrompt,
};
use minisweagent_rs::environment::{LocalEnvironment, LocalEnvironmentConfig};
use minisweagent_rs::model::{DeterministicModel, DeterministicModelConfig, FormatError, Model};
use minisweagent_rs::trajectory::Message;
use serde_json::{Map, Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

struct NoPrompt;

impl UserPrompt for NoPrompt {
    fn prompt(&mut self, _message: &str) -> String {
        String::new()
    }

    fn is_interactive(&self) -> bool {
        false
    }
}

fn action_message(command: &str) -> Message {
    let mut extra = Map::new();
    extra.insert(
        "actions".into(),
        json!([{"command": command, "tool_call_id": "call_1"}]),
    );
    extra.insert("cost".into(), json!(1.0));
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

fn config(step_limit: u64) -> AgentConfig {
    AgentConfig {
        system_template: "You are helpful.".into(),
        instance_template: "Task: {{task}}".into(),
        step_limit,
        cost_limit: 10.0,
        wall_time_limit_seconds: 0,
        max_consecutive_format_errors: 3,
        output_path: None,
        context: Default::default(),
        ..AgentConfig::default()
    }
}

fn interactive(mode: InteractiveMode, whitelist: Vec<&str>) -> InteractiveConfig {
    InteractiveConfig {
        mode,
        whitelist_actions: whitelist.into_iter().map(str::to_string).collect(),
        confirm_exit: true,
    }
}

#[test]
fn confirmation_respects_mode_and_whitelist() {
    let agent = InteractiveAgent::new(
        model(vec![]),
        env(),
        config(0),
        interactive(InteractiveMode::Confirm, vec!["^echo "]),
        Box::new(NoPrompt),
    )
    .unwrap();
    assert!(!agent.should_ask_confirmation("echo hi"));
    assert!(agent.should_ask_confirmation("rm -rf /tmp/x"));
    assert!(agent.should_ask_confirmation("rm -rf /tmp/x; echo done"));
    let yolo = InteractiveAgent::new(
        model(vec![]),
        env(),
        config(0),
        interactive(InteractiveMode::Yolo, vec![]),
        Box::new(NoPrompt),
    )
    .unwrap();
    assert!(!yolo.should_ask_confirmation("rm -rf /tmp/x"));
}

#[test]
fn slash_commands_switch_modes_and_report_help() {
    let mut agent = InteractiveAgent::new(
        model(vec![]),
        env(),
        config(0),
        interactive(InteractiveMode::Confirm, vec![]),
        Box::new(NoPrompt),
    )
    .unwrap();
    assert_eq!(
        agent.handle_slash_command("/y"),
        PromptAction::SwitchMode(InteractiveMode::Yolo)
    );
    assert_eq!(agent.mode, InteractiveMode::Yolo);
    assert_eq!(
        agent.handle_slash_command("/c"),
        PromptAction::SwitchMode(InteractiveMode::Confirm)
    );
    assert_eq!(
        agent.handle_slash_command("/u"),
        PromptAction::SwitchMode(InteractiveMode::Human)
    );
    assert_eq!(agent.handle_slash_command("/h"), PromptAction::Help);
    assert_eq!(agent.handle_slash_command("/m"), PromptAction::Multiline);
    assert_eq!(
        agent.handle_slash_command("echo hi"),
        PromptAction::Input("echo hi".into())
    );
}

#[tokio::test]
async fn non_interactive_limits_exit_cleanly() {
    let mut agent = InteractiveAgent::new(
        model(vec![action_message("echo hi")]),
        env(),
        config(1),
        interactive(InteractiveMode::Yolo, vec![]),
        Box::new(NoPrompt),
    )
    .unwrap();
    let result = agent.run("task", json!({})).await.unwrap();
    assert_eq!(result["exit_status"], "LimitsExceeded");
}

#[test]
fn interruption_adds_user_message() {
    let mut agent = InteractiveAgent::new(
        model(vec![]),
        env(),
        config(0),
        interactive(InteractiveMode::Confirm, vec![]),
        Box::new(NoPrompt),
    )
    .unwrap();
    agent.interrupt("stop now");
    let last = agent.inner.messages.last().unwrap();
    assert_eq!(last.role, "user");
    assert_eq!(last.extra["interrupt_type"], "UserInterruption");
    assert!(last.content.as_str().unwrap().contains("stop now"));
}

struct CountingPrompt {
    replies: Vec<String>,
    calls: Arc<AtomicUsize>,
}

impl UserPrompt for CountingPrompt {
    fn prompt(&mut self, _message: &str) -> String {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.replies.is_empty() {
            String::new()
        } else {
            self.replies.remove(0)
        }
    }

    fn is_interactive(&self) -> bool {
        true
    }
}

struct FormatErrorModel;

#[async_trait]
impl Model for FormatErrorModel {
    async fn query(&self, _messages: &[Message], _kwargs: &Value) -> anyhow::Result<Message> {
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
        json!({})
    }
}

#[tokio::test]
async fn interactive_agent_handles_format_errors_like_default_agent() {
    let mut cfg = config(2);
    cfg.max_consecutive_format_errors = 1;
    let mut agent = InteractiveAgent::new(
        FormatErrorModel,
        env(),
        cfg,
        interactive(InteractiveMode::Yolo, vec![]),
        Box::new(NoPrompt),
    )
    .unwrap();
    let result = agent.run("task", json!({})).await.unwrap();
    assert_eq!(result["exit_status"], "RepeatedFormatError");
}

#[tokio::test]
async fn confirm_exit_can_accept_a_new_task() {
    let submit = || action_message("printf 'COMPLETE_TASK_AND_SUBMIT_FINAL_OUTPUT\\nfinal\\n'");
    let calls = Arc::new(AtomicUsize::new(0));
    let mut agent = InteractiveAgent::new(
        model(vec![submit(), submit()]),
        env(),
        config(4),
        interactive(InteractiveMode::Confirm, vec![".*"]),
        Box::new(CountingPrompt {
            replies: vec!["follow up".into(), "".into()],
            calls: calls.clone(),
        }),
    )
    .unwrap();
    let result = agent.run("task", json!({})).await.unwrap();
    assert_eq!(result["exit_status"], "Submitted");
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn confirm_mode_prompts_for_non_whitelisted_action() {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut agent = InteractiveAgent::new(
        model(vec![action_message("rm -rf /tmp/does-not-exist")]),
        env(),
        config(2),
        interactive(InteractiveMode::Confirm, vec![]),
        Box::new(CountingPrompt {
            replies: vec!["".into()],
            calls: calls.clone(),
        }),
    )
    .unwrap();
    let _ = agent.run("task", json!({})).await;
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}
