use minisweagent_rs::model::{
    CostTracking, Model, ModelPricing, ProviderModel, ProviderModelConfig, ProviderProtocol,
    SharedModelStats,
};
use minisweagent_rs::trajectory::Message;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn stats() -> SharedModelStats {
    Arc::new(Mutex::new(Default::default()))
}

fn openai_tool_response() -> Value {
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

fn anthropic_tool_response() -> Value {
    json!({
        "id": "msg_1",
        "type": "message",
        "role": "assistant",
        "content": [
            {"type": "text", "text": "running"},
            {"type": "tool_use", "id": "toolu_1", "name": "bash", "input": {"command": "echo hi"}}
        ],
        "stop_reason": "tool_use",
        "usage": {"input_tokens": 10, "output_tokens": 5}
    })
}

#[tokio::test]
async fn openai_chat_sends_bearer_and_parses_tool_calls() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .and(header("authorization", "Bearer test-key"))
        .respond_with(ResponseTemplate::new(200).set_body_json(openai_tool_response()))
        .mount(&server)
        .await;
    let model = ProviderModel::new(
        ProviderModelConfig {
            protocol: ProviderProtocol::OpenAiChat,
            base_url: format!("{}/v1", server.uri()),
            model_name: "openai/gpt-4o".into(),
            model_kwargs: json!({"temperature": 0.0, "api_base": "ignored", "observation_template": "ignored"}),
            context_window: Some(64000),
            cost_tracking: CostTracking::Default,
            api_key: Some("test-key".into()),
            pricing: Some(ModelPricing { input: 1.0, output: 2.0, cache: 0.5 }),
            cost_per_call: None,
            thinking_level: Some(minisweagent_rs::model::ThinkingLevel::High),
        },
        stats(),
    )
    .unwrap();
    let messages = vec![
        Message::new("system", json!("sys")),
        Message::new("user", json!("hi")),
    ];
    let message = model
        .query(&messages, &json!({"max_tokens": 100}))
        .await
        .unwrap();
    assert_eq!(message.extra["actions"][0]["command"], "echo hi");
    assert_eq!(message.extra["actions"][0]["tool_call_id"], "call_1");
    assert!((message.extra["cost"].as_f64().unwrap() - 0.00002).abs() < 1e-12);

    let requests = server.received_requests().await.unwrap();
    let body: Value = serde_json::from_slice(&requests[0].body).unwrap();
    assert_eq!(body["model"], "gpt-4o");
    assert_eq!(body["temperature"], 0.0);
    assert_eq!(body["max_tokens"], 100);
    assert_eq!(body["reasoning_effort"], "high");
    assert_eq!(
        body["messages"][0],
        json!({"role": "system", "content": "sys"})
    );
    assert!(body["messages"][0].get("extra").is_none());
    assert!(body.get("api_base").is_none());
    assert!(body.get("observation_template").is_none());
    assert_eq!(body["tools"][0]["function"]["name"], "bash");
}

#[tokio::test]
async fn openai_chat_query_text_disables_tool_choice() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "choices": [{"message": {"role": "assistant", "content": "summary"}}],
            "usage": {"prompt_tokens": 1, "completion_tokens": 1}
        })))
        .mount(&server)
        .await;
    let model = ProviderModel::new(
        ProviderModelConfig {
            protocol: ProviderProtocol::OpenAiChat,
            base_url: server.uri(),
            model_name: "gpt-4o-mini".into(),
            model_kwargs: json!({}),
            context_window: Some(64000),
            cost_tracking: CostTracking::IgnoreErrors,
            api_key: None,
            pricing: None,
            cost_per_call: None,
            thinking_level: None,
        },
        stats(),
    )
    .unwrap();
    let message = model
        .query_text(&[Message::new("user", json!("summarize"))])
        .await
        .unwrap();
    assert_eq!(message.content, json!("summary"));
    assert_eq!(message.extra["cost"], 0.0);
    let requests = server.received_requests().await.unwrap();
    let body: Value = serde_json::from_slice(&requests[0].body).unwrap();
    assert_eq!(body["tool_choice"], "none");
    assert_eq!(body["model"], "gpt-4o-mini");
}

#[tokio::test]
async fn anthropic_messages_converts_history_tools_and_tool_use() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .and(header("x-api-key", "test-key"))
        .and(header("anthropic-version", "2023-06-01"))
        .respond_with(ResponseTemplate::new(200).set_body_json(anthropic_tool_response()))
        .mount(&server)
        .await;
    let model = ProviderModel::new(
        ProviderModelConfig {
            protocol: ProviderProtocol::AnthropicMessages,
            base_url: server.uri(),
            model_name: "anthropic/claude-sonnet-4-5-20250929".into(),
            model_kwargs: json!({"temperature": 0.0}),
            context_window: Some(200000),
            cost_tracking: CostTracking::Default,
            api_key: Some("test-key".into()),
            pricing: Some(ModelPricing {
                input: 1.0,
                output: 2.0,
                cache: 0.5,
            }),
            cost_per_call: None,
            thinking_level: None,
        },
        stats(),
    )
    .unwrap();
    let mut assistant = Message::new("assistant", json!("running"));
    assistant.fields.insert(
        "tool_calls".into(),
        json!([{
            "id": "toolu_0",
            "type": "function",
            "function": {"name": "bash", "arguments": "{\"command\":\"ls\"}"}
        }]),
    );
    let mut tool = Message::new("tool", json!("file.txt"));
    tool.fields.insert("tool_call_id".into(), json!("toolu_0"));
    let messages = vec![
        Message::new("system", json!("sys")),
        Message::new("user", json!("hi")),
        assistant,
        tool,
    ];
    let message = model.query(&messages, &json!({})).await.unwrap();
    assert_eq!(message.content, json!("running"));
    assert_eq!(message.extra["actions"][0]["command"], "echo hi");
    assert_eq!(message.extra["actions"][0]["tool_call_id"], "toolu_1");
    assert!((message.extra["cost"].as_f64().unwrap() - 0.00002).abs() < 1e-12);

    let requests = server.received_requests().await.unwrap();
    let body: Value = serde_json::from_slice(&requests[0].body).unwrap();
    assert_eq!(body["model"], "claude-sonnet-4-5-20250929");
    assert_eq!(body["max_tokens"], 4096);
    assert_eq!(body["system"], "sys");
    assert_eq!(body["temperature"], 0.0);
    assert_eq!(body["tools"][0]["name"], "bash");
    assert_eq!(
        body["tools"][0]["input_schema"]["required"],
        json!(["command"])
    );
    assert_eq!(
        body["messages"][0],
        json!({"role": "user", "content": "hi"})
    );
    assert_eq!(
        body["messages"][1],
        json!({
            "role": "assistant",
            "content": [
                {"type": "text", "text": "running"},
                {"type": "tool_use", "id": "toolu_0", "name": "bash", "input": {"command": "ls"}}
            ]
        })
    );
    assert_eq!(
        body["messages"][2],
        json!({
            "role": "user",
            "content": [{"type": "tool_result", "tool_use_id": "toolu_0", "content": "file.txt"}]
        })
    );
}

#[tokio::test]
async fn anthropic_query_text_omits_tools() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "content": [{"type": "text", "text": "summary"}],
            "usage": {"input_tokens": 1, "output_tokens": 1}
        })))
        .mount(&server)
        .await;
    let model = ProviderModel::new(
        ProviderModelConfig {
            protocol: ProviderProtocol::AnthropicMessages,
            base_url: server.uri(),
            model_name: "claude-sonnet-4-5-20250929".into(),
            model_kwargs: json!({}),
            context_window: Some(200000),
            cost_tracking: CostTracking::IgnoreErrors,
            api_key: None,
            pricing: None,
            cost_per_call: None,
            thinking_level: None,
        },
        stats(),
    )
    .unwrap();
    let message = model
        .query_text(&[Message::new("user", json!("summarize"))])
        .await
        .unwrap();
    assert_eq!(message.content, json!("summary"));
    let requests = server.received_requests().await.unwrap();
    let body: Value = serde_json::from_slice(&requests[0].body).unwrap();
    assert!(body.get("tools").is_none());
    assert_eq!(
        body["messages"][0],
        json!({"role": "user", "content": "summarize"})
    );
}

#[tokio::test]
async fn missing_pricing_errors_by_default() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(openai_tool_response()))
        .mount(&server)
        .await;
    let model = ProviderModel::new(
        ProviderModelConfig {
            protocol: ProviderProtocol::OpenAiChat,
            base_url: server.uri(),
            model_name: "gpt-4o".into(),
            model_kwargs: json!({}),
            context_window: None,
            cost_tracking: CostTracking::Default,
            api_key: None,
            pricing: None,
            cost_per_call: None,
            thinking_level: None,
        },
        stats(),
    )
    .unwrap();
    let error = model
        .query(&[Message::new("user", json!("hi"))], &json!({}))
        .await
        .unwrap_err();
    assert!(
        error.to_string().contains("no pricing configured"),
        "{error}"
    );
}

#[tokio::test]
async fn anthropic_thinking_level_uses_adaptive_effort_and_preserves_thinking_blocks() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "content": [
                {"type": "thinking", "thinking": "plan", "signature": "sig"},
                {"type": "text", "text": "running"},
                {"type": "tool_use", "id": "toolu_1", "name": "bash", "input": {"command": "echo hi"}}
            ],
            "stop_reason": "tool_use",
            "usage": {"input_tokens": 10, "output_tokens": 5}
        })))
        .mount(&server)
        .await;
    let model = ProviderModel::new(
        ProviderModelConfig {
            protocol: ProviderProtocol::AnthropicMessages,
            base_url: server.uri(),
            model_name: "claude-sonnet-4-5-20250929".into(),
            model_kwargs: json!({}),
            context_window: Some(200000),
            cost_tracking: CostTracking::IgnoreErrors,
            api_key: None,
            pricing: None,
            cost_per_call: None,
            thinking_level: Some(minisweagent_rs::model::ThinkingLevel::Medium),
        },
        stats(),
    )
    .unwrap();
    let assistant = model
        .query(&[Message::new("user", json!("hi"))], &json!({}))
        .await
        .unwrap();
    let mut tool = Message::new("tool", json!("file.txt"));
    tool.fields.insert("tool_call_id".into(), json!("toolu_1"));
    model
        .query(
            &[Message::new("user", json!("hi")), assistant, tool],
            &json!({}),
        )
        .await
        .unwrap();
    let requests = server.received_requests().await.unwrap();
    let first: Value = serde_json::from_slice(&requests[0].body).unwrap();
    assert_eq!(first["thinking"], json!({"type": "adaptive"}));
    assert_eq!(first["output_config"], json!({"effort": "medium"}));
    assert_eq!(first["max_tokens"], 4096);
    assert!(first.get("budget_tokens").is_none());
    let second: Value = serde_json::from_slice(&requests[1].body).unwrap();
    assert_eq!(second["messages"][1]["content"][0]["type"], "thinking");
    assert_eq!(second["messages"][1]["content"][0]["thinking"], "plan");
    assert_eq!(second["messages"][1]["content"][1]["type"], "text");
    assert_eq!(second["messages"][1]["content"][2]["type"], "tool_use");

    let off = ProviderModel::new(
        ProviderModelConfig {
            protocol: ProviderProtocol::AnthropicMessages,
            base_url: server.uri(),
            model_name: "claude-sonnet-4-5-20250929".into(),
            model_kwargs: json!({}),
            context_window: Some(200000),
            cost_tracking: CostTracking::IgnoreErrors,
            api_key: None,
            pricing: None,
            cost_per_call: None,
            thinking_level: Some(minisweagent_rs::model::ThinkingLevel::Off),
        },
        stats(),
    )
    .unwrap();
    off.query(&[Message::new("user", json!("hi"))], &json!({}))
        .await
        .unwrap();
    let requests = server.received_requests().await.unwrap();
    let off_body: Value = serde_json::from_slice(&requests[2].body).unwrap();
    assert_eq!(off_body["thinking"], json!({"type": "disabled"}));
    assert!(off_body.get("output_config").is_none());
}
#[tokio::test]
async fn openai_chat_sends_registry_tools_and_accepts_non_bash_calls() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "choices": [{
                "message": {
                    "role": "assistant",
                    "content": "",
                    "tool_calls": [{
                        "id": "call_echo",
                        "type": "function",
                        "function": {"name": "echo", "arguments": "{\"text\":\"hi\"}"}
                    }]
                },
                "finish_reason": "tool_calls"
            }],
            "usage": {"prompt_tokens": 1, "completion_tokens": 1}
        })))
        .mount(&server)
        .await;
    let model = ProviderModel::new(
        ProviderModelConfig {
            protocol: ProviderProtocol::OpenAiChat,
            base_url: format!("{}/v1", server.uri()),
            model_name: "gpt-4o-mini".into(),
            model_kwargs: json!({}),
            context_window: Some(64000),
            cost_tracking: CostTracking::IgnoreErrors,
            api_key: None,
            pricing: None,
            cost_per_call: None,
            thinking_level: None,
        },
        stats(),
    )
    .unwrap();
    let message = model
        .query_with_tools(
            &[Message::new("user", json!("hi"))],
            &[minisweagent_rs::ToolSpec {
                name: "echo".into(),
                description: "Echo text".into(),
                input_schema: json!({
                    "type": "object",
                    "properties": {"text": {"type": "string"}},
                    "required": ["text"]
                }),
            }],
            &json!({}),
        )
        .await
        .unwrap();
    assert_eq!(message.extra["tool_calls"][0]["function"]["name"], "echo");
    assert_eq!(message.extra["actions"], json!([]));
    let requests = server.received_requests().await.unwrap();
    let body: Value = serde_json::from_slice(&requests[0].body).unwrap();
    assert_eq!(body["tools"][0]["function"]["name"], "echo");
}
#[tokio::test]
async fn openai_chat_with_empty_registry_does_not_advertise_bash() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "choices": [{"message": {"role": "assistant", "content": "done"}}],
            "usage": {"prompt_tokens": 1, "completion_tokens": 1}
        })))
        .mount(&server)
        .await;
    let model = ProviderModel::new(
        ProviderModelConfig {
            protocol: ProviderProtocol::OpenAiChat,
            base_url: format!("{}/v1", server.uri()),
            model_name: "gpt-4o-mini".into(),
            model_kwargs: json!({}),
            context_window: Some(64000),
            cost_tracking: CostTracking::IgnoreErrors,
            api_key: None,
            pricing: None,
            cost_per_call: None,
            thinking_level: None,
        },
        stats(),
    )
    .unwrap();
    let _ = model
        .query_with_tools(&[Message::new("user", json!("hi"))], &[], &json!({}))
        .await;
    let requests = server.received_requests().await.unwrap();
    let body: Value = serde_json::from_slice(&requests[0].body).unwrap();
    assert_eq!(body["tools"], json!([]));
}
#[tokio::test]
async fn legacy_query_rejects_mixed_tool_batch_before_execution() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "choices": [{
                "message": {
                    "role": "assistant",
                    "content": "",
                    "tool_calls": [
                        {"id": "call_1", "function": {"name": "bash", "arguments": "{\"command\":\"echo hi\"}"}},
                        {"id": "call_2", "function": {"name": "missing", "arguments": "{}"}}
                    ]
                },
                "finish_reason": "tool_calls"
            }],
            "usage": {"prompt_tokens": 1, "completion_tokens": 1}
        })))
        .mount(&server)
        .await;
    let model = ProviderModel::new(
        ProviderModelConfig {
            protocol: ProviderProtocol::OpenAiChat,
            base_url: format!("{}/v1", server.uri()),
            model_name: "gpt-4o-mini".into(),
            model_kwargs: json!({}),
            context_window: Some(64000),
            cost_tracking: CostTracking::IgnoreErrors,
            api_key: None,
            pricing: None,
            cost_per_call: None,
            thinking_level: None,
        },
        stats(),
    )
    .unwrap();
    let error = model
        .query(&[Message::new("user", json!("hi"))], &json!({}))
        .await
        .unwrap_err();
    assert!(error.to_string().contains("Unknown tool 'missing'."));
}
