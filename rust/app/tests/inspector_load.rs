use minisweagent_rs::inspector::load::{
    get_content_string, load_trajectory, messages_to_steps, sanitize_text,
};
use serde_json::{Value, json};
use std::path::PathBuf;

fn repo_path(path: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(path)
}

fn write_json(dir: &tempfile::TempDir, name: &str, value: &Value) -> PathBuf {
    let path = dir.path().join(name);
    std::fs::write(&path, serde_json::to_string(value).unwrap()).unwrap();
    path
}

#[test]
fn loads_list_and_messages_object_formats() {
    let simple = load_trajectory(&repo_path("local.traj.json")).unwrap();
    assert_eq!(simple.messages.len(), 6);
    assert_eq!(simple.steps.len(), 3);
    let swebench = load_trajectory(&repo_path("github_issue.traj.json")).unwrap();
    assert!(!swebench.messages.is_empty());
    let dir = tempfile::tempdir().unwrap();
    let path = write_json(
        &dir,
        "wrapped.traj.json",
        &json!({"messages": [{"role": "system", "content": "hello"}]}),
    );
    assert_eq!(load_trajectory(&path).unwrap().messages.len(), 1);
}

#[test]
fn groups_messages_into_steps_and_formats_tool_formats() {
    let messages = vec![
        json!({"role": "system", "content": "system"}),
        json!({"role": "user", "content": "task"}),
        json!({"role": "assistant", "content": "", "tool_calls": [
            {"id": "1", "function": {"name": "bash", "arguments": "{\"command\":\"ls -la\"}"}}
        ]}),
        json!({"role": "tool", "content": "{\"returncode\": 0, \"output\": \"file.txt\"}"}),
        json!({"type": "assistant", "output": [
            {"type": "message", "content": [{"type": "text", "text": "Let me check."}]},
            {"type": "function_call", "arguments": "{\"command\":\"pwd\"}"}
        ]}),
    ];
    let steps = messages_to_steps(&messages);
    assert_eq!(steps.len(), 2);
    assert_eq!(steps[0].len(), 2);
    assert_eq!(steps[1].len(), 3);
    let tool_text = get_content_string(&messages[2]);
    assert!(tool_text.contains("ls -la"));
    let obs_text = get_content_string(&messages[3]);
    assert!(obs_text.contains("<returncode>"));
    let response_text = get_content_string(&messages[4]);
    assert!(response_text.contains("Let me check."));
    assert!(response_text.contains("pwd"));
}

#[test]
fn strips_ansi_and_nul_control_characters() {
    assert_eq!(sanitize_text("\u{1b}[31mred\u{1b}[0m\u{0}ok"), "redok");
}

#[test]
fn malformed_and_empty_trajectories_are_handled() {
    let dir = tempfile::tempdir().unwrap();
    let bad = dir.path().join("bad.json");
    std::fs::write(&bad, "not json").unwrap();
    assert!(load_trajectory(&bad).is_err());
    let unknown = write_json(&dir, "unknown.json", &json!({"other": true}));
    assert!(load_trajectory(&unknown).is_err());
    let empty = write_json(&dir, "empty.json", &json!({"messages": []}));
    let trajectory = load_trajectory(&empty).unwrap();
    assert!(trajectory.messages.is_empty());
    assert!(trajectory.steps.is_empty());
}

#[test]
fn rejects_unrecognized_trajectory_format() {
    let dir = tempfile::tempdir().unwrap();
    let path = write_json(&dir, "bad.traj.json", &json!({"foo": 1}));
    let error = load_trajectory(&path).unwrap_err();
    assert!(
        error.to_string().contains("Unrecognized trajectory format"),
        "{error}"
    );
}
