use anyhow::{Context, Result, bail};
use reqwest::blocking::Client;
use serde_json::Value;
use std::collections::HashSet;
use std::time::Duration;

#[derive(Clone, Debug)]
pub(super) struct SetupModel {
    pub id: String,
    pub tier: Option<String>,
    pub context_window: Option<u64>,
}

pub(super) fn parse_setup_models(value: &Value) -> Result<Vec<SetupModel>> {
    let data = value
        .get("data")
        .and_then(Value::as_array)
        .context("sextant /v1/models response is missing data array")?;
    let mut seen = HashSet::new();
    let mut models = Vec::new();
    for row in data {
        let Some(id) = row
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
        else {
            continue;
        };
        if !seen.insert(id.to_string()) {
            continue;
        }
        models.push(SetupModel {
            id: id.to_string(),
            tier: row.get("tier").and_then(Value::as_str).map(str::to_string),
            context_window: row.get("context_window").and_then(Value::as_u64),
        });
    }
    if models.is_empty() {
        bail!("sextant returned no selectable models");
    }
    Ok(models)
}

pub(super) fn setup_models_url(base_url: &str) -> String {
    let base = base_url.trim_end_matches('/');
    if base.ends_with("/v1") {
        format!("{base}/models")
    } else {
        format!("{base}/v1/models")
    }
}

fn normalize_setup_base_url(base_url: &str) -> String {
    let trimmed = base_url.trim_end_matches('/');
    trimmed.strip_suffix("/v1").unwrap_or(trimmed).to_string()
}

pub(super) fn fetch_setup_models(base_url: &str) -> Result<Vec<SetupModel>> {
    let client = Client::builder()
        .timeout(Duration::from_secs(3))
        .build()
        .context("failed to build sextant client")?;
    let response = client
        .get(setup_models_url(base_url))
        .send()
        .with_context(|| format!("failed to query sextant at {base_url}"))?;
    let status = response.status();
    if !status.is_success() {
        bail!("sextant returned HTTP {status}");
    }
    let value: Value = response
        .json()
        .context("sextant returned invalid model JSON")?;
    parse_setup_models(&value)
}

pub(super) fn run_interactive_setup() -> Result<()> {
    const DEFAULT_BASE_URL: &str = "http://127.0.0.1:24080";

    super::print_wrapped(
        "Connect to sextant to choose a model. Provider API keys are managed by sextant.",
    );
    let mut base_url = std::env::var("SEXTANT_BASE_URL")
        .ok()
        .filter(|url| !url.is_empty())
        .unwrap_or_else(|| DEFAULT_BASE_URL.to_string());
    let models = match fetch_setup_models(&base_url) {
        Ok(models) => models,
        Err(error) => {
            eprintln!("Could not fetch models from {base_url}: {error:#}");
            let custom = super::prompt_line(&format!("Sextant base URL [{base_url}]: "), &base_url)
                .trim()
                .to_string();
            if !custom.is_empty() {
                base_url = custom;
            }
            match fetch_setup_models(&base_url) {
                Ok(models) => models,
                Err(error) => {
                    eprintln!("Sextant is still unavailable: {error:#}");
                    return run_manual_setup(&base_url);
                }
            }
        }
    };

    println!("Available models from {base_url}:");
    for (index, model) in models.iter().enumerate() {
        let tier = model.tier.as_deref().unwrap_or("-");
        let context = model
            .context_window
            .map(|window| window.to_string())
            .unwrap_or_else(|| "-".to_string());
        println!(
            "  {}) {} (tier: {tier}, context: {context})",
            index + 1,
            model.id
        );
    }

    let configured = std::env::var("MSWEA_MODEL_NAME").unwrap_or_default();
    let default_index = models
        .iter()
        .position(|model| model.id == configured)
        .map(|index| index + 1)
        .unwrap_or(1);
    let default = default_index.to_string();
    let model_name = loop {
        let input = super::prompt_line(&format!("Select model [{default}]: "), &default);
        let input = input.trim();
        let candidate = if input.is_empty() {
            default.clone()
        } else {
            input.to_string()
        };
        if let Ok(index) = candidate.parse::<usize>() {
            if let Some(model) = models.get(index.saturating_sub(1)) {
                break model.id.clone();
            }
        } else if models.iter().any(|model| model.id == candidate) {
            break candidate;
        }
        eprintln!("Invalid selection. Enter a listed number or model ID.");
    };

    let base_url = normalize_setup_base_url(&base_url);
    super::write_env_key("MSWEA_MODEL_NAME", &model_name)?;
    super::write_env_key("SEXTANT_BASE_URL", &base_url)?;
    super::write_env_key("MSWEA_CONFIGURED", "true")?;
    crate::config::reload_config();
    println!("Configured model '{model_name}' via sextant at {base_url}.");
    Ok(())
}

fn run_manual_setup(base_url: &str) -> Result<()> {
    println!("Enter a model name manually; sextant can be configured again later.");
    let default = std::env::var("MSWEA_MODEL_NAME").unwrap_or_default();
    let model_name = super::prompt_line("Model name: ", &default)
        .trim()
        .to_string();
    if model_name.is_empty() {
        bail!("No model selected");
    }
    let base_url = normalize_setup_base_url(base_url);
    super::write_env_key("MSWEA_MODEL_NAME", &model_name)?;
    super::write_env_key("SEXTANT_BASE_URL", &base_url)?;
    super::write_env_key("MSWEA_CONFIGURED", "true")?;
    crate::config::reload_config();
    println!("Configured model '{model_name}' with sextant at {base_url}.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_and_deduplicates_sextant_models() {
        let models = parse_setup_models(&json!({
            "data": [
                {"id": "nano", "tier": "nano", "context_window": 1000000},
                {"id": "nano", "tier": "nano", "context_window": 1000000},
                {"id": "GLM-5.3", "context_window": null},
                {"id": "prime", "tier": "prime", "context_window": 1048576},
                {"id": "step-5", "tier": "prime", "context_window": 1000000},
                {"id": "step-5", "tier": "apex", "context_window": 1000000},
                {"tier": "missing-id"}
            ]
        }))
        .unwrap();

        assert_eq!(
            models
                .iter()
                .map(|model| model.id.as_str())
                .collect::<Vec<_>>(),
            ["nano", "GLM-5.3", "prime", "step-5"]
        );
        assert_eq!(models[0].tier.as_deref(), Some("nano"));
        assert_eq!(models[0].context_window, Some(1_000_000));
        assert_eq!(models[1].tier, None);
        assert_eq!(models[1].context_window, None);
        assert_eq!(models[3].tier.as_deref(), Some("prime"));
    }

    #[test]
    fn rejects_models_response_without_data_array() {
        assert!(parse_setup_models(&json!({"error": "unauthorized"})).is_err());
    }

    #[test]
    fn joins_models_url_without_duplicating_v1() {
        assert_eq!(
            setup_models_url("http://localhost:24080"),
            "http://localhost:24080/v1/models"
        );
        assert_eq!(
            setup_models_url("http://localhost:24080/"),
            "http://localhost:24080/v1/models"
        );
        assert_eq!(
            setup_models_url("http://localhost:24080/v1"),
            "http://localhost:24080/v1/models"
        );
        assert_eq!(
            setup_models_url("http://localhost:24080/v1/"),
            "http://localhost:24080/v1/models"
        );
    }

    #[test]
    fn normalizes_saved_base_url_for_request_paths() {
        assert_eq!(
            normalize_setup_base_url("http://localhost:24080/v1/"),
            "http://localhost:24080"
        );
        assert_eq!(
            normalize_setup_base_url("http://localhost:24080/"),
            "http://localhost:24080"
        );
        assert_eq!(
            normalize_setup_base_url("http://localhost:24080"),
            "http://localhost:24080"
        );
    }
}
