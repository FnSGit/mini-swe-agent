//! Adapter between reqwest responses and the shared [`llm_stream`] primitives.

pub use llm_stream::{
    AnthropicStreamAccumulator, OpenAiChatAccumulator, ResponsesStreamAccumulator, SseEvent,
    SseParser, TokenSink,
};

use anyhow::{Context, Result};
use reqwest::header::HeaderMap;

pub fn is_event_stream(headers: &HeaderMap) -> bool {
    headers
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.contains("text/event-stream"))
}

/// Reads an SSE response body, invoking `on_event` until it returns `true` or the stream ends.
pub async fn consume_sse(
    response: &mut reqwest::Response,
    mut on_event: impl FnMut(Option<&str>, &str) -> Result<bool>,
) -> Result<()> {
    let mut parser = SseParser::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .context("failed to read SSE stream")?
    {
        let (events, done) = parser.feed(&chunk).map_err(anyhow::Error::from)?;
        for event in events {
            if on_event(event.event.as_deref(), &event.data)? {
                return Ok(());
            }
        }
        if done {
            return Ok(());
        }
    }
    if let Some(event) = parser.flush()
        && on_event(event.event.as_deref(), &event.data)?
    {
        return Ok(());
    }
    Ok(())
}
