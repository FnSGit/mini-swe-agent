use crate::agent::{AgentConfig, DefaultAgent};
use crate::environment::Environment;
use crate::model::Model;
use crate::trajectory::{JsonMap, Message};
use anyhow::Result;
use regex::Regex;
use serde_json::{Value, json};
use std::io::{self, IsTerminal, Write};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InteractiveMode {
    Human,
    #[default]
    Confirm,
    Yolo,
}

impl InteractiveMode {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "human" => Some(Self::Human),
            "confirm" => Some(Self::Confirm),
            "yolo" => Some(Self::Yolo),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Human => "human",
            Self::Confirm => "confirm",
            Self::Yolo => "yolo",
        }
    }
}

#[derive(Clone, Debug)]
pub struct InteractiveConfig {
    pub mode: InteractiveMode,
    pub whitelist_actions: Vec<String>,
    pub confirm_exit: bool,
}

impl Default for InteractiveConfig {
    fn default() -> Self {
        Self {
            mode: InteractiveMode::Confirm,
            whitelist_actions: Vec::new(),
            confirm_exit: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PromptAction {
    Input(String),
    SwitchMode(InteractiveMode),
    Help,
    Multiline,
}

pub trait UserPrompt: Send {
    fn prompt(&mut self, message: &str) -> String;
    fn is_interactive(&self) -> bool;
}

pub struct StdinPrompt;

impl UserPrompt for StdinPrompt {
    fn prompt(&mut self, message: &str) -> String {
        print!("{message}");
        let _ = io::stdout().flush();
        let mut line = String::new();
        if io::stdin().read_line(&mut line).is_err() {
            return String::new();
        }
        line.trim_end_matches(['\r', '\n']).to_string()
    }

    fn is_interactive(&self) -> bool {
        io::stdin().is_terminal()
    }
}

pub struct InteractiveAgent<M: Model + 'static, E: Environment + 'static> {
    pub inner: DefaultAgent<M, E>,
    pub mode: InteractiveMode,
    pub whitelist_actions: Vec<String>,
    pub confirm_exit: bool,
    pub prompt: Box<dyn UserPrompt>,
}

impl<M: Model + 'static, E: Environment + 'static> InteractiveAgent<M, E> {
    pub fn new(
        model: M,
        env: E,
        mut config: AgentConfig,
        interactive_config: InteractiveConfig,
        prompt: Box<dyn UserPrompt>,
    ) -> Result<Self> {
        config.agent_type = crate::trajectory::INTERACTIVE_AGENT_TYPE.to_string();
        let mut extra = serde_json::Map::new();
        extra.insert("mode".into(), json!(interactive_config.mode.as_str()));
        extra.insert(
            "whitelist_actions".into(),
            json!(interactive_config.whitelist_actions),
        );
        extra.insert(
            "confirm_exit".into(),
            json!(interactive_config.confirm_exit),
        );
        config.extra_config = extra;
        Ok(Self {
            inner: DefaultAgent::new(model, env, config)?,
            mode: interactive_config.mode,
            whitelist_actions: interactive_config.whitelist_actions,
            confirm_exit: interactive_config.confirm_exit,
            prompt,
        })
    }

    pub fn should_ask_confirmation(&self, action: &str) -> bool {
        self.mode == InteractiveMode::Confirm
            && !self.whitelist_actions.iter().any(|pattern| {
                Regex::new(pattern).is_ok_and(|regex| {
                    regex
                        .find(action)
                        .is_some_and(|matched| matched.start() == 0)
                })
            })
    }

    pub fn handle_slash_command(&mut self, input: &str) -> PromptAction {
        match input.trim() {
            "/y" => {
                self.mode = InteractiveMode::Yolo;
                PromptAction::SwitchMode(self.mode)
            }
            "/c" => {
                self.mode = InteractiveMode::Confirm;
                PromptAction::SwitchMode(self.mode)
            }
            "/u" => {
                self.mode = InteractiveMode::Human;
                PromptAction::SwitchMode(self.mode)
            }
            "/h" => PromptAction::Help,
            "/m" => PromptAction::Multiline,
            other => PromptAction::Input(other.to_string()),
        }
    }

    pub fn interrupt(&mut self, message: &str) {
        let mut extra = JsonMap::new();
        extra.insert("interrupt_type".into(), json!("UserInterruption"));
        self.inner.add_messages(vec![
            Message::new("user", json!(format!("Interrupted by user: {message}")))
                .with_extra(extra),
        ]);
    }

    fn add_rejection(&mut self, comment: &str) {
        let mut extra = JsonMap::new();
        extra.insert("interrupt_type".into(), json!("UserRejection"));
        let content = if comment.is_empty() {
            "Commands not executed.".to_string()
        } else {
            format!(
                "Commands not executed. The user rejected your commands with the following message: {comment}"
            )
        };
        self.inner
            .add_messages(vec![Message::new("user", json!(content)).with_extra(extra)]);
    }

    fn ask_confirmation(&mut self, actions: &[Value]) -> bool {
        let commands: Vec<String> = actions
            .iter()
            .filter_map(|action| action.get("command").and_then(Value::as_str))
            .map(str::to_string)
            .collect();
        let prompt = format!(
            "Execute {} action(s)? [Enter] to confirm, type a comment to reject, /h for help\n> ",
            commands.len()
        );
        let reply = self.prompt.prompt(&prompt);
        match reply.trim() {
            "" | "/y" => true,
            "/u" => {
                self.mode = InteractiveMode::Human;
                self.add_rejection("Commands not executed. Switching to human mode");
                false
            }
            comment => {
                self.add_rejection(comment);
                false
            }
        }
    }

    fn human_message(&mut self) -> Option<Message> {
        let input = self.prompt.prompt("> ");
        match self.handle_slash_command(&input) {
            PromptAction::SwitchMode(_) => None,
            PromptAction::Help => {
                println!(
                    "Current mode: {:?}\n/y yolo\n/c confirmation\n/u human\n/m multiline comment",
                    self.mode
                );
                None
            }
            PromptAction::Multiline => {
                let mut command = self.prompt.prompt("> ");
                if command.trim().is_empty() {
                    return None;
                }
                command.push('\n');
                Some(self.user_command_message(&command))
            }
            PromptAction::Input(command) => {
                if command.trim().is_empty() {
                    None
                } else {
                    Some(self.user_command_message(&command))
                }
            }
        }
    }

    fn user_command_message(&mut self, command: &str) -> Message {
        let mut extra = JsonMap::new();
        extra.insert("actions".into(), json!([{"command": command}]));
        let message = Message::new(
            "user",
            json!(format!("User command: \n```bash\n{command}\n```")),
        )
        .with_extra(extra);
        self.inner.add_messages(vec![message.clone()]);
        message
    }

    pub fn set_stream_sink(&mut self, sink: Box<dyn crate::agent::StreamSink>) {
        self.inner.set_stream_sink(sink);
    }

    pub async fn run(&mut self, task: &str, extra_vars: Value) -> Result<Value> {
        let _ = self.inner.model.resolve_context_window().await;
        self.inner.start(task, extra_vars)?;
        self.run_loop().await
    }

    pub async fn resume(&mut self, path: &std::path::Path) -> Result<Value> {
        self.inner.load_session(path)?;
        let _ = self.inner.model.resolve_context_window().await;
        if self.inner.phase == crate::agent::SessionPhase::Finished {
            return Ok(self
                .inner
                .messages
                .last()
                .map(|message| Value::Object(message.extra.clone()))
                .unwrap_or_else(|| json!({})));
        }
        if self.inner.phase == crate::agent::SessionPhase::AwaitingTools
            && let Some(message) = self
                .inner
                .messages
                .iter()
                .rev()
                .find(|message| message.role == "assistant")
                .cloned()
        {
            let actions = message
                .extra
                .get("actions")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let rejected = self.mode == InteractiveMode::Confirm
                && actions.iter().any(|action| {
                    action
                        .get("command")
                        .and_then(Value::as_str)
                        .is_some_and(|command| self.should_ask_confirmation(command))
                })
                && !self.ask_confirmation(&actions);
            if !rejected {
                if let Err(error) = self.inner.execute_actions(message).await {
                    self.inner.handle_step_error(error)?;
                }
            } else {
                self.inner.phase = crate::agent::SessionPhase::Running;
            }
            self.inner
                .save(self.inner.config.output_path.as_deref(), json!({}))?;
            if self.inner.messages.last().is_some_and(|m| m.role == "exit") {
                return Ok(Value::Object(
                    self.inner.messages.last().unwrap().extra.clone(),
                ));
            }
        }
        self.run_loop().await
    }

    async fn run_loop(&mut self) -> Result<Value> {
        loop {
            let message = if self.mode == InteractiveMode::Human {
                match self.human_message() {
                    Some(message) => message,
                    None => continue,
                }
            } else {
                let message = match self.inner.query().await {
                    Ok(message) => message,
                    Err(error) => {
                        self.inner.handle_step_error(error)?;
                        self.inner
                            .save(self.inner.config.output_path.as_deref(), json!({}))?;
                        if self.inner.messages.last().is_some_and(|m| m.role == "exit") {
                            break;
                        }
                        continue;
                    }
                };
                if message.role == "exit" {
                    self.inner
                        .save(self.inner.config.output_path.as_deref(), json!({}))?;
                    break;
                }
                message
            };
            if message.role == "exit" {
                self.inner
                    .save(self.inner.config.output_path.as_deref(), json!({}))?;
                break;
            }
            let actions = message
                .extra
                .get("actions")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            if self.mode == InteractiveMode::Confirm
                && actions.iter().any(|action| {
                    action
                        .get("command")
                        .and_then(Value::as_str)
                        .is_some_and(|command| self.should_ask_confirmation(command))
                })
                && !self.ask_confirmation(&actions)
            {
                self.inner.phase = crate::agent::SessionPhase::Running;
                self.inner
                    .save(self.inner.config.output_path.as_deref(), json!({}))?;
                continue;
            }
            if let Err(error) = self.inner.execute_actions(message).await {
                self.inner.handle_step_error(error)?;
                self.inner
                    .save(self.inner.config.output_path.as_deref(), json!({}))?;
                if self.inner.messages.last().is_some_and(|m| m.role == "exit") {
                    break;
                }
                continue;
            }
            self.inner
                .save(self.inner.config.output_path.as_deref(), json!({}))?;
            if self.inner.messages.last().is_some_and(|m| m.role == "exit") {
                if self.confirm_exit && self.prompt.is_interactive() {
                    let reply = self
                        .prompt
                        .prompt("Agent wants to finish. Type new task or Enter to quit\n> ")
                        .trim()
                        .to_string();
                    if !reply.is_empty() {
                        self.inner.messages.pop();
                        let mut extra = JsonMap::new();
                        extra.insert("interrupt_type".into(), json!("UserNewTask"));
                        self.inner.add_messages(vec![
                            Message::new(
                                "user",
                                json!(format!("The user added a new task: {reply}")),
                            )
                            .with_extra(extra),
                        ]);
                        self.inner.phase = crate::agent::SessionPhase::Running;
                        self.inner
                            .save(self.inner.config.output_path.as_deref(), json!({}))?;
                        continue;
                    }
                }
                break;
            }
        }
        Ok(self
            .inner
            .messages
            .last()
            .map(|message| Value::Object(message.extra.clone()))
            .unwrap_or_else(|| json!({})))
    }
}
