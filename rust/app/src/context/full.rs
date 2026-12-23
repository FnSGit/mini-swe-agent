use crate::context::ContextResult;
use crate::trajectory::Message;

pub fn prepare(messages: &[Message]) -> ContextResult {
    ContextResult::unchanged(messages.to_vec())
}
