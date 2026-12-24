use minisweagent_rs::config::{get_config_from_spec, recursive_merge, unset};
use serde_json::json;
use std::io::Write;

#[test]
fn recursive_merge_matches_python_precedence_and_order() {
    let merged = recursive_merge(&[
        json!({"a": {"x": 1, "y": 2}, "list": [1, 2]}),
        json!({"a": {"y": 3, "z": 4}, "list": [9]}),
    ]);
    assert_eq!(merged, json!({"a": {"x": 1, "y": 3, "z": 4}, "list": [9]}));
}

#[test]
fn recursive_merge_preserves_explicit_zero_false_and_empty_string() {
    let merged = recursive_merge(&[
        json!({"zero": 1, "flag": true, "text": "x"}),
        json!({"zero": 0, "flag": false, "text": ""}),
    ]);
    assert_eq!(merged, json!({"zero": 0, "flag": false, "text": ""}));
}

#[test]
fn recursive_merge_skips_unset_at_all_depths() {
    let merged = recursive_merge(&[
        json!({"a": {"x": 1, "y": 2}, "keep": 1}),
        json!({"a": {"y": unset(), "z": 3}, "b": unset(), "keep": unset()}),
        json!({"nested": {"only": unset()}}),
    ]);
    assert_eq!(
        merged,
        json!({"a": {"x": 1, "y": 2, "z": 3}, "keep": 1, "nested": {}})
    );
}

#[test]
fn config_spec_parses_dotted_key_and_json_value() {
    assert_eq!(
        get_config_from_spec("model.model_kwargs.temperature=0.5").unwrap(),
        json!({"model": {"model_kwargs": {"temperature": 0.5}}})
    );
    assert_eq!(
        get_config_from_spec("agent.mode=confirm").unwrap(),
        json!({"agent": {"mode": "confirm"}})
    );
}

#[test]
fn config_spec_loads_yaml_file() {
    let mut file = tempfile::NamedTempFile::new().unwrap();
    writeln!(file, "agent:\n  step_limit: 7\nmodel:\n  model_name: prime").unwrap();
    let value = get_config_from_spec(file.path().to_str().unwrap()).unwrap();
    assert_eq!(
        value,
        json!({"agent": {"step_limit": 7}, "model": {"model_name": "prime"}})
    );
}
