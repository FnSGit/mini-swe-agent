use serde_json::{Map, Value, json};

const UNSET_KEY: &str = "__rust_anything_unset__";

/// Marker used to omit a CLI/config value during recursive merge.
pub fn unset() -> Value {
    json!({ UNSET_KEY: true })
}

fn is_unset(value: &Value) -> bool {
    value
        .as_object()
        .is_some_and(|map| map.len() == 1 && map.get(UNSET_KEY) == Some(&Value::Bool(true)))
}

fn merge_map(target: &mut Map<String, Value>, source: &Map<String, Value>) {
    for (key, value) in source {
        if is_unset(value) {
            continue;
        }
        match (target.get_mut(key), value) {
            (Some(Value::Object(existing)), Value::Object(incoming)) => {
                merge_map(existing, incoming)
            }
            (_, Value::Object(incoming)) => {
                let mut merged = Map::new();
                merge_map(&mut merged, incoming);
                target.insert(key.clone(), Value::Object(merged));
            }
            _ => {
                target.insert(key.clone(), value.clone());
            }
        }
    }
}

/// Merge dictionaries left-to-right, recursively merging objects and skipping `unset()`.
pub fn recursive_merge(values: &[Value]) -> Value {
    let mut result = Map::new();
    for value in values {
        if let Value::Object(map) = value {
            merge_map(&mut result, map);
        }
    }
    Value::Object(result)
}
