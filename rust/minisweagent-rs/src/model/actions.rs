use crate::trajectory::{JsonMap, Message};
use anyhow::Result;
use minijinja::{Environment, UndefinedBehavior};
use serde_json::{Value, json};
use std::fmt;

pub const DEFAULT_OBSERVATION_TEMPLATE: &str = "{% if output.exception_info %}<exception>{{output.exception_info}}</exception>\n{% endif %}<returncode>{{output.returncode}}</returncode>\n<output>\n{{output.output}}</output>";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Action {
    pub command: String,
    pub tool_call_id: Option<String>,
}

#[derive(Clone, Debug)]
pub struct FormatError {
    pub message: String,
    pub cost: f64,
}

impl FormatError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            cost: 0.0,
        }
    }

    pub fn with_cost(mut self, cost: f64) -> Self {
        self.cost = cost;
        self
    }
}

impl fmt::Display for FormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for FormatError {}

pub fn bash_tool() -> Value {
    json!({
        "type": "function",
        "function": {
            "name": "bash",
            "description": "Execute a bash command",
            "parameters": {
                "type": "object",
                "properties": {
                    "command": {
                        "type": "string",
                        "description": "The bash command to execute"
                    }
                },
                "required": ["command"]
            }
        }
    })
}

pub fn parse_toolcall_actions(tool_calls: &[Value]) -> Result<Vec<Action>, FormatError> {
    if tool_calls.is_empty() {
        return Err(FormatError::new(
            "No tool calls found in the response. Every response MUST include at least one tool call.",
        ));
    }
    let mut actions = Vec::with_capacity(tool_calls.len());
    for tool_call in tool_calls {
        let function = tool_call.get("function").unwrap_or(&Value::Null);
        let name = function.get("name").and_then(Value::as_str).unwrap_or("");
        let arguments = function
            .get("arguments")
            .and_then(Value::as_str)
            .unwrap_or("");
        let parsed: Value = serde_json::from_str(arguments).map_err(|error| {
            FormatError::new(format!("Error parsing tool call arguments: {error}."))
        })?;
        let mut errors = Vec::new();
        if name != "bash" {
            errors.push(format!("Unknown tool '{name}'."));
        }
        let command = parsed.get("command").and_then(Value::as_str);
        if command.is_none() {
            errors.push("Missing 'command' argument in bash tool call.".to_string());
        }
        if !errors.is_empty() {
            return Err(FormatError::new(errors.join(" ")));
        }
        actions.push(Action {
            command: command.unwrap_or_default().to_string(),
            tool_call_id: tool_call
                .get("id")
                .and_then(Value::as_str)
                .map(str::to_string),
        });
    }
    Ok(actions)
}

pub fn actions_to_value(actions: &[Action]) -> Value {
    Value::Array(
        actions
            .iter()
            .map(|action| {
                let mut map = JsonMap::new();
                map.insert("command".into(), Value::String(action.command.clone()));
                if let Some(id) = &action.tool_call_id {
                    map.insert("tool_call_id".into(), Value::String(id.clone()));
                }
                Value::Object(map)
            })
            .collect(),
    )
}

pub fn format_observation_messages(
    message: &Message,
    outputs: &[Value],
    observation_template: &str,
    template_vars: &Value,
) -> Vec<Message> {
    let actions = message
        .extra
        .get("actions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut env = Environment::new();
    env.set_undefined_behavior(UndefinedBehavior::Strict);
    let _ = env.add_template_owned("observation", observation_template.to_string());
    let template = env.get_template("observation").ok();
    let mut results = Vec::with_capacity(actions.len());
    for (index, action) in actions.iter().enumerate() {
        let not_executed = json!({
            "output": "",
            "returncode": -1,
            "exception_info": "action was not executed"
        });
        let output = outputs.get(index).unwrap_or(&not_executed);
        let mut context = template_vars.as_object().cloned().unwrap_or_default();
        context.insert("output".into(), output.clone());
        let content = template
            .as_ref()
            .and_then(|template| template.render(Value::Object(context.clone())).ok())
            .unwrap_or_else(|| {
                let code = output
                    .get("returncode")
                    .and_then(Value::as_i64)
                    .unwrap_or(-1);
                let text = output.get("output").and_then(Value::as_str).unwrap_or("");
                format!("<returncode>{code}</returncode>\n<output>\n{text}</output>")
            });
        let mut extra = JsonMap::new();
        extra.insert(
            "raw_output".into(),
            output.get("output").cloned().unwrap_or_else(|| json!("")),
        );
        extra.insert(
            "returncode".into(),
            output.get("returncode").cloned().unwrap_or(Value::Null),
        );
        extra.insert(
            "timestamp".into(),
            json!(
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs_f64())
                    .unwrap_or(0.0)
            ),
        );
        extra.insert(
            "exception_info".into(),
            output.get("exception_info").cloned().unwrap_or(Value::Null),
        );
        if let Some(extra_fields) = output.get("extra").and_then(Value::as_object) {
            for (key, value) in extra_fields {
                extra.insert(key.clone(), value.clone());
            }
        }
        let mut fields = JsonMap::new();
        let role = if let Some(id) = action.get("tool_call_id").and_then(Value::as_str) {
            fields.insert("tool_call_id".into(), Value::String(id.to_string()));
            "tool"
        } else {
            "user"
        };
        let mut msg = Message::new(role, Value::String(content));
        msg.fields = fields;
        msg.extra = extra;
        results.push(msg);
    }
    results
}
