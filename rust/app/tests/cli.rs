use minisweagent_rs::cli::{MiniArgs, mini_command, parse_mini_args, run_mini};
use serde_json::Value;
use std::ffi::OsString;
use std::path::PathBuf;

fn args(values: &[&str]) -> Vec<OsString> {
    values.iter().map(OsString::from).collect()
}

#[test]
fn parses_short_and_long_options() {
    let parsed = parse_mini_args(&args(&[
        "mini",
        "-m",
        "prime",
        "--model-class",
        "litellm",
        "--base-url",
        "http://127.0.0.1:24080",
        "--thinking-level",
        "high",
        "--agent-class",
        "interactive",
        "--environment-class",
        "local",
        "-t",
        "Fix it",
        "-y",
        "-l",
        "0",
        "-c",
        "mini.yaml",
        "-c",
        "agent.mode=yolo",
        "-o",
        "out.json",
        "--exit-immediately",
        "--stream",
        "--parallel-tools",
        "--session",
        "session.json",
        "--resume",
        "resume.json",
    ]))
    .unwrap();
    assert_eq!(parsed.model_name.as_deref(), Some("prime"));
    assert_eq!(parsed.model_class.as_deref(), Some("litellm"));
    assert_eq!(parsed.base_url.as_deref(), Some("http://127.0.0.1:24080"));
    assert_eq!(parsed.thinking_level.as_deref(), Some("high"));
    assert_eq!(parsed.agent_class.as_deref(), Some("interactive"));
    assert_eq!(parsed.environment_class.as_deref(), Some("local"));
    assert_eq!(parsed.task.as_deref(), Some("Fix it"));
    assert!(parsed.yolo);
    assert_eq!(parsed.cost_limit, Some(0.0));
    assert_eq!(parsed.config_spec, vec!["mini.yaml", "agent.mode=yolo"]);
    assert_eq!(parsed.output, Some(PathBuf::from("out.json")));
    assert!(parsed.exit_immediately);
    assert!(parsed.stream);
    assert!(parsed.parallel_tools);
    assert_eq!(parsed.session, Some(PathBuf::from("session.json")));
    assert_eq!(parsed.resume, Some(PathBuf::from("resume.json")));
}

#[test]
fn rejects_unknown_options() {
    assert!(parse_mini_args(&args(&["mini", "--definitely-unknown"])).is_err());
    assert!(parse_mini_args(&args(&["mini", "--model-class"])).is_err());
}

#[test]
fn help_contains_expected_description() {
    let help = mini_command().render_help().to_string();
    assert!(help.contains("Run mini-SWE-agent in your local environment."));
    assert!(help.contains("--model"));
    assert!(help.contains("--config"));
}

#[tokio::test]
async fn non_local_environment_does_not_fall_back_to_local() {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("fake-docker");
    std::fs::write(&script, "#!/bin/sh\nexit 1\n").unwrap();
    let config = dir.path().join("docker.yaml");
    std::fs::write(
        &config,
        format!(
            "agent:\n  system_template: sys\n  instance_template: '{{{{task}}}}'\n  step_limit: 2\n  cost_limit: 10.0\n  mode: yolo\n  confirm_exit: false\n  context:\n    context_class: full\nmodel:\n  model_class: deterministic\n  model_name: deterministic\n  outputs:\n    - role: assistant\n      content: done\n      extra:\n        actions:\n          - command: echo COMPLETE_TASK_AND_SUBMIT_FINAL_OUTPUT\n        cost: 1.0\nenvironment:\n  environment_class: docker\n  image: img\n  executable: '{}'\n",
            script.display()
        ),
    )
    .unwrap();
    let error = run_mini(MiniArgs {
        model_name: None,
        model_class: None,
        base_url: None,
        thinking_level: None,
        agent_class: None,
        environment_class: None,
        task: Some("task".into()),
        yolo: true,
        cost_limit: None,
        config_spec: vec![config.display().to_string()],
        output: None,
        exit_immediately: true,
        stream: false,
        parallel_tools: false,
        session: None,
        resume: None,
    })
    .await
    .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("failed to start docker container")
    );
}

#[tokio::test]
async fn run_mini_executes_deterministic_config_and_writes_trajectory() {
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("traj.json");
    let config = dir.path().join("deterministic.yaml");
    std::fs::write(
        &config,
        "agent:\n  system_template: 'You are a helpful assistant.'\n  instance_template: 'Task: {{task}}'\n  step_limit: 5\n  cost_limit: 10.0\n  mode: yolo\n  confirm_exit: false\n  context:\n    context_class: full\nmodel:\n  model_class: deterministic\n  model_name: deterministic\n  cost_per_call: 1.0\n  context_window: 100000\n  outputs:\n    - role: assistant\n      content: 'Finishing the task.'\n      extra:\n        actions:\n          - command: 'echo COMPLETE_TASK_AND_SUBMIT_FINAL_OUTPUT'\n        cost: 1.0\nenvironment:\n  cwd: ''\n  env:\n    PAGER: cat\n  timeout: 10\n",
    )
    .unwrap();
    run_mini(MiniArgs {
        model_name: None,
        model_class: None,
        base_url: None,
        thinking_level: None,
        agent_class: None,
        environment_class: None,
        task: Some("Say hello".into()),
        yolo: true,
        cost_limit: None,
        config_spec: vec![config.display().to_string()],
        output: Some(output.clone()),
        exit_immediately: true,
        stream: false,
        parallel_tools: false,
        session: None,
        resume: None,
    })
    .await
    .unwrap();
    let value: Value = serde_json::from_str(&std::fs::read_to_string(output).unwrap()).unwrap();
    assert_eq!(value["info"]["exit_status"], "Submitted");
    assert_eq!(value["trajectory_format"], "mini-swe-agent-1.1");
}

#[tokio::test]
async fn base_url_override_reaches_sextant() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("x-sextant-provider", "p")
                .insert_header("x-sextant-model", "m")
                .set_body_json(serde_json::json!({
                    "choices": [{
                        "message": {
                            "role": "assistant",
                            "content": "running",
                            "tool_calls": [{
                                "id": "call_1",
                                "type": "function",
                                "function": {
                                    "name": "bash",
                                    "arguments": "{\"command\":\"echo COMPLETE_TASK_AND_SUBMIT_FINAL_OUTPUT\"}"
                                }
                            }]
                        },
                        "finish_reason": "tool_calls"
                    }],
                    "usage": {"prompt_tokens": 10, "completion_tokens": 5}
                })),
        )
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/admin/api/model-prices"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "prices": [{
                "provider": "p",
                "model": "m",
                "input": 1.0,
                "cache": 0.5,
                "output": 2.0,
                "currency": "USD"
            }]
        })))
        .mount(&server)
        .await;

    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("traj.json");
    let config = dir.path().join("sextant.yaml");
    std::fs::write(
        &config,
        "agent:\n  system_template: sys\n  instance_template: '{{task}}'\n  step_limit: 2\n  cost_limit: 10.0\n  mode: yolo\n  confirm_exit: false\n  context:\n    context_class: full\nmodel:\n  model_class: litellm\n  model_name: test-model\nenvironment:\n  cwd: ''\n  timeout: 10\n",
    )
    .unwrap();
    run_mini(MiniArgs {
        model_name: None,
        model_class: None,
        base_url: Some(server.uri()),
        thinking_level: None,
        agent_class: None,
        environment_class: None,
        task: Some("task".into()),
        yolo: true,
        cost_limit: None,
        config_spec: vec![config.display().to_string()],
        output: Some(output.clone()),
        exit_immediately: true,
        stream: false,
        parallel_tools: false,
        session: None,
        resume: None,
    })
    .await
    .unwrap();

    let requests = server.received_requests().await.unwrap();
    let body: Value = serde_json::from_slice(
        &requests
            .iter()
            .find(|r| r.url.path() == "/v1/chat/completions")
            .unwrap()
            .body,
    )
    .unwrap();
    assert_eq!(body["model"], "test-model");
    let value: Value = serde_json::from_str(&std::fs::read_to_string(output).unwrap()).unwrap();
    assert_eq!(value["info"]["config"]["model"]["base_url"], server.uri());
    assert_eq!(value["info"]["exit_status"], "Submitted");
}

#[tokio::test]
async fn openai_model_class_uses_direct_provider() {
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .and(header("authorization", "Bearer test-key"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "choices": [{
                "message": {
                    "role": "assistant",
                    "content": "running",
                    "tool_calls": [{
                        "id": "call_1",
                        "type": "function",
                        "function": {
                            "name": "bash",
                            "arguments": "{\"command\":\"echo COMPLETE_TASK_AND_SUBMIT_FINAL_OUTPUT\"}"
                        }
                    }]
                },
                "finish_reason": "tool_calls"
            }],
            "usage": {"prompt_tokens": 10, "completion_tokens": 5}
        })))
        .mount(&server)
        .await;

    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("traj.json");
    let config = dir.path().join("openai.yaml");
    std::fs::write(
        &config,
        "agent:\n  system_template: sys\n  instance_template: '{{task}}'\n  step_limit: 2\n  cost_limit: 10.0\n  mode: yolo\n  confirm_exit: false\n  context:\n    context_class: full\nmodel:\n  model_class: openai\n  model_name: test-model\n  api_key: test-key\n  pricing:\n    input: 1.0\n    output: 2.0\nenvironment:\n  cwd: ''\n  timeout: 10\n",
    )
    .unwrap();
    run_mini(MiniArgs {
        model_name: None,
        model_class: None,
        base_url: Some(server.uri()),
        thinking_level: Some("high".into()),
        agent_class: None,
        environment_class: None,
        task: Some("task".into()),
        yolo: true,
        cost_limit: None,
        config_spec: vec![config.display().to_string()],
        output: Some(output.clone()),
        exit_immediately: true,
        stream: false,
        parallel_tools: false,
        session: None,
        resume: None,
    })
    .await
    .unwrap();

    let requests = server.received_requests().await.unwrap();
    assert!(
        requests
            .iter()
            .all(|request| request.url.path() != "/admin/api/model-prices")
    );
    let chat = requests
        .iter()
        .find(|request| request.url.path() == "/v1/chat/completions")
        .unwrap();
    let body: Value = serde_json::from_slice(&chat.body).unwrap();
    assert_eq!(body["reasoning_effort"], "high");
    let value: Value = serde_json::from_str(&std::fs::read_to_string(output).unwrap()).unwrap();
    assert_eq!(value["info"]["config"]["model"]["protocol"], "openai");
    assert_eq!(value["info"]["config"]["model"]["thinking_level"], "high");
    assert_eq!(value["info"]["exit_status"], "Submitted");
}

#[tokio::test]
async fn model_protocol_anthropic_uses_direct_messages_api() {
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .and(header("x-api-key", "test-key"))
        .and(header("anthropic-version", "2023-06-01"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "content": [{
                "type": "tool_use",
                "id": "toolu_1",
                "name": "bash",
                "input": {"command": "echo COMPLETE_TASK_AND_SUBMIT_FINAL_OUTPUT"}
            }],
            "stop_reason": "tool_use",
            "usage": {"input_tokens": 10, "output_tokens": 5}
        })))
        .mount(&server)
        .await;

    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("traj.json");
    let config = dir.path().join("anthropic.yaml");
    std::fs::write(
        &config,
        "agent:\n  system_template: sys\n  instance_template: '{{task}}'\n  step_limit: 2\n  cost_limit: 10.0\n  mode: yolo\n  confirm_exit: false\n  context:\n    context_class: full\nmodel:\n  protocol: anthropic\n  model_name: test-claude\n  api_key: test-key\n  pricing:\n    input: 1.0\n    output: 2.0\nenvironment:\n  cwd: ''\n  timeout: 10\n",
    )
    .unwrap();
    run_mini(MiniArgs {
        model_name: None,
        model_class: None,
        base_url: Some(server.uri()),
        thinking_level: None,
        agent_class: None,
        environment_class: None,
        task: Some("task".into()),
        yolo: true,
        cost_limit: None,
        config_spec: vec![config.display().to_string()],
        output: Some(output.clone()),
        exit_immediately: true,
        stream: false,
        parallel_tools: false,
        session: None,
        resume: None,
    })
    .await
    .unwrap();

    let requests = server.received_requests().await.unwrap();
    assert!(
        requests
            .iter()
            .any(|request| request.url.path() == "/v1/messages")
    );
    let value: Value = serde_json::from_str(&std::fs::read_to_string(output).unwrap()).unwrap();
    assert_eq!(value["info"]["config"]["model"]["protocol"], "anthropic");
    assert_eq!(value["info"]["exit_status"], "Submitted");
}
