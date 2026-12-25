use crate::{FormatError, JsonMap, Message};
use async_trait::async_trait;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use crate::CancelToken;

#[derive(Clone, Debug, PartialEq)]
pub struct ToolCall {
    pub id: Option<String>,
    pub name: String,
    pub arguments: Value,
}

impl ToolCall {
    pub fn from_value(value: &Value) -> Result<Self, FormatError> {
        let function = value.get("function").unwrap_or(&Value::Null);
        let name = function
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let arguments = match function.get("arguments") {
            Some(Value::String(arguments)) => serde_json::from_str(arguments).map_err(|error| {
                FormatError::new(format!("Error parsing tool call arguments: {error}."))
            })?,
            Some(value) if !value.is_null() => value.clone(),
            _ => Value::Object(JsonMap::new()),
        };
        Ok(Self {
            id: value.get("id").and_then(Value::as_str).map(str::to_string),
            name,
            arguments,
        })
    }

    pub fn to_value(&self) -> Value {
        let mut function = JsonMap::new();
        function.insert("name".into(), Value::String(self.name.clone()));
        function.insert(
            "arguments".into(),
            Value::String(self.arguments.to_string()),
        );
        let mut value = JsonMap::new();
        if let Some(id) = &self.id {
            value.insert("id".into(), Value::String(id.clone()));
        }
        value.insert("function".into(), Value::Object(function));
        Value::Object(value)
    }
}

impl Message {
    pub fn tool_calls(&self) -> Result<Vec<ToolCall>, FormatError> {
        let Some(value) = self
            .extra
            .get("tool_calls")
            .or_else(|| self.fields.get("tool_calls"))
        else {
            return Ok(Vec::new());
        };
        let calls = value
            .as_array()
            .ok_or_else(|| FormatError::new("tool_calls must be an array"))?;
        if calls.is_empty() {
            return Ok(Vec::new());
        }
        parse_tool_calls(calls)
    }
}

pub fn parse_tool_calls(values: &[Value]) -> Result<Vec<ToolCall>, FormatError> {
    if values.is_empty() {
        return Err(FormatError::new(
            "No tool calls found in the response. Every response MUST include at least one tool call.",
        ));
    }
    values.iter().map(ToolCall::from_value).collect()
}

pub fn tool_calls_to_value(tool_calls: &[ToolCall]) -> Value {
    Value::Array(tool_calls.iter().map(ToolCall::to_value).collect())
}

#[derive(Clone, Debug)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
}

impl ToolSpec {
    pub fn from_openai_value(value: &Value) -> Option<Self> {
        let function = value.get("function")?;
        Some(Self {
            name: function.get("name")?.as_str()?.into(),
            description: function
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .into(),
            input_schema: function
                .get("parameters")
                .cloned()
                .unwrap_or_else(|| json!({"type": "object"})),
        })
    }

    pub fn to_openai_value(&self) -> Value {
        json!({
            "type": "function",
            "function": {
                "name": self.name,
                "description": self.description,
                "parameters": self.input_schema
            }
        })
    }

    pub fn to_anthropic_value(&self) -> Value {
        json!({
            "name": self.name,
            "description": self.description,
            "input_schema": self.input_schema
        })
    }

    pub fn to_responses_value(&self) -> Value {
        json!({
            "type": "function",
            "name": self.name,
            "description": self.description,
            "parameters": self.input_schema
        })
    }
}

#[derive(Clone, Debug, Default)]
pub struct ToolResult {
    pub output: String,
    pub returncode: i32,
    pub exception_info: String,
    pub submitted: Option<String>,
    pub metadata: Value,
}

impl ToolResult {
    pub fn to_value(&self) -> Value {
        let mut value = JsonMap::new();
        value.insert("output".into(), Value::String(self.output.clone()));
        value.insert("returncode".into(), Value::from(self.returncode));
        value.insert(
            "exception_info".into(),
            Value::String(self.exception_info.clone()),
        );
        if self.metadata.as_object().is_some_and(|map| !map.is_empty()) {
            value.insert("extra".into(), self.metadata.clone());
        }
        Value::Object(value)
    }
}

#[derive(Clone, Debug)]
pub struct ToolError(pub String);

impl ToolError {
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for ToolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ToolError {}

#[derive(Clone, Default)]
pub struct ToolContext {
    pub cwd: Option<PathBuf>,
    pub env: BTreeMap<String, String>,
    pub timeout: Option<Duration>,
    pub cancel: CancelToken,
}

#[async_trait]
pub trait Tool: Send + Sync {
    fn spec(&self) -> ToolSpec;
    fn validate(&self, _call: &ToolCall) -> Result<(), ToolError> {
        Ok(())
    }
    async fn execute(&self, call: &ToolCall, ctx: &ToolContext) -> Result<ToolResult, ToolError>;
}

#[derive(Default)]
pub struct ToolRegistry {
    tools: HashMap<String, Arc<dyn Tool>>,
}

impl ToolRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register<T: Tool + 'static>(&mut self, tool: T) {
        let spec = tool.spec();
        self.tools.insert(spec.name, Arc::new(tool));
    }

    pub fn register_arc(&mut self, tool: Arc<dyn Tool>) {
        let spec = tool.spec();
        self.tools.insert(spec.name, tool);
    }

    pub fn specs(&self) -> Vec<ToolSpec> {
        self.tools.values().map(|tool| tool.spec()).collect()
    }

    pub fn contains(&self, name: &str) -> bool {
        self.tools.contains_key(name)
    }

    pub fn validate(&self, call: &ToolCall) -> Result<(), ToolError> {
        let tool = self
            .tools
            .get(&call.name)
            .ok_or_else(|| ToolError::new(format!("Unknown tool '{}'.", call.name)))?;
        tool.validate(call)
    }

    pub async fn execute(
        &self,
        call: &ToolCall,
        ctx: &ToolContext,
    ) -> Result<ToolResult, ToolError> {
        let tool = self
            .tools
            .get(&call.name)
            .ok_or_else(|| ToolError::new(format!("Unknown tool '{}'.", call.name)))?;
        tool.execute(call, ctx).await
    }
}
