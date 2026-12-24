use minisweagent_rs::model::{DeterministicModel, DeterministicModelConfig, Model};
use minisweagent_rs::trajectory::Message;
use serde_json::json;

#[tokio::test]
async fn deterministic_model_returns_outputs_in_order_and_tracks_cost() {
    let model = DeterministicModel::new(DeterministicModelConfig {
        outputs: vec![
            Message::new("assistant", json!("first")),
            Message::new("assistant", json!("second")),
        ],
        model_name: "deterministic".into(),
        cost_per_call: 0.25,
        context_window: 42,
        query_text_output: "summary".into(),
        observation_template: "{{ output.returncode }}:{{ output.output }}".into(),
        multimodal_regex: String::new(),
    })
    .unwrap();
    assert_eq!(model.query(&[], &json!({})).await.unwrap().content, "first");
    assert_eq!(
        model.query(&[], &json!({})).await.unwrap().content,
        "second"
    );
    assert_eq!(model.context_window(), 42);
    assert_eq!(model.stats().lock().unwrap().calls, 2);
    assert_eq!(model.stats().lock().unwrap().cost, 0.5);
}

#[tokio::test]
async fn deterministic_model_formats_observation_messages() {
    let model = DeterministicModel::new(DeterministicModelConfig {
        outputs: vec![],
        model_name: "deterministic".into(),
        cost_per_call: 0.0,
        context_window: 100,
        query_text_output: "summary".into(),
        observation_template: "{{ output.returncode }}:{{ output.output }}".into(),
        multimodal_regex: String::new(),
    })
    .unwrap();
    let action_message =
        Message::new("assistant", json!("")).with_extra(serde_json::Map::from_iter([(
            "actions".into(),
            json!([{"command": "echo hi", "tool_call_id": "call_1"}]),
        )]));
    let outputs = vec![json!({"returncode": 0, "output": "hi\n", "exception_info": ""})];
    let messages = model.format_observation_messages(&action_message, &outputs, &json!({}));
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].role, "tool");
    assert_eq!(messages[0].content, "0:hi\n");
    assert_eq!(messages[0].fields["tool_call_id"], "call_1");
}
