use mini_swe_agent::trajectory::{
    AGENT_TYPE, DEFAULT_MODEL_TYPE, LOCAL_ENVIRONMENT_TYPE, Message, write_trajectory,
};
use serde_json::{Value, json};
use std::path::PathBuf;

fn repo_path(path: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../")
        .join(path)
}

#[test]
fn golden_trajectory_round_trips_byte_for_byte() {
    for name in ["local", "github_issue"] {
        let path = repo_path(&format!("tests/test_data/{name}.traj.json"));
        let original = std::fs::read_to_string(&path).unwrap();
        let value: Value = serde_json::from_str(&original).unwrap();
        let out = tempfile::NamedTempFile::new().unwrap();
        write_trajectory(out.path(), &value).unwrap();
        assert_eq!(
            std::fs::read_to_string(out.path()).unwrap(),
            original,
            "{name}"
        );
    }
}

#[test]
fn trajectory_json_escapes_non_ascii_like_python() {
    let value = json!({"text": "你好🙂", "keys": {"é": 1}});
    let out = tempfile::NamedTempFile::new().unwrap();
    write_trajectory(out.path(), &value).unwrap();
    let written = std::fs::read_to_string(out.path()).unwrap();
    assert!(
        written.contains(r#""text": "\u4f60\u597d\ud83d\ude42""#),
        "{written}"
    );
    assert!(written.contains(r#""\u00e9": 1"#), "{written}");
    assert!(!written.contains('你'));
}

#[test]
fn trajectory_json_preserves_object_insertion_order() {
    let value: Value = serde_json::from_str(r#"{"z":1,"a":2,"m":3}"#).unwrap();
    let out = tempfile::NamedTempFile::new().unwrap();
    write_trajectory(out.path(), &value).unwrap();
    assert_eq!(
        std::fs::read_to_string(out.path()).unwrap(),
        "{\n  \"z\": 1,\n  \"a\": 2,\n  \"m\": 3\n}"
    );
}

#[test]
fn legacy_type_constants_remain_python_dotted_paths() {
    assert_eq!(AGENT_TYPE, "minisweagent.agents.default.DefaultAgent");
    assert_eq!(
        DEFAULT_MODEL_TYPE,
        "minisweagent.models.litellm_model.LitellmModel"
    );
    assert_eq!(
        LOCAL_ENVIRONMENT_TYPE,
        "minisweagent.environments.local.LocalEnvironment"
    );
}

#[test]
fn message_round_trips_role_content_and_extra() {
    let message = Message::new("assistant", json!("hello"));
    let value = message.to_value();
    assert_eq!(value["role"], "assistant");
    assert_eq!(value["content"], "hello");
    let back = Message::from_value(value).unwrap();
    assert_eq!(back, message);
}
