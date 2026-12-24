use anyhow::{Context, Result, bail};
use parquet::file::reader::{FileReader, SerializedFileReader};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

const DATASET_EXTENSIONS: [&str; 4] = ["jsonl", "ndjson", "json", "parquet"];

pub async fn load_instances(dataset: &str, split: &str) -> Result<Vec<Value>> {
    let path = Path::new(dataset);
    if path.is_dir() {
        return load_local_directory(path, split);
    }
    if path.exists() {
        return load_local_instances(path);
    }
    load_hf_instances(dataset, split).await
}

fn is_dataset_file(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| DATASET_EXTENSIONS.contains(&ext))
}

/// A local Hugging Face style directory: `<split>.jsonl` or `<split>-00000-of-00001.parquet`.
fn load_local_directory(dir: &Path, split: &str) -> Result<Vec<Value>> {
    for ext in DATASET_EXTENSIONS {
        let candidate = dir.join(format!("{split}.{ext}"));
        if candidate.is_file() {
            return load_local_instances(&candidate);
        }
    }
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .with_context(|| format!("failed to read {}", dir.display()))?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && is_dataset_file(path)
                && path
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .is_some_and(|stem| {
                        stem.starts_with(&format!("{split}-"))
                            || stem.starts_with(&format!("{split}_"))
                    })
        })
        .collect();
    files.sort();
    if files.is_empty() {
        bail!("no dataset file for split {split} in {}", dir.display());
    }
    let mut rows = Vec::new();
    for file in files {
        rows.extend(load_local_instances(&file)?);
    }
    Ok(rows)
}

pub fn load_local_instances(path: &Path) -> Result<Vec<Value>> {
    match path.extension().and_then(|ext| ext.to_str()) {
        Some("jsonl") | Some("ndjson") => {
            let text = std::fs::read_to_string(path)
                .with_context(|| format!("failed to read dataset {}", path.display()))?;
            text.lines()
                .filter(|line| !line.trim().is_empty())
                .map(|line| serde_json::from_str(line).context("invalid JSONL dataset row"))
                .collect()
        }
        Some("json") => {
            let text = std::fs::read_to_string(path)
                .with_context(|| format!("failed to read dataset {}", path.display()))?;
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
        Some("parquet") => load_parquet_instances(path),
        _ => bail!("unsupported dataset format: {}", path.display()),
    }
}

fn field_to_value(field: &parquet::record::Field) -> Value {
    use parquet::record::Field;
    match field {
        Field::Null => Value::Null,
        Field::Bool(value) => Value::Bool(*value),
        Field::Byte(value) => Value::from(*value),
        Field::Short(value) => Value::from(*value),
        Field::Int(value) => Value::from(*value),
        Field::Long(value) => Value::from(*value),
        Field::UByte(value) => Value::from(*value),
        Field::UShort(value) => Value::from(*value),
        Field::UInt(value) => Value::from(*value),
        Field::ULong(value) => Value::from(*value),
        Field::Float16(value) => {
            serde_json::Number::from_f64(value.to_f64()).map_or(Value::Null, Value::Number)
        }
        Field::Float(value) => {
            serde_json::Number::from_f64(f64::from(*value)).map_or(Value::Null, Value::Number)
        }
        Field::Double(value) => {
            serde_json::Number::from_f64(*value).map_or(Value::Null, Value::Number)
        }
        Field::Decimal(value) => Value::String(decimal_to_string(value)),
        Field::Str(value) => Value::String(value.clone()),
        Field::Bytes(value) => Value::String(String::from_utf8_lossy(value.data()).into_owned()),
        Field::Date(value) => Value::from(*value),
        Field::TimeMillis(value) => Value::from(*value),
        Field::TimeMicros(value) => Value::from(*value),
        Field::TimestampMillis(value) => Value::from(*value),
        Field::TimestampMicros(value) => Value::from(*value),
        Field::Group(row) => row_to_value(row),
        Field::ListInternal(list) => {
            Value::Array(list.elements().iter().map(field_to_value).collect())
        }
        Field::MapInternal(map) => {
            let mut object = Map::new();
            for (key, value) in map.entries() {
                let key = match field_to_value(key) {
                    Value::String(text) => text,
                    other => other.to_string(),
                };
                object.insert(key, field_to_value(value));
            }
            Value::Object(object)
        }
    }
}

fn row_to_value(row: &parquet::record::Row) -> Value {
    let mut object = Map::new();
    for (name, field) in row.get_column_iter() {
        object.insert(name.clone(), field_to_value(field));
    }
    Value::Object(object)
}

fn load_parquet_instances(path: &Path) -> Result<Vec<Value>> {
    let file = std::fs::File::open(path)
        .with_context(|| format!("failed to open parquet dataset {}", path.display()))?;
    let reader = SerializedFileReader::new(file)
        .with_context(|| format!("failed to read parquet dataset {}", path.display()))?;
    let mut rows = Vec::new();
    for row in reader.get_row_iter(None)? {
        rows.push(row_to_value(&row?));
    }
    Ok(rows)
}

async fn hf_splits(client: &reqwest::Client, dataset: &str) -> Result<Value> {
    let mut url = url::Url::parse("https://datasets-server.huggingface.co/splits")?;
    url.query_pairs_mut().append_pair("dataset", dataset);
    let response = client
        .get(url)
        .send()
        .await
        .with_context(|| format!("failed to query Hugging Face dataset {dataset}"))?;
    let status = response.status();
    let text = response.text().await?;
    if !status.is_success() {
        bail!("Hugging Face datasets-server returned HTTP {status}: {text}");
    }
    serde_json::from_str(&text).context("invalid datasets-server response")
}

/// The current dataset id after Hugging Face renames (`princeton-nlp/SWE-Bench_Lite` →
/// `princeton-nlp/SWE-bench_Lite`); the datasets-server answers an old id with an error.
async fn canonical_dataset(client: &reqwest::Client, dataset: &str) -> Option<String> {
    let response = client
        .get(format!("https://huggingface.co/api/datasets/{dataset}"))
        .send()
        .await
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let value: Value = response.json().await.ok()?;
    value
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| *id != dataset)
        .map(str::to_string)
}

fn config_for_split(splits: &Value, split: &str) -> Option<String> {
    let entries = splits.get("splits").and_then(Value::as_array)?;
    let matching: Vec<&Value> = entries
        .iter()
        .filter(|entry| entry.get("split").and_then(Value::as_str) == Some(split))
        .collect();
    matching
        .iter()
        .find(|entry| entry.get("config").and_then(Value::as_str) == Some("default"))
        .or_else(|| matching.first())
        .and_then(|entry| entry.get("config").and_then(Value::as_str))
        .map(str::to_string)
}

async fn load_hf_instances(dataset: &str, split: &str) -> Result<Vec<Value>> {
    let client = reqwest::Client::new();
    let mut dataset_name = dataset.to_string();
    let splits = match hf_splits(&client, &dataset_name).await {
        Ok(splits) => splits,
        Err(error) => match canonical_dataset(&client, dataset).await {
            Some(canonical) => {
                dataset_name = canonical;
                hf_splits(&client, &dataset_name).await?
            }
            None => return Err(error),
        },
    };
    let config = config_for_split(&splits, split).unwrap_or_else(|| "default".to_string());
    let mut instances = Vec::new();
    let mut offset = 0usize;
    loop {
        let mut url = url::Url::parse("https://datasets-server.huggingface.co/rows")?;
        url.query_pairs_mut()
            .append_pair("dataset", &dataset_name)
            .append_pair("config", &config)
            .append_pair("split", split)
            .append_pair("offset", &offset.to_string())
            .append_pair("length", "100");
        let response = client
            .get(url)
            .send()
            .await
            .with_context(|| format!("failed to load Hugging Face dataset {dataset}"))?;
        let status = response.status();
        let text = response.text().await?;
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
        if let Some(total) = value.get("num_rows_total").and_then(Value::as_u64)
            && offset as u64 >= total
        {
            break;
        }
    }
    Ok(instances)
}

fn decimal_to_string(decimal: &parquet::data_type::Decimal) -> String {
    use parquet::data_type::Decimal;
    let (unscaled, scale) = match decimal {
        Decimal::Int32 { value, scale, .. } => (i64::from(i32::from_be_bytes(*value)), *scale),
        Decimal::Int64 { value, scale, .. } => (i64::from_be_bytes(*value), *scale),
        Decimal::Bytes { value, scale, .. } => {
            let mut acc: i64 = if value.data().first().is_some_and(|b| b & 0x80 != 0) {
                -1
            } else {
                0
            };
            for byte in value.data() {
                acc = (acc << 8) | i64::from(*byte);
            }
            (acc, *scale)
        }
    };
    if scale <= 0 {
        return format!("{}", unscaled as f64 * 10f64.powi(-scale));
    }
    let negative = unscaled < 0;
    let digits = unscaled.unsigned_abs().to_string();
    let scale = scale as usize;
    let text = if digits.len() <= scale {
        format!("0.{}{}", "0".repeat(scale - digits.len()), digits)
    } else {
        format!(
            "{}.{}",
            &digits[..digits.len() - scale],
            &digits[digits.len() - scale..]
        )
    };
    if negative { format!("-{text}") } else { text }
}
