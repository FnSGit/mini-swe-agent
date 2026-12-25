use minijinja::{Environment, UndefinedBehavior};
pub use minisweagent_core::{FormatError, parse_tool_calls, tool_calls_to_value};
use minisweagent_core::{JsonMap, Message};
pub use minisweagent_providers::legacy::{
    Action, DEFAULT_OBSERVATION_TEMPLATE, actions_from_tool_calls, actions_to_value, bash_tool_spec,
};
use serde_json::{Value, json};

pub fn bash_tool() -> Value {
    bash_tool_spec().to_openai_value()
}

pub fn parse_toolcall_actions(tool_calls: &[Value]) -> anyhow::Result<Vec<Action>, FormatError> {
    actions_from_tool_calls(&parse_tool_calls(tool_calls)?)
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
                    .map(|duration| duration.as_secs_f64())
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
        let mut message = Message::new(role, Value::String(content));
        message.fields = fields;
        message.extra = extra;
        results.push(message);
    }
    results
}
