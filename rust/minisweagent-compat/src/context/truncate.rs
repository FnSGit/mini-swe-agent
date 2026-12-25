use crate::context::{
    ContextInput, ContextManager, ContextResult, N_PRESERVED_MESSAGES, estimate_context_tokens,
    estimate_tokens, is_assistant_message, preserved_prefix,
};
use crate::trajectory::Message;

pub fn find_truncation_start(
    messages: &[Message],
    start: usize,
    budget_tokens: i64,
) -> Option<usize> {
    let start = start.max(N_PRESERVED_MESSAGES);
    let candidates: Vec<usize> = (start..messages.len())
        .filter(|index| is_assistant_message(&messages[*index]))
        .collect();
    if candidates.is_empty() {
        return None;
    }
    let mut cut = *candidates.last().expect("non-empty candidates");
    let mut kept_tokens: i64 = messages[cut..].iter().map(estimate_tokens).sum();
    for (prev, current) in candidates[..candidates.len() - 1]
        .iter()
        .rev()
        .zip(candidates[1..].iter().rev())
    {
        kept_tokens += messages[*prev..*current]
            .iter()
            .map(estimate_tokens)
            .sum::<i64>();
        if kept_tokens > budget_tokens {
            break;
        }
        cut = *prev;
    }
    (cut > start).then_some(cut)
}

pub fn prepare(manager: &mut ContextManager, input: &ContextInput<'_>) -> ContextResult {
    let messages = {
        let mut messages = preserved_prefix(input.messages);
        if manager.start < input.messages.len() {
            messages.extend(input.messages[manager.start..].iter().cloned());
        }
        messages
    };
    let tokens = estimate_context_tokens(&messages);
    let threshold = manager.config.threshold * input.context_window as f64;
    if tokens.is_none() || (tokens.unwrap() as f64) < threshold {
        return ContextResult::unchanged(messages);
    }
    let budget = (manager.config.keep_ratio * input.context_window as f64) as i64;
    let Some(new_start) = find_truncation_start(input.messages, manager.start, budget) else {
        return ContextResult::unchanged(messages);
    };
    if new_start <= manager.start {
        return ContextResult::unchanged(messages);
    }
    manager.start = new_start;
    manager.n_truncations += 1;
    let mut result = preserved_prefix(input.messages);
    result.extend(input.messages[manager.start..].iter().cloned());
    ContextResult {
        messages: result,
        new_message: None,
        summary_response: None,
        truncated: true,
        compacted: false,
    }
}
