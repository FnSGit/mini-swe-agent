use crate::environment::process::run_process;
use crate::environment::{Action, Environment, ExecOptions, ExecutionOutput, apply_submit_marker};
use anyhow::{Result, bail};
use async_trait::async_trait;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

#[derive(Clone, Debug)]
pub struct SweRexConfig {
    pub base_url: String,
    pub auth_token: Option<String>,
    pub cwd: String,
    pub timeout: Duration,
    pub env: BTreeMap<String, String>,
}

impl Default for SweRexConfig {
    fn default() -> Self {
        Self {
            base_url: "http://127.0.0.1:8000".into(),
            auth_token: None,
            cwd: "/".into(),
            timeout: Duration::from_secs(30),
            env: BTreeMap::new(),
        }
    }
}

pub struct SweRexEnvironment {
    config: SweRexConfig,
    client: reqwest::Client,
}

impl SweRexEnvironment {
    pub fn new(config: SweRexConfig) -> Result<Self> {
        Ok(Self {
            config,
            client: reqwest::Client::new(),
        })
    }

    fn url(&self, path: &str) -> String {
        format!(
            "{}/{}",
            self.config.base_url.trim_end_matches('/'),
            path.trim_start_matches('/')
        )
    }

    async fn is_alive(&self) -> bool {
        let mut request = self.client.get(self.url("/is_alive"));
        if let Some(token) = &self.config.auth_token {
            request = request.header("X-API-Key", token);
        }
        matches!(request.send().await, Ok(response) if response.status().is_success())
    }
}

#[async_trait]
impl Environment for SweRexEnvironment {
    async fn execute(&self, action: &Action, options: &ExecOptions) -> ExecutionOutput {
        let timeout = options.timeout.unwrap_or(self.config.timeout);
        let cwd = options
            .cwd
            .as_ref()
            .map(|p| p.display().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| self.config.cwd.clone());
        let mut env = self.config.env.clone();
        env.extend(options.env.clone());
        let body = json!({
            "command": action.command,
            "timeout": timeout.as_secs_f64(),
            "shell": true,
            "check": false,
            "error_msg": "",
            "env": env,
            "cwd": cwd,
            "merge_output_streams": true
        });
        let mut request = self
            .client
            .post(self.url("/execute"))
            .header(
                "X-Request-ID",
                format!(
                    "{}-{}",
                    std::process::id(),
                    SystemTime::now()
                        .duration_since(SystemTime::UNIX_EPOCH)
                        .map(|d| d.as_nanos())
                        .unwrap_or(0)
                ),
            )
            .json(&body);
        if let Some(token) = &self.config.auth_token {
            request = request.header("X-API-Key", token);
        }
        let response = match request.send().await {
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
        let stdout = value.get("stdout").and_then(Value::as_str).unwrap_or("");
        let stderr = value.get("stderr").and_then(Value::as_str).unwrap_or("");
        let returncode = value.get("exit_code").and_then(Value::as_i64).unwrap_or(-1) as i32;
        apply_submit_marker(ExecutionOutput::success(
            format!("{stdout}{stderr}"),
            returncode,
        ))
    }

    fn get_template_vars(&self) -> Value {
        json!({
            "cwd": self.config.cwd,
            "timeout": self.config.timeout.as_secs(),
            "system": std::env::consts::OS,
            "machine": std::env::consts::ARCH
        })
    }

    fn serialize(&self) -> Value {
        json!({
            "info": {
                "config": {
                    "environment": {
                        "cwd": self.config.cwd,
                        "timeout": self.config.timeout.as_secs(),
                        "base_url": self.config.base_url
                    },
                    "environment_type": "minisweagent.environments.extra.swerex_docker.SwerexDockerEnvironment"
                }
            }
        })
    }
}

#[derive(Clone, Debug)]
pub struct SwerexDockerConfig {
    pub image: String,
    pub cwd: String,
    pub timeout: Duration,
    pub env: BTreeMap<String, String>,
    pub host: Option<String>,
    pub port: Option<u16>,
    pub auth_token: Option<String>,
    pub container_runtime: String,
    pub container_timeout: Duration,
}

impl Default for SwerexDockerConfig {
    fn default() -> Self {
        Self {
            image: String::new(),
            cwd: "/".into(),
            timeout: Duration::from_secs(30),
            env: BTreeMap::new(),
            host: None,
            port: None,
            auth_token: None,
            container_runtime: std::env::var("MSWEA_DOCKER_EXECUTABLE")
                .unwrap_or_else(|_| "docker".into()),
            container_timeout: Duration::from_secs(60),
        }
    }
}

pub struct SwerexDockerEnvironment {
    inner: SweRexEnvironment,
    container_id: Option<String>,
    container_runtime: String,
}

impl SwerexDockerEnvironment {
    pub async fn new(config: SwerexDockerConfig) -> Result<Self> {
        if let Some(host) = config.host.clone() {
            let base_url = match config.port {
                Some(port) => format!("{host}:{port}"),
                None => host,
            };
            let inner = SweRexEnvironment::new(SweRexConfig {
                base_url,
                auth_token: config.auth_token,
                cwd: config.cwd,
                timeout: config.timeout,
                env: config.env,
            })?;
            return Ok(Self {
                inner,
                container_id: None,
                container_runtime: config.container_runtime,
            });
        }
        let port = config.port.unwrap_or_else(|| {
            std::net::TcpListener::bind("127.0.0.1:0")
                .ok()
                .and_then(|listener| listener.local_addr().ok())
                .map(|addr| addr.port())
                .unwrap_or(8000)
        });
        let token = config
            .auth_token
            .clone()
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let name = format!(
            "minisweagent-swerex-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        );
        let start = format!("swerex-remote --auth-token {token}");
        let args = vec![
            "run".into(),
            "-d".into(),
            "--rm".into(),
            "-p".into(),
            format!("127.0.0.1:{port}:8000"),
            "--name".into(),
            name,
            config.image.clone(),
            "/bin/sh".into(),
            "-c".into(),
            start,
        ];
        let output = run_process(
            &config.container_runtime,
            &args,
            None,
            &BTreeMap::new(),
            config.timeout,
        );
        if output.returncode != 0 {
            bail!("failed to start SWE-ReX container: {}", output.output);
        }
        let container_id = output.output.trim().to_string();
        let inner = SweRexEnvironment::new(SweRexConfig {
            base_url: format!("http://127.0.0.1:{port}"),
            auth_token: Some(token),
            cwd: config.cwd,
            timeout: config.timeout,
            env: config.env,
        })?;
        let deadline = std::time::Instant::now() + config.container_timeout;
        while !inner.is_alive().await {
            if std::time::Instant::now() >= deadline {
                let _ = crate::environment::process::command_for(&config.container_runtime)
                    .args(["rm", "-f", &container_id])
                    .status();
                bail!("SWE-ReX runtime did not become alive before timeout");
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        Ok(Self {
            inner,
            container_id: Some(container_id),
            container_runtime: config.container_runtime,
        })
    }
}

impl Drop for SwerexDockerEnvironment {
    fn drop(&mut self) {
        if let Some(id) = &self.container_id {
            let _ = crate::environment::process::command_for(&self.container_runtime)
                .args(["rm", "-f", id])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        }
    }
}

#[async_trait]
impl Environment for SwerexDockerEnvironment {
    async fn execute(&self, action: &Action, options: &ExecOptions) -> ExecutionOutput {
        self.inner.execute(action, options).await
    }

    fn get_template_vars(&self) -> Value {
        self.inner.get_template_vars()
    }

    fn serialize(&self) -> Value {
        self.inner.serialize()
    }
}
