use async_trait::async_trait;
use minisweagent_core::{
    Action, AgentRuntime, ContextInput, ContextPolicy, ContextResult, Environment, ExecOptions,
    ExecutionOutput, Message, Model, RunConfig, Tool, ToolCall, ToolContext, ToolError,
    ToolRegistry, ToolResult, ToolSpec,
};
use serde_json::{Value, json};
use std::sync::Mutex;

struct EchoTool;

#[async_trait]
impl Tool for EchoTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "echo".into(),
            description: "Echo text".into(),
            input_schema: json!({
                "type": "object",
                "properties": {"text": {"type": "string"}},
                "required": ["text"]
            }),
        }
    }

    async fn execute(&self, call: &ToolCall, _ctx: &ToolContext) -> Result<ToolResult, ToolError> {
        Ok(ToolResult {
            output: call.arguments["text"].as_str().unwrap_or_default().into(),
            returncode: 0,
            exception_info: String::new(),
            submitted: None,
            metadata: json!({}),
        })
    }
}

struct UnusedEnvironment;

#[async_trait]
impl Environment for UnusedEnvironment {
    async fn execute(&self, _action: &Action, _options: &ExecOptions) -> ExecutionOutput {
        ExecutionOutput::success(String::new(), 0)
    }

    fn get_template_vars(&self) -> Value {
        json!({})
    }

    fn serialize(&self) -> Value {
        json!({})
    }
}

struct DemoModel(Mutex<u32>);

#[async_trait]
impl Model for DemoModel {
    async fn query(&self, _messages: &[Message], _kwargs: &Value) -> anyhow::Result<Message> {
        let mut calls = self.0.lock().unwrap();
        *calls += 1;
        let mut extra = serde_json::Map::new();
        if *calls == 1 {
            extra.insert(
                "tool_calls".into(),
                json!([{
                    "id": "call_1",
                    "function": {"name": "echo", "arguments": "{\"text\":\"hello from core\"}"}
                }]),
            );
            Ok(Message::new("assistant", json!("")).with_extra(extra))
        } else {
            extra.insert("exit_status".into(), json!("EndTurn"));
            extra.insert("submission".into(), json!(""));
            Ok(Message::new("exit", json!("done")).with_extra(extra))
        }
    }

    async fn query_text(&self, _messages: &[Message]) -> anyhow::Result<Message> {
        Ok(Message::new("assistant", json!("summary")))
    }

    fn context_window(&self) -> usize {
        128_000
    }

    fn get_template_vars(&self) -> Value {
        json!({})
    }

    fn serialize(&self) -> Value {
        json!({})
    }
}

struct FullContext;

#[async_trait]
impl ContextPolicy for FullContext {
    async fn prepare(
        &mut self,
        input: ContextInput<'_>,
        _model: &dyn Model,
    ) -> anyhow::Result<ContextResult> {
        Ok(ContextResult::unchanged(input.messages.to_vec()))
    }

    fn serialize(&self) -> Value {
        json!({})
    }
}

struct PlainRenderer;

impl minisweagent_core::TemplateRenderer for PlainRenderer {
    fn render(&self, template: &str, _vars: &Value) -> anyhow::Result<String> {
        Ok(template.to_string())
    }
}

struct PlainFormatter;

impl minisweagent_core::ObservationFormatter for PlainFormatter {
    fn format(&self, _message: &Message, results: &[ToolResult], _vars: &Value) -> Vec<Message> {
        results
            .iter()
            .map(|result| Message::new("user", json!(result.output.clone())))
            .collect()
    }
}

pub async fn run_example() -> anyhow::Result<Value> {
    let mut tools = ToolRegistry::new();
    tools.register(EchoTool);
    let mut runtime = AgentRuntime::builder(
        std::sync::Arc::new(DemoModel(Mutex::new(0))),
        std::sync::Arc::new(UnusedEnvironment),
    )
    .tools(tools)
    .context(Box::new(FullContext))
    .renderer(std::sync::Arc::new(PlainRenderer))
    .formatter(std::sync::Arc::new(PlainFormatter))
    .config(RunConfig::default())
    .build()?;
    runtime.run("demo", json!({})).await
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let outcome = run_example().await?;
    println!("{}", outcome);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn core_embedding_executes_custom_tool() {
        let outcome = run_example().await.unwrap();
        assert_eq!(outcome["exit_status"], "EndTurn");
    }
}
