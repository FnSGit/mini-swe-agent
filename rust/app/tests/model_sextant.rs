use minisweagent_rs::model::{
    CostTracking, Model, ModelKind, SextantModel, SextantModelConfig, SharedModelStats,
    model_kind_from_class, parse_toolcall_actions,
};
use serde_json::json;
use std::sync::{Arc, Mutex};
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn stats() -> SharedModelStats {
    Arc::new(Mutex::new(Default::default()))
}

fn chat_response() -> serde_json::Value {
    json!({
        "choices": [{
            "message": {
                "role": "assistant",
                "content": "running",
                "tool_calls": [{
                    "id": "call_1",
                    "type": "function",
                    "function": {"name": "bash", "arguments": "{\"command\":\"echo hi\"}"}
                }]
            },
            "finish_reason": "tool_calls"
        }],
        "usage": {"prompt_tokens": 10, "completion_tokens": 5}
    })
}

fn price_response(currency: &str) -> serde_json::Value {
    json!({"prices": [{
        "provider": "p", "model": "m", "input": 1.0, "cache": 0.5,
        "output": 2.0, "currency": currency
    }]})
}

async fn model_for(server: &MockServer, cost_tracking: CostTracking) -> SextantModel {
    SextantModel::new(
        SextantModelConfig {
            base_url: server.uri(),
            model_name: "prime".into(),
            model_kwargs: json!({"temperature": 0.0}),
            context_window: None,
            cost_tracking,
            admin_token: Some("secret".into()),
            model_kind: ModelKind::Chat,
            thinking_level: None,
        },
        stats(),
    )
    .unwrap()
}

#[tokio::test]
async fn query_sends_verbatim_model_and_bash_tool_and_parses_actions() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("x-sextant-provider", "p")
                .insert_header("x-sextant-model", "m")
                .set_body_json(chat_response()),
        )
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/admin/api/model-prices"))
        .and(header("authorization", "Bearer secret"))
        .respond_with(ResponseTemplate::new(200).set_body_json(price_response("USD")))
        .mount(&server)
        .await;

    let model = model_for(&server, CostTracking::Default).await;
    let message = model
        .query(
            &[minisweagent_rs::trajectory::Message::new(
                "user",
                json!("hi"),
            )],
            &json!({}),
        )
        .await
        .unwrap();
    assert_eq!(message.role, "assistant");
    assert_eq!(message.content, json!("running"));
    assert_eq!(message.extra["actions"][0]["command"], "echo hi");
    assert_eq!(message.extra["actions"][0]["tool_call_id"], "call_1");
    assert!((message.extra["cost"].as_f64().unwrap() - 0.00002).abs() < 1e-12);
    let stats = model.stats();
    {
        let guard = stats.lock().unwrap();
        assert_eq!(guard.calls, 1);
        assert!((guard.cost - 0.00002).abs() < 1e-12);
    }

    let requests = server.received_requests().await.unwrap();
    let body: serde_json::Value = serde_json::from_slice(
        &requests
            .iter()
            .find(|r| r.url.path() == "/v1/chat/completions")
            .unwrap()
            .body,
    )
    .unwrap();
    assert_eq!(body["model"], "prime");
    assert_eq!(body["tools"][0]["function"]["name"], "bash");
    assert_eq!(body["temperature"], 0.0);
}

#[tokio::test]
async fn query_text_uses_tool_choice_none_and_returns_text() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("x-sextant-provider", "p")
                .insert_header("x-sextant-model", "m")
                .set_body_json(json!({
                    "choices": [{"message": {"role": "assistant", "content": "summary"}, "finish_reason": "stop"}],
                    "usage": {"prompt_tokens": 1, "completion_tokens": 1}
                })),
        )
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/admin/api/model-prices"))
        .respond_with(ResponseTemplate::new(200).set_body_json(price_response("USD")))
        .mount(&server)
        .await;
    let model = model_for(&server, CostTracking::Default).await;
    let message = model.query_text(&[]).await.unwrap();
    assert_eq!(message.content, "summary");
    let requests = server.received_requests().await.unwrap();
    let request = requests
        .iter()
        .find(|r| r.url.path() == "/v1/chat/completions")
        .unwrap();
    let body: serde_json::Value = serde_json::from_slice(&request.body).unwrap();
    assert_eq!(body["tool_choice"], "none");
}

#[tokio::test]
async fn missing_or_non_usd_price_is_error_or_zero_under_ignore_errors() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("x-sextant-provider", "p")
                .insert_header("x-sextant-model", "m")
                .set_body_json(chat_response()),
        )
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/admin/api/model-prices"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"prices": []})))
        .mount(&server)
        .await;
    let strict = model_for(&server, CostTracking::Default).await;
    assert!(strict.query(&[], &json!({})).await.is_err());
    let lenient = model_for(&server, CostTracking::IgnoreErrors).await;
    let message = lenient.query(&[], &json!({})).await.unwrap();
    assert_eq!(message.extra["cost"], 0.0);
}

#[tokio::test]
async fn context_window_is_resolved_from_models_endpoint() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "object": "list",
            "data": [{"id": "prime", "tier": "prime", "backends": [], "thinking_levels": [], "context_window": 12345}]
        })))
        .mount(&server)
        .await;
    let model = model_for(&server, CostTracking::Default).await;
    assert_eq!(model.resolve_context_window().await.unwrap(), 12345);
    assert_eq!(model.context_window(), 12345);
}

#[tokio::test]
async fn cached_tokens_are_not_billed_twice() {
    let server = MockServer::start().await;
    let mut response = chat_response();
    response["usage"] = json!({
        "prompt_tokens": 10,
        "completion_tokens": 5,
        "prompt_tokens_details": {"cached_tokens": 4}
    });
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("x-sextant-provider", "p")
                .insert_header("x-sextant-model", "m")
                .set_body_json(response),
        )
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/admin/api/model-prices"))
        .respond_with(ResponseTemplate::new(200).set_body_json(price_response("USD")))
        .mount(&server)
        .await;
    let model = model_for(&server, CostTracking::Default).await;
    let message = model.query(&[], &json!({})).await.unwrap();
    let expected = (6.0 * 1.0 + 4.0 * 0.5 + 5.0 * 2.0) / 1_000_000.0;
    assert!((message.extra["cost"].as_f64().unwrap() - expected).abs() < 1e-12);
}

#[tokio::test]
async fn responses_model_uses_responses_endpoint_and_parses_function_call() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/responses"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("x-sextant-provider", "p")
                .insert_header("x-sextant-model", "m")
                .set_body_json(json!({
                    "output": [
                        {"type": "message", "content": [{"type": "output_text", "text": "running"}]},
                        {"type": "function_call", "call_id": "call_1", "name": "bash", "arguments": "{\"command\":\"pwd\"}"}
                    ],
                    "usage": {"input_tokens": 10, "output_tokens": 5}
                })),
        )
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/admin/api/model-prices"))
        .respond_with(ResponseTemplate::new(200).set_body_json(price_response("USD")))
        .mount(&server)
        .await;
    let mut model = model_for(&server, CostTracking::Default).await;
    model.set_model_kind_for_test(ModelKind::Responses);
    let message = model.query(&[], &json!({})).await.unwrap();
    assert_eq!(message.extra["actions"][0]["command"], "pwd");
}

#[test]
fn legacy_model_classes_map_to_kinds() {
    assert_eq!(model_kind_from_class("litellm"), ModelKind::Chat);
    assert_eq!(
        model_kind_from_class("openrouter_response"),
        ModelKind::Responses
    );
    assert_eq!(
        model_kind_from_class("minisweagent.models.litellm_textbased_model.LitellmTextbasedModel"),
        ModelKind::Textbased
    );
    assert_eq!(
        model_kind_from_class("deterministic"),
        ModelKind::Deterministic
    );
}

#[test]
fn toolcall_parser_rejects_missing_or_unknown_tools() {
    let actions = parse_toolcall_actions(&[json!({
        "id": "call_1",
        "function": {"name": "bash", "arguments": "{\"command\":\"pwd\"}"}
    })])
    .unwrap();
    assert_eq!(actions[0].command, "pwd");
    assert!(parse_toolcall_actions(&[]).is_err());
    assert!(
        parse_toolcall_actions(&[json!({
            "id": "call_1", "function": {"name": "other", "arguments": "{}"}
        })])
        .is_err()
    );
}

#[tokio::test]
async fn thinking_level_is_sent_as_reasoning_effort_or_nested_reasoning() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("x-sextant-provider", "p")
                .insert_header("x-sextant-model", "m")
                .set_body_json(chat_response()),
        )
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/responses"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("x-sextant-provider", "p")
                .insert_header("x-sextant-model", "m")
                .set_body_json(json!({
                    "output": [
                        {"type": "message", "content": [{"type": "output_text", "text": "running"}]},
                        {"type": "function_call", "call_id": "call_1", "name": "bash", "arguments": "{\"command\":\"pwd\"}"}
                    ],
                    "usage": {"input_tokens": 10, "output_tokens": 5}
                })),
        )
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/admin/api/model-prices"))
        .respond_with(ResponseTemplate::new(200).set_body_json(price_response("USD")))
        .mount(&server)
        .await;
    let mut model = model_for(&server, CostTracking::Default).await;
    model.set_thinking_level_for_test(Some(minisweagent_rs::model::ThinkingLevel::High));
    model.query(&[], &json!({})).await.unwrap();
    let requests = server.received_requests().await.unwrap();
    let chat_body: serde_json::Value = serde_json::from_slice(
        &requests
            .iter()
            .find(|request| request.url.path() == "/v1/chat/completions")
            .unwrap()
            .body,
    )
    .unwrap();
    assert_eq!(chat_body["reasoning_effort"], "high");

    model.set_model_kind_for_test(ModelKind::Responses);
    model.query(&[], &json!({})).await.unwrap();
    let requests = server.received_requests().await.unwrap();
    let responses_body: serde_json::Value = serde_json::from_slice(
        &requests
            .iter()
            .find(|request| request.url.path() == "/v1/responses")
            .unwrap()
            .body,
    )
    .unwrap();
    assert_eq!(responses_body["reasoning"]["effort"], "high");
}
