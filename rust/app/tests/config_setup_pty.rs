use portable_pty::{CommandBuilder, PtySize, native_pty_system};
use regex::Regex;
use std::io::{Read, Write};
use std::sync::mpsc;
use std::time::Duration;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

#[tokio::test]
async fn interactive_setup_lists_sextant_models_and_persists_selection() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "data": [
                {"id": "nano", "tier": "nano", "context_window": 1000000},
                {"id": "prime", "tier": "prime", "context_window": 1048576},
                {"id": "GLM-5.3", "context_window": 1000000}
            ]
        })))
        .mount(&server)
        .await;

    let config = tempfile::tempdir().unwrap();
    let pty = native_pty_system()
        .openpty(PtySize {
            rows: 30,
            cols: 120,
            pixel_width: 0,
            pixel_height: 0,
        })
        .unwrap();
    let mut command = CommandBuilder::new(env!("CARGO_BIN_EXE_mini-swe-agent"));
    command.arg("config");
    command.arg("setup");
    command.env("MSWEA_GLOBAL_CONFIG_DIR", config.path());
    command.env("MSWEA_CONFIGURED", "true");
    command.env("MSWEA_SILENT_STARTUP", "1");
    command.env("SEXTANT_BASE_URL", server.uri());
    command.env("COLUMNS", "120");
    let mut child = pty.slave.spawn_command(command).unwrap();
    let mut reader = pty.master.try_clone_reader().unwrap();
    let mut writer = pty.master.take_writer().unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut buffer = Vec::new();
        let mut chunk = [0u8; 4096];
        while let Ok(count) = reader.read(&mut chunk) {
            if count == 0 {
                break;
            }
            buffer.extend_from_slice(&chunk[..count]);
            let _ = tx.send(String::from_utf8_lossy(&buffer).into_owned());
        }
    });

    let ansi = Regex::new(r"\x1b\[[0-?]*[ -/]*[@-~]").unwrap();
    let mut seen = String::new();
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while std::time::Instant::now() < deadline {
        if let Ok(snapshot) = rx.recv_timeout(Duration::from_millis(100)) {
            seen = snapshot;
        }
        if ansi.replace_all(&seen, "").contains("Select model") {
            break;
        }
    }
    let plain = ansi.replace_all(&seen, "").into_owned();
    assert!(
        plain.contains("Select model"),
        "setup did not show model menu: {seen:?}"
    );
    assert!(plain.contains("nano"), "model menu missing nano: {seen:?}");
    assert!(
        plain.contains("prime"),
        "model menu missing prime: {seen:?}"
    );

    writer.write_all(b"99\n").unwrap();
    writer.flush().unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while std::time::Instant::now() < deadline {
        if let Ok(snapshot) = rx.recv_timeout(Duration::from_millis(100)) {
            seen = snapshot;
        }
        let plain = ansi.replace_all(&seen, "").into_owned();
        if plain.contains("Invalid selection") && plain.matches("Select model").count() >= 2 {
            break;
        }
    }
    let plain = ansi.replace_all(&seen, "").into_owned();
    assert!(
        plain.contains("Invalid selection"),
        "invalid input was not rejected: {seen:?}"
    );

    writer.write_all(b"2\n").unwrap();
    writer.flush().unwrap();
    let status = child.wait().unwrap();
    assert!(
        status.success(),
        "setup exited with {status:?}; output: {plain}"
    );

    let env_file = config.path().join(".env");
    let saved = std::fs::read_to_string(env_file).unwrap();
    assert!(
        saved.contains("MSWEA_MODEL_NAME='prime'"),
        "saved config: {saved}"
    );
    assert!(
        saved.contains(&format!("SEXTANT_BASE_URL='{}'", server.uri())),
        "saved config: {saved}"
    );
    assert!(
        saved.contains("MSWEA_CONFIGURED='true'"),
        "saved config: {saved}"
    );
}

#[tokio::test]
async fn interactive_setup_falls_back_to_manual_model_when_sextant_is_unavailable() {
    let config = tempfile::tempdir().unwrap();
    let pty = native_pty_system()
        .openpty(PtySize {
            rows: 30,
            cols: 120,
            pixel_width: 0,
            pixel_height: 0,
        })
        .unwrap();
    let mut command = CommandBuilder::new(env!("CARGO_BIN_EXE_mini-swe-agent"));
    command.arg("config");
    command.arg("setup");
    command.env("MSWEA_GLOBAL_CONFIG_DIR", config.path());
    command.env("MSWEA_CONFIGURED", "true");
    command.env("MSWEA_SILENT_STARTUP", "1");
    command.env("SEXTANT_BASE_URL", "http://127.0.0.1:1");
    command.env_remove("MSWEA_MODEL_NAME");
    let mut child = pty.slave.spawn_command(command).unwrap();
    let mut reader = pty.master.try_clone_reader().unwrap();
    let mut writer = pty.master.take_writer().unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut buffer = Vec::new();
        let mut chunk = [0u8; 4096];
        while let Ok(count) = reader.read(&mut chunk) {
            if count == 0 {
                break;
            }
            buffer.extend_from_slice(&chunk[..count]);
            let _ = tx.send(String::from_utf8_lossy(&buffer).into_owned());
        }
    });

    let ansi = Regex::new(r"\x1b\[[0-?]*[ -/]*[@-~]").unwrap();
    let mut seen = String::new();
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while std::time::Instant::now() < deadline {
        if let Ok(snapshot) = rx.recv_timeout(Duration::from_millis(100)) {
            seen = snapshot;
        }
        if ansi.replace_all(&seen, "").contains("Sextant base URL") {
            break;
        }
    }
    assert!(
        ansi.replace_all(&seen, "").contains("Sextant base URL"),
        "setup did not ask for a custom URL: {seen:?}"
    );
    writer.write_all(b"\n").unwrap();
    writer.flush().unwrap();

    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while std::time::Instant::now() < deadline {
        if let Ok(snapshot) = rx.recv_timeout(Duration::from_millis(100)) {
            seen = snapshot;
        }
        if ansi.replace_all(&seen, "").contains("Model name:") {
            break;
        }
    }
    assert!(
        ansi.replace_all(&seen, "").contains("Model name:"),
        "setup did not fall back to manual model input: {seen:?}"
    );
    writer.write_all(b"manual-model\n").unwrap();
    writer.flush().unwrap();
    let status = child.wait().unwrap();
    assert!(
        status.success(),
        "setup exited with {status:?}; output: {seen:?}"
    );

    let saved = std::fs::read_to_string(config.path().join(".env")).unwrap();
    assert!(
        saved.contains("MSWEA_MODEL_NAME='manual-model'"),
        "saved config: {saved}"
    );
    assert!(
        saved.contains("SEXTANT_BASE_URL='http://127.0.0.1:1'"),
        "saved config: {saved}"
    );
}

#[tokio::test]
async fn first_mini_run_triggers_interactive_setup() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "data": [{"id": "nano", "tier": "nano", "context_window": 1000000}]
        })))
        .mount(&server)
        .await;

    let config = tempfile::tempdir().unwrap();
    let deterministic = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../reference/deterministic.yaml");
    let pty = native_pty_system()
        .openpty(PtySize {
            rows: 30,
            cols: 120,
            pixel_width: 0,
            pixel_height: 0,
        })
        .unwrap();
    let mut command = CommandBuilder::new(env!("CARGO_BIN_EXE_mini-swe-agent"));
    command.arg("mini");
    command.arg("-c");
    command.arg(deterministic);
    command.arg("-t");
    command.arg("1+1");
    command.arg("-y");
    command.arg("--exit-immediately");
    command.env("MSWEA_GLOBAL_CONFIG_DIR", config.path());
    command.env("MSWEA_SILENT_STARTUP", "1");
    command.env("SEXTANT_BASE_URL", server.uri());
    command.env_remove("MSWEA_CONFIGURED");
    command.env_remove("MSWEA_MODEL_NAME");
    let mut child = pty.slave.spawn_command(command).unwrap();
    let mut reader = pty.master.try_clone_reader().unwrap();
    let mut writer = pty.master.take_writer().unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut buffer = Vec::new();
        let mut chunk = [0u8; 4096];
        while let Ok(count) = reader.read(&mut chunk) {
            if count == 0 {
                break;
            }
            buffer.extend_from_slice(&chunk[..count]);
            let _ = tx.send(String::from_utf8_lossy(&buffer).into_owned());
        }
    });

    let ansi = Regex::new(r"\x1b\[[0-?]*[ -/]*[@-~]").unwrap();
    let mut seen = String::new();
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while std::time::Instant::now() < deadline {
        if let Ok(snapshot) = rx.recv_timeout(Duration::from_millis(100)) {
            seen = snapshot;
        }
        if ansi.replace_all(&seen, "").contains("Select model") {
            break;
        }
    }
    let plain = ansi.replace_all(&seen, "").into_owned();
    assert!(
        plain.contains("Select model"),
        "first run did not start setup: {seen:?}"
    );

    writer.write_all(b"1\n").unwrap();
    writer.flush().unwrap();
    let status = child.wait().unwrap();
    assert!(
        status.success(),
        "mini exited with {status:?}; output: {plain}"
    );

    let saved = std::fs::read_to_string(config.path().join(".env")).unwrap();
    assert!(
        saved.contains("MSWEA_MODEL_NAME='nano'"),
        "saved config: {saved}"
    );
    assert!(
        saved.contains("MSWEA_CONFIGURED='true'"),
        "saved config: {saved}"
    );
}
