use crate::{Message, ToolCall, ToolResult};

#[derive(Clone, Debug)]
pub enum AgentEvent {
    RunStarted { task: String },
    ModelRequest { message_count: usize },
    ModelResponse { message: Message },
    ToolCallStarted { call: ToolCall },
    ToolResult { call: ToolCall, result: ToolResult },
    MessageAdded { message: Message },
    RunFinished { status: String },
}

pub trait EventSink: Send + Sync {
    fn on_event(&self, event: &AgentEvent);
}

#[derive(Clone, Copy, Debug, Default)]
pub struct NoopEventSink;

impl EventSink for NoopEventSink {
    fn on_event(&self, _event: &AgentEvent) {}
}
