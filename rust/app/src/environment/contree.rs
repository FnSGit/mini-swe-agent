use crate::environment::{Action, Environment, ExecOptions, ExecutionOutput, apply_submit_marker};
use anyhow::{Context, Result, bail};
use async_trait::async_trait;
use base64::Engine as _;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct ContreeConfig {
    pub base_url: String,
    pub token: String,
    pub project_id: String,
    pub image: String,
    pub image_tag: Option<String>,
    pub cwd: String,
    pub cwd_auto_create: bool,
    pub env: BTreeMap<String, String>,
    pub forward_env: Vec<String>,
    pub interpreter: Vec<String>,
    pub timeout: Duration,
    pub import_username: Option<String>,
    pub import_password: Option<String>,
}

pub struct ContreeEnvironment {
    config: ContreeConfig,
    client: reqwest::Client,
    image_uuid: String,
}

impl ContreeEnvironment {
    pub async fn new(config: ContreeConfig) -> Result<Self> {
        let client = reqwest::Client::new();
        let mut env = Self {
            image_uuid: String::new(),
            config,
            client,
        };
        env.image_uuid = env.resolve_image().await?;
        if env.config.cwd_auto_create && !env.config.cwd.is_empty() {
            let output = env
                .execute(
                    &Action::new(format!("mkdir -p {}", shell_quote(&env.config.cwd))),
                    &ExecOptions {
                        cwd: Some(std::path::PathBuf::from("/")),
                        timeout: None,
                        env: BTreeMap::new(),
                    },
                )
                .await;
            if output.returncode != 0 {
                bail!("failed to create Contree cwd: {}", output.output);
            }
        }
        Ok(env)
    }

    fn url(&self, path: &str) -> String {
        format!(
            "{}/{}",
            self.config.base_url.trim_end_matches('/'),
            path.trim_start_matches('/')
        )
    }

    fn request(&self, method: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        self.client
            .request(method, self.url(path))
            .bearer_auth(&self.config.token)
            .header("Project", &self.config.project_id)
    }

    async fn resolve_image(&mut self) -> Result<String> {
        if let Some(tag) = &self.config.image_tag {
            let mut url = url::Url::parse(&self.url("/v1/inspect/"))
                .context("invalid Contree inspect URL")?;
            url.query_pairs_mut().append_pair("tag", tag);
            let response = self
                .client
                .request(reqwest::Method::GET, url)
                .bearer_auth(&self.config.token)
                .header("Project", &self.config.project_id)
                .send()
                .await
                .context("failed to query Contree image tag")?;
            if response.status().is_success() {
                let value: Value = response.json().await?;
                if let Some(uuid) = value.get("uuid").and_then(Value::as_str) {
                    return Ok(uuid.to_string());
                }
            }
        }
        let mut registry = Map::new();
        registry.insert("url".into(), Value::String(self.config.image.clone()));
        if let (Some(username), Some(password)) =
            (&self.config.import_username, &self.config.import_password)
        {
            registry.insert(
                "credentials".into(),
                json!({"username": username, "password": password}),
            );
        }
        let body = json!({
            "registry": registry,
            "tag": self.config.image_tag,
            "timeout": self.config.timeout.as_secs()
        });
        let response = self
            .request(reqwest::Method::POST, "/v1/images/import")
            .json(&body)
            .send()
            .await
            .context("failed to start Contree image import")?;
        let status = response.status();
        let text = response.text().await?;
        if !status.is_success() {
            bail!("Contree image import returned HTTP {status}: {text}");
        }
        let value: Value = serde_json::from_str(&text)?;
        let operation_id = value
            .get("uuid")
            .and_then(Value::as_str)
            .context("Contree image import response has no uuid")?;
        let operation = self
            .wait_operation(operation_id, self.config.timeout)
            .await?;
        operation
            .get("result")
            .and_then(|result| result.get("image"))
            .and_then(Value::as_str)
            .map(str::to_string)
            .context("Contree image import returned no image uuid")
    }

    async fn wait_operation(&self, operation_id: &str, timeout: Duration) -> Result<Value> {
        let deadline = Instant::now() + timeout;
        loop {
            let response = self
                .request(
                    reqwest::Method::GET,
                    &format!("/v1/operations/{operation_id}"),
                )
                .send()
                .await
                .context("failed to poll Contree operation")?;
            let status = response.status();
            let text = response.text().await?;
            if !status.is_success() {
                bail!("Contree operation poll returned HTTP {status}: {text}");
            }
            let value: Value = serde_json::from_str(&text)?;
            let operation_status = value
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_ascii_uppercase();
            match operation_status.as_str() {
                "SUCCESS" => return Ok(value),
                "FAILED" | "CANCELLED" => {
                    bail!("Contree operation {operation_id} ended with {operation_status}: {text}")
                }
                _ => {
                    if Instant::now() >= deadline {
                        bail!("Contree operation {operation_id} timed out");
                    }
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            }
        }
    }

    fn shell_command(&self, command: &str) -> String {
        let interpreter = self
            .config
            .interpreter
            .iter()
            .map(|part| shell_quote(part))
            .collect::<Vec<_>>()
            .join(" ");
        format!("{interpreter} {}", shell_quote(command))
    }
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn decode_stream(value: &Value) -> String {
    let text = value.get("value").and_then(Value::as_str).unwrap_or("");
    let encoding = value
        .get("encoding")
        .and_then(Value::as_str)
        .unwrap_or("base64");
    if encoding == "ascii" {
        return text.to_string();
    }
    base64::engine::general_purpose::STANDARD
        .decode(text)
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .unwrap_or_else(|_| text.to_string())
}

#[async_trait]
impl Environment for ContreeEnvironment {
    async fn execute(&self, action: &Action, options: &ExecOptions) -> ExecutionOutput {
        let timeout = options.timeout.unwrap_or(self.config.timeout);
        let cwd = options
            .cwd
            .as_ref()
            .map(|p| p.display().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| self.config.cwd.clone());
        let mut env = BTreeMap::new();
        for key in &self.config.forward_env {
            if let Ok(value) = std::env::var(key) {
                env.insert(key.clone(), value);
            }
        }
        env.extend(self.config.env.clone());
        env.extend(options.env.clone());
        let body = json!({
            "command": self.shell_command(&action.command),
            "image": self.image_uuid,
            "hostname": "hostname",
            "args": [],
            "shell": true,
            "env": env,
            "cwd": cwd,
            "disposable": false,
            "timeout": timeout.as_secs(),
            "stdin": {"value": "", "encoding": "base64", "truncated": false},
            "files": {},
            "truncate_output_at": 65535,
            "preserve_env": false
        });
        let response = match self
            .request(reqwest::Method::POST, "/v1/instances")
            .json(&body)
            .send()
            .await
        {
            Ok(response) => response,
            Err(error) => {
                return ExecutionOutput::failure(
                    String::new(),
                    format!("An error occurred while executing the command: {error}"),
                    "ConnectionError",
                    error.to_string(),
                );
            }
        };
        let status = response.status();
        let text = response.text().await.unwrap_or_default();
        if !status.is_success() {
            return ExecutionOutput::failure(
                text.clone(),
                format!("An error occurred while executing the command: HTTP {status}: {text}"),
                "RuntimeError",
                text,
            );
        }
        let value: Value = match serde_json::from_str(&text) {
            Ok(value) => value,
            Err(error) => {
                return ExecutionOutput::failure(
                    text.clone(),
                    format!("An error occurred while executing the command: {error}"),
                    "ValueError",
                    error.to_string(),
                );
            }
        };
        let operation_id = match value.get("uuid").and_then(Value::as_str) {
            Some(id) => id,
            None => {
                return ExecutionOutput::failure(
                    text.clone(),
                    "An error occurred while executing the command: missing operation uuid".into(),
                    "RuntimeError",
                    "missing operation uuid".into(),
                );
            }
        };
        let operation = match self.wait_operation(operation_id, timeout).await {
            Ok(operation) => operation,
            Err(error) => {
                return ExecutionOutput::failure(
                    String::new(),
                    format!("An error occurred while executing the command: {error}"),
                    "OperationError",
                    error.to_string(),
                );
            }
        };
        let metadata = operation.get("metadata").cloned().unwrap_or(Value::Null);
        let state = metadata.get("state").cloned().unwrap_or(Value::Null);
        let timed_out = state
            .get("timed_out")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let returncode = state.get("exit_code").and_then(Value::as_i64).unwrap_or(-1) as i32;
        let stdout = decode_stream(metadata.get("stdout").unwrap_or(&Value::Null));
        let stderr = decode_stream(metadata.get("stderr").unwrap_or(&Value::Null));
        if timed_out {
            return apply_submit_marker(ExecutionOutput::failure(
                format!("{stdout}{stderr}"),
                "An error occurred while executing the command: command timed out".into(),
                "TimeoutError",
                "command timed out".into(),
            ));
        }
        apply_submit_marker(ExecutionOutput::success(
            format!("{stdout}{stderr}"),
            returncode,
        ))
    }

    fn get_template_vars(&self) -> Value {
        json!({
            "cwd": self.config.cwd,
            "env": self.config.env,
            "timeout": self.config.timeout.as_secs(),
            "image": self.config.image,
            "system": std::env::consts::OS,
            "machine": std::env::consts::ARCH
        })
    }

    fn serialize(&self) -> Value {
        json!({
            "info": {
                "config": {
                    "environment": {
                        "image": self.config.image,
                        "image_tag": self.config.image_tag,
                        "cwd": self.config.cwd,
                        "cwd_auto_create": self.config.cwd_auto_create,
                        "env": self.config.env,
                        "forward_env": self.config.forward_env,
                        "interpreter": self.config.interpreter,
                        "timeout": self.config.timeout.as_secs()
                    },
                    "environment_type": "minisweagent.environments.extra.contree.ContreeEnvironment"
                }
            }
        })
    }
}
