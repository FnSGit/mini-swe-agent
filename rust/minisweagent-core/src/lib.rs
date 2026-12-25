//! Minimal, embeddable agent runtime.

pub mod cancel;
pub mod context;
pub mod environment;
pub mod error;
pub mod event;
pub mod limits;
pub mod message;
pub mod model;
pub mod runtime;
pub mod stream;
pub mod template;
pub mod tool;

pub use cancel::{CancelToken, Cancelled};
pub use context::{
    CHARS_PER_TOKEN, CompactContext, ContextInput, ContextPolicy, ContextResult,
    DEFAULT_PROMPT_TEMPLATE, DEFAULT_SUMMARY_TEMPLATE, FullContext, N_PRESERVED_MESSAGES,
    TruncateContext, estimate_context_tokens, estimate_tokens, find_truncation_start,
    get_total_tokens, is_assistant_message, preserved_prefix,
};
pub use environment::{Action, Environment, ExecOptions, ExecutionOutput};
pub use error::FormatError;
pub use event::{AgentEvent, EventSink, NoopEventSink};
pub use limits::{RunLimits, RunPhase, RunState, StandardLimits};
pub use message::{JsonMap, Message, to_compact_json};
pub use model::Model;
pub use runtime::{AgentRuntime, ObservationFormatter, RunConfig};
pub use stream::StreamSink;
pub use template::TemplateRenderer;
pub use tool::{
    Tool, ToolCall, ToolContext, ToolError, ToolRegistry, ToolResult, ToolSpec, parse_tool_calls,
    tool_calls_to_value,
};
