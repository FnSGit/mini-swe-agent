use anyhow::{Context, Result, bail};
use serde_json::Value;
use std::path::Path;

pub fn load_instances(dataset: &str, split: &str) -> Result<Vec<Value>> {
    let path = Path::new(dataset);
    if path.exists() {
        return load_local_instances(path);
    }
    load_hf_instances(dataset, split)
}

pub fn load_local_instances(path: &Path) -> Result<Vec<Value>> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("failed to read dataset {}", path.display()))?;
    match path.extension().and_then(|ext| ext.to_str()) {
        Some("jsonl") | Some("ndjson") => text
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(|line| serde_json::from_str(line).context("invalid JSONL dataset row"))
            .collect(),
        Some("json") => {
            let value: Value = serde_json::from_str(&text).context("invalid JSON dataset")?;
            match value {
                Value::Array(rows) => Ok(rows),
                Value::Object(map) => {
                    if let Some(Value::Array(rows)) = map.get("instances") {
                        Ok(rows.clone())
                    } else {
                        Ok(vec![Value::Object(map)])
                    }
                }
                _ => bail!("JSON dataset must be an array or object"),
            }
        }
        Some("parquet") => bail!(
            "local parquet datasets are not supported without an Arrow reader; use Hugging Face datasets-server or JSON/JSONL"
        ),
        _ => bail!("unsupported dataset format: {}", path.display()),
    }
}

fn load_hf_instances(dataset: &str, split: &str) -> Result<Vec<Value>> {
    let client = reqwest::blocking::Client::new();
    let mut instances = Vec::new();
    let mut offset = 0usize;
    loop {
        let mut url = url::Url::parse("https://datasets-server.huggingface.co/rows")?;
        url.query_pairs_mut()
            .append_pair("dataset", dataset)
            .append_pair("config", "default")
            .append_pair("split", split)
            .append_pair("offset", &offset.to_string())
            .append_pair("length", "100");
        let response = client
            .get(url)
            .send()
            .with_context(|| format!("failed to load Hugging Face dataset {dataset}"))?;
        let status = response.status();
        let text = response.text()?;
        if !status.is_success() {
            bail!("Hugging Face datasets-server returned HTTP {status}: {text}");
        }
        let value: Value = serde_json::from_str(&text)?;
        let rows = value
            .get("rows")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if rows.is_empty() {
            break;
        }
        for row in &rows {
            if let Some(instance) = row.get("row") {
                instances.push(instance.clone());
            }
        }
        offset += rows.len();
        if let Some(total) = value.get("num_rows_total").and_then(Value::as_u64) {
            if offset as u64 >= total {
                break;
            }
        }
    }
    Ok(instances)
}
