use anyhow::{Context, Result};
use serde_json::{Map, Value};

pub type JsonMap = Map<String, Value>;

/// One agent message. `extra` is the top-level `extra` object; `fields` holds any other
/// top-level keys while preserving their insertion order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Message {
    pub role: String,
    pub content: Value,
    pub extra: JsonMap,
    pub fields: JsonMap,
}

pub fn to_compact_json(value: &Value) -> String {
    let mut out = String::new();
    write_compact_value(value, &mut out);
    out
}

fn write_compact_value(value: &Value, out: &mut String) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(true) => out.push_str("true"),
        Value::Bool(false) => out.push_str("false"),
        Value::Number(number) => out.push_str(&number.to_string()),
        Value::String(text) => write_string(text, out),
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push_str(", ");
                }
                write_compact_value(item, out);
            }
            out.push(']');
        }
        Value::Object(map) => {
            out.push('{');
            for (index, (key, item)) in map.iter().enumerate() {
                if index > 0 {
                    out.push_str(", ");
                }
                write_string(key, out);
                out.push_str(": ");
                write_compact_value(item, out);
            }
            out.push('}');
        }
    }
}

fn write_string(text: &str, out: &mut String) {
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c if (c as u32) > 0x7e => {
                let code = c as u32;
                if code <= 0xffff {
                    out.push_str(&format!("\\u{code:04x}"));
                } else {
                    let adjusted = code - 0x10000;
                    let high = 0xd800 + (adjusted >> 10);
                    let low = 0xdc00 + (adjusted & 0x3ff);
                    out.push_str(&format!("\\u{high:04x}\\u{low:04x}"));
                }
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

impl Message {
    pub fn new(role: impl Into<String>, content: Value) -> Self {
        Self {
            role: role.into(),
            content,
            extra: JsonMap::new(),
            fields: JsonMap::new(),
        }
    }

    pub fn with_extra(mut self, extra: JsonMap) -> Self {
        self.extra = extra;
        self
    }

    pub fn exit_status(&self) -> Option<&str> {
        self.extra.get("exit_status").and_then(Value::as_str)
    }

    pub fn to_value(&self) -> Value {
        let mut map = JsonMap::new();
        map.insert("role".to_string(), Value::String(self.role.clone()));
        map.insert("content".to_string(), self.content.clone());
        for (key, value) in &self.fields {
            if key != "role" && key != "content" && key != "extra" {
                map.insert(key.clone(), value.clone());
            }
        }
        if !self.extra.is_empty() {
            map.insert("extra".to_string(), Value::Object(self.extra.clone()));
        }
        Value::Object(map)
    }

    pub fn from_value(value: Value) -> Result<Self> {
        let mut map = value
            .as_object()
            .cloned()
            .context("message must be a JSON object")?;
        let role = map
            .remove("role")
            .and_then(|value| value.as_str().map(str::to_string))
            .context("message is missing string role")?;
        let content = map.remove("content").unwrap_or(Value::Null);
        let extra = map
            .remove("extra")
            .and_then(|value| value.as_object().cloned())
            .unwrap_or_default();
        Ok(Self {
            role,
            content,
            extra,
            fields: map,
        })
    }
}
