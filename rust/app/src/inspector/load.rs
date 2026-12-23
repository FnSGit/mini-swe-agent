use anyhow::{Context, Result, bail};
use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Trajectory {
    pub path: PathBuf,
    pub messages: Vec<Value>,
    pub steps: Vec<Vec<Value>>,
}

pub fn load_trajectory(path: &Path) -> Result<Trajectory> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("failed to read trajectory {}", path.display()))?;
    let data: Value = serde_json::from_str(&text)
        .with_context(|| format!("failed to parse trajectory {}", path.display()))?;
    let messages = match data {
        Value::Array(messages) => messages,
        Value::Object(map) => map
            .get("messages")
            .and_then(Value::as_array)
            .cloned()
            .context("Unrecognized trajectory format")?,
        _ => bail!("Unrecognized trajectory format"),
    };
    let steps = messages_to_steps(&messages);
    Ok(Trajectory {
        path: path.to_path_buf(),
        messages,
        steps,
    })
}

pub fn messages_to_steps(messages: &[Value]) -> Vec<Vec<Value>> {
    let mut steps = Vec::new();
    let mut current = Vec::new();
    for message in messages {
        let has_actions = message
            .get("extra")
            .and_then(|extra| extra.get("actions"))
            .is_some_and(|actions| {
                !actions.is_null() && actions.as_array().is_none_or(|a| !a.is_empty())
            });
        if has_actions || message.get("role").and_then(Value::as_str) == Some("assistant") {
            steps.push(current);
            current = vec![message.clone()];
        } else {
            current.push(message.clone());
        }
    }
    if !current.is_empty() {
        steps.push(current);
    }
    steps
}

fn format_tool_call(args: &str) -> String {
    if let Ok(parsed) = serde_json::from_str::<Value>(args)
        && let Some(command) = parsed.get("command").and_then(Value::as_str)
    {
        return format!("```\n{command}\n```");
    }
    format!("```\n{args}\n```")
}

fn format_observation(content: &str) -> String {
    if let Ok(parsed) = serde_json::from_str::<Value>(content)
        && let Some(object) = parsed.as_object()
        && object.contains_key("returncode")
    {
        return object
            .iter()
            .map(|(key, value)| format!("<{key}>\n{}", value_to_display(value)))
            .collect::<Vec<_>>()
            .join("\n");
    }
    content.to_string()
}

fn value_to_display(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

pub fn get_content_string(message: &Value) -> String {
    let mut texts = Vec::new();
    if let Some(content) = message.get("content") {
        if let Some(text) = content.as_str() {
            texts.push(format_observation(text));
        } else if let Some(items) = content.as_array() {
            for item in items {
                match item.get("type").and_then(Value::as_str) {
                    Some("tool_use") => {
                        texts.push(format_tool_call(
                            &item
                                .get("input")
                                .cloned()
                                .unwrap_or_else(|| Value::Object(Default::default()))
                                .to_string(),
                        ));
                    }
                    Some("tool_result") => {
                        if let Some(text) = item.get("content").and_then(Value::as_str) {
                            texts.push(format_observation(text));
                        } else if let Some(parts) = item.get("content").and_then(Value::as_array) {
                            for part in parts {
                                if let Some(text) = part.get("text").and_then(Value::as_str) {
                                    texts.push(format_observation(text));
                                }
                            }
                        }
                    }
                    _ => {
                        if let Some(text) = item.get("text").and_then(Value::as_str) {
                            texts.push(text.to_string());
                        }
                    }
                }
            }
        }
    }
    if let Some(tool_calls) = message.get("tool_calls").and_then(Value::as_array) {
        for tool_call in tool_calls {
            if let Some(function) = tool_call.get("function") {
                let arguments = function
                    .get("arguments")
                    .and_then(Value::as_str)
                    .unwrap_or("{}");
                texts.push(format_tool_call(arguments));
            }
        }
    }
    if let Some(output) = message.get("output") {
        if let Some(text) = output.as_str() {
            texts.push(format_observation(text));
        } else if let Some(items) = output.as_array() {
            for item in items {
                match item.get("type").and_then(Value::as_str) {
                    Some("message") => {
                        if let Some(parts) = item.get("content").and_then(Value::as_array) {
                            for part in parts {
                                if let Some(text) = part.get("text").and_then(Value::as_str) {
                                    texts.push(text.to_string());
                                }
                            }
                        }
                    }
                    Some("function_call") => {
                        let arguments = item
                            .get("arguments")
                            .and_then(Value::as_str)
                            .unwrap_or("{}");
                        texts.push(format_tool_call(arguments));
                    }
                    _ => {}
                }
            }
        }
    }
    texts
        .into_iter()
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

pub fn sanitize_text(text: &str) -> String {
    let ansi = regex::Regex::new(r"\x1b\[[0-?]*[ -/]*[@-~]").expect("valid ANSI regex");
    let stripped = ansi.replace_all(text, "");
    stripped
        .chars()
        .filter(|ch| *ch == '\n' || *ch == '\r' || *ch == '\t' || (*ch as u32) >= 0x20)
        .collect()
}
