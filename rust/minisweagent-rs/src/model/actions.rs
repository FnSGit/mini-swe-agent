use crate::trajectory::{JsonMap, Message};
use anyhow::Result;
use minijinja::{Environment, UndefinedBehavior};
pub use minisweagent_core::FormatError;
use serde_json::{Value, json};

pub const DEFAULT_OBSERVATION_TEMPLATE: &str = "{% if output.exception_info %}<exception>{{output.exception_info}}</exception>\n{% endif %}<returncode>{{output.returncode}}</returncode>\n<output>\n{{output.output}}</output>";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Action {
    pub command: String,
    pub tool_call_id: Option<String>,
}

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

pub fn bash_tool_spec() -> minisweagent_core::ToolSpec {
    minisweagent_core::ToolSpec::from_openai_value(&bash_tool()).expect("bash tool schema is valid")
}

pub fn parse_tool_calls(
    tool_calls: &[Value],
) -> Result<Vec<minisweagent_core::ToolCall>, FormatError> {
    if tool_calls.is_empty() {
        return Err(FormatError::new(
            "No tool calls found in the response. Every response MUST include at least one tool call.",
        ));
    }
    tool_calls
        .iter()
        .map(minisweagent_core::ToolCall::from_value)
        .collect()
}

pub fn tool_calls_to_value(tool_calls: &[minisweagent_core::ToolCall]) -> Value {
    Value::Array(
        tool_calls
            .iter()
            .map(minisweagent_core::ToolCall::to_value)
            .collect(),
    )
}

pub fn actions_from_tool_calls(
    tool_calls: &[minisweagent_core::ToolCall],
) -> Result<Vec<Action>, FormatError> {
    let mut actions = Vec::with_capacity(tool_calls.len());
    for tool_call in tool_calls {
        let mut errors = Vec::new();
        if tool_call.name != "bash" {
            errors.push(format!("Unknown tool '{}'.", tool_call.name));
        }
        let command = tool_call.arguments.get("command").and_then(Value::as_str);
        if command.is_none() {
            errors.push("Missing 'command' argument in bash tool call.".to_string());
        }
        if !errors.is_empty() {
            return Err(FormatError::new(errors.join(" ")));
        }
        actions.push(Action {
            command: command.unwrap_or_default().to_string(),
            tool_call_id: tool_call.id.clone(),
        });
    }
    Ok(actions)
}

pub fn parse_toolcall_actions(tool_calls: &[Value]) -> Result<Vec<Action>, FormatError> {
    actions_from_tool_calls(&parse_tool_calls(tool_calls)?)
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
    let tool_calls = message
        .extra
        .get("tool_calls")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut env = Environment::new();
    env.set_undefined_behavior(UndefinedBehavior::Strict);
    let _ = env.add_template_owned("observation", observation_template.to_string());
    let template = env.get_template("observation").ok();
    let mut results = Vec::with_capacity(actions.len().max(tool_calls.len()));
    for index in 0..actions.len().max(tool_calls.len()) {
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
        let call_id = tool_calls
            .get(index)
            .and_then(|call| call.get("id"))
            .or_else(|| {
                actions
                    .get(index)
                    .and_then(|action| action.get("tool_call_id"))
            })
            .and_then(Value::as_str);
        let role = if let Some(id) = call_id {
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
