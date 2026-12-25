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
