use minisweagent_rs::context::{
    ContextConfig, ContextInput, ContextKind, ContextManager, estimate_context_tokens,
    estimate_tokens, find_truncation_start,
};
use minisweagent_rs::model::{DeterministicModel, DeterministicModelConfig};
use minisweagent_rs::trajectory::Message;
use serde_json::{Map, json};

fn assistant_with_tokens(content: &str, tokens: u64) -> Message {
    let mut extra = Map::new();
    extra.insert(
        "response".into(),
        json!({"usage": {"total_tokens": tokens}}),
    );
    Message::new("assistant", json!(content)).with_extra(extra)
}

fn model(query_text_output: &str) -> DeterministicModel {
    DeterministicModel::new(DeterministicModelConfig {
        outputs: vec![],
        model_name: "deterministic".into(),
        cost_per_call: 1.0,
        context_window: 1000,
        query_text_output: query_text_output.into(),
        observation_template: String::new(),
        multimodal_regex: String::new(),
    })
    .unwrap()
}

fn manager(kind: ContextKind, threshold: f64, keep_ratio: f64) -> ContextManager {
    ContextManager::new(ContextConfig {
        kind,
        threshold,
        keep_ratio,
        ..Default::default()
    })
    .unwrap()
}

#[tokio::test]
async fn full_context_returns_every_message() {
    let messages = vec![
        Message::new("system", json!("s")),
        Message::new("user", json!("u")),
    ];
    let mut context = manager(ContextKind::Full, 0.9, 0.5);
    let result = context
        .prepare(
            ContextInput {
                messages: &messages,
                context_window: 10,
                template_vars: &json!({}),
            },
            &model("unused"),
        )
        .await
        .unwrap();
    assert_eq!(result.messages, messages);
    assert_eq!(context.serialize(), json!({}));
}

#[tokio::test]
async fn truncation_start_keeps_latest_turn_and_respects_budget() {
    let turn = |i: usize| {
        vec![
            Message::new("assistant", json!(format!("step {i} {}", "x".repeat(80)))),
            Message::new("tool", json!(format!("output {i} {}", "y".repeat(80)))),
        ]
    };
    let mut messages = vec![
        Message::new("system", json!("s")),
        Message::new("user", json!("task")),
    ];
    messages.extend(turn(1));
    messages.extend(turn(2));
    messages.extend(turn(3));
    let last_turn: i64 = messages[6..].iter().map(estimate_tokens).sum();
    let two_turns: i64 = messages[4..].iter().map(estimate_tokens).sum();
    assert_eq!(find_truncation_start(&messages, 2, 0), Some(6));
    assert_eq!(find_truncation_start(&messages, 2, last_turn), Some(6));
    assert_eq!(find_truncation_start(&messages, 2, two_turns), Some(4));
    assert_eq!(find_truncation_start(&messages, 2, 1_000_000_000), None);
    assert_eq!(find_truncation_start(&messages, 6, 0), None);
    assert_eq!(find_truncation_start(&messages, 0, 0), Some(6));
}

#[tokio::test]
async fn truncate_context_drops_oldest_turn_and_tracks_state() {
    let messages = vec![
        Message::new("system", json!("s")),
        Message::new("user", json!("task")),
        assistant_with_tokens(&format!("old {}", "x".repeat(500)), 950),
        Message::new("tool", json!(format!("old output {}", "y".repeat(500)))),
        assistant_with_tokens(&format!("new {}", "x".repeat(500)), 950),
        Message::new("tool", json!(format!("new output {}", "y".repeat(500)))),
    ];
    let mut context = manager(ContextKind::Truncate, 0.9, 0.1);
    let result = context
        .prepare(
            ContextInput {
                messages: &messages,
                context_window: 1000,
                template_vars: &json!({}),
            },
            &model("unused"),
        )
        .await
        .unwrap();
    assert!(result.truncated);
    assert_eq!(
        result.messages,
        vec![
            messages[0].clone(),
            messages[1].clone(),
            messages[4].clone(),
            messages[5].clone()
        ]
    );
    assert_eq!(
        context.serialize(),
        json!({"info": {"context": {"start": 4, "n_truncations": 1}}})
    );
}

#[tokio::test]
async fn compact_context_creates_summary_message_and_updates_start() {
    let messages = vec![
        Message::new("system", json!("s")),
        Message::new("user", json!("task")),
        assistant_with_tokens("work", 950),
        Message::new("tool", json!("output")),
    ];
    let mut context = manager(ContextKind::Compact, 0.9, 0.5);
    let result = context
        .prepare(
            ContextInput {
                messages: &messages,
                context_window: 1000,
                template_vars: &json!({"task": "task"}),
            },
            &model("summary"),
        )
        .await
        .unwrap();
    assert!(result.compacted);
    let summary = result.new_message.unwrap();
    assert_eq!(summary.role, "user");
    assert!(summary.content.as_str().unwrap().contains("summary"));
    assert_eq!(
        summary.extra["compaction"]["replaced_messages"],
        json!([2, 4])
    );
    assert_eq!(
        context.serialize(),
        json!({"info": {"context": {"start": 4, "n_compactions": 1}}})
    );

    let mut history = messages.clone();
    history.push(summary);
    history.push(assistant_with_tokens("more work", 950));
    history.push(Message::new("tool", json!("more output")));
    let second = context
        .prepare(
            ContextInput {
                messages: &history,
                context_window: 1000,
                template_vars: &json!({}),
            },
            &model("summary"),
        )
        .await
        .unwrap();
    assert!(second.compacted);
    assert_eq!(
        second.new_message.unwrap().extra["compaction"]["replaced_messages"],
        json!([4, 7])
    );
    assert_eq!(context.serialize()["info"]["context"]["n_compactions"], 2);
}

#[tokio::test]
async fn compact_context_skips_empty_summary() {
    let messages = vec![
        Message::new("system", json!("s")),
        Message::new("user", json!("task")),
        assistant_with_tokens("work", 950),
    ];
    let mut context = manager(ContextKind::Compact, 0.9, 0.5);
    let result = context
        .prepare(
            ContextInput {
                messages: &messages,
                context_window: 1000,
                template_vars: &json!({}),
            },
            &model(""),
        )
        .await
        .unwrap();
    assert!(!result.compacted);
    assert!(result.new_message.is_none());
    assert_eq!(context.serialize()["info"]["context"]["n_compactions"], 0);
}

#[test]
fn estimate_context_tokens_uses_last_response_usage() {
    let messages = vec![
        Message::new("system", json!("s")),
        assistant_with_tokens("work", 100),
        Message::new("tool", json!("some output")),
    ];
    let tokens = estimate_context_tokens(&messages).unwrap();
    assert!(tokens >= 100);
    assert!(tokens > 100);
}
