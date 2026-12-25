use minisweagent_core::{FormatError, Message, ToolCall, ToolSpec};
use serde_json::{Value, json};

pub const DEFAULT_OBSERVATION_TEMPLATE: &str = "{% if output.exception_info %}<exception>{{output.exception_info}}</exception>\n{% endif %}<returncode>{{output.returncode}}</returncode>\n<output>\n{{output.output}}</output>";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Action {
    pub command: String,
    pub tool_call_id: Option<String>,
}

pub fn bash_tool_spec() -> ToolSpec {
    ToolSpec {
        name: "bash".into(),
        description: "Execute a bash command".into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "command": {
                    "type": "string",
                    "description": "The bash command to execute"
                }
            },
            "required": ["command"]
        }),
    }
}

pub fn actions_from_tool_calls(tool_calls: &[ToolCall]) -> Result<Vec<Action>, FormatError> {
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

pub fn actions_to_value(actions: &[Action]) -> Value {
    Value::Array(
        actions
            .iter()
            .map(|action| {
                let mut value = json!({"command": action.command});
                if let Some(id) = &action.tool_call_id {
                    value["tool_call_id"] = Value::String(id.clone());
                }
                value
            })
            .collect(),
    )
}

pub fn normalize_legacy_actions(message: &mut Message) {
    if message.extra.contains_key("tool_calls") {
        return;
    }
    let Some(actions) = message.extra.get("actions").and_then(Value::as_array) else {
        return;
    };
    let calls = actions
        .iter()
        .map(|action| ToolCall {
            id: action
                .get("tool_call_id")
                .and_then(Value::as_str)
                .map(str::to_string),
            name: "bash".into(),
            arguments: json!({
                "command": action
                    .get("command")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
            }),
        })
        .collect::<Vec<_>>();
    message.extra.insert(
        "tool_calls".into(),
        minisweagent_core::tool_calls_to_value(&calls),
    );
}
