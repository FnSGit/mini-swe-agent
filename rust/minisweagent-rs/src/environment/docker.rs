use crate::environment::process::run_process;
use crate::environment::{Action, Environment, ExecOptions, ExecutionOutput, apply_submit_marker};
use crate::trajectory::DOCKER_ENVIRONMENT_TYPE;
use async_trait::async_trait;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct DockerEnvironmentConfig {
    pub image: String,
    pub cwd: String,
    pub env: BTreeMap<String, String>,
    pub forward_env: Vec<String>,
    pub timeout: Duration,
    pub executable: String,
    pub run_args: Vec<String>,
    pub container_timeout: String,
    pub pull_timeout: Duration,
    pub interpreter: Vec<String>,
}

impl Default for DockerEnvironmentConfig {
    fn default() -> Self {
        Self {
            image: String::new(),
            cwd: "/".into(),
            env: BTreeMap::new(),
            forward_env: Vec::new(),
            timeout: Duration::from_secs(30),
            executable: std::env::var("MSWEA_DOCKER_EXECUTABLE")
                .unwrap_or_else(|_| "docker".into()),
            run_args: vec!["--rm".into()],
            container_timeout: "2h".into(),
            pull_timeout: Duration::from_secs(120),
            interpreter: vec!["bash".into(), "-lc".into()],
        }
    }
}

pub struct DockerEnvironment {
    config: DockerEnvironmentConfig,
    container_id: Option<String>,
}

impl DockerEnvironment {
    pub fn new(config: DockerEnvironmentConfig) -> anyhow::Result<Self> {
        let container_name = format!(
            "minisweagent-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        );
        let mut args = vec![
            "run".to_string(),
            "-d".into(),
            "--name".into(),
            container_name,
            "-w".into(),
            config.cwd.clone(),
        ];
        args.extend(config.run_args.clone());
        args.push(config.image.clone());
        args.push("sleep".into());
        args.push(config.container_timeout.clone());
        let output = run_process(
            &config.executable,
            &args,
            None,
            &BTreeMap::new(),
            config.pull_timeout,
        );
        if output.returncode != 0 {
            anyhow::bail!("failed to start docker container: {}", output.output);
        }
        Ok(Self {
            container_id: Some(output.output.trim().to_string()),
            config,
        })
    }

    pub fn container_id(&self) -> Option<&str> {
        self.container_id.as_deref()
    }

    pub fn executable(&self) -> &str {
        &self.config.executable
    }

    pub fn cleanup(&self) {
        if let Some(id) = &self.container_id {
            let _ = crate::environment::process::command_for(&self.config.executable)
                .args(["rm", "-f", id])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        }
    }
}

impl Drop for DockerEnvironment {
    fn drop(&mut self) {
        self.cleanup();
    }
}

#[async_trait]
impl Environment for DockerEnvironment {
    async fn execute(&self, action: &Action, options: &ExecOptions) -> ExecutionOutput {
        let Some(container_id) = &self.container_id else {
            return ExecutionOutput::failure(
                String::new(),
                "Container not started".into(),
                "RuntimeError",
                "Container not started".into(),
            );
        };
        let cwd = options
            .cwd
            .as_ref()
            .map(|p| p.display().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| self.config.cwd.clone());
        let mut args = vec!["exec".to_string(), "-w".into(), cwd];
        for key in &self.config.forward_env {
            if let Ok(value) = std::env::var(key) {
                args.push("-e".into());
                args.push(format!("{key}={value}"));
            }
        }
        let mut env = self.config.env.clone();
        env.extend(options.env.clone());
        for (key, value) in &env {
            args.push("-e".into());
            args.push(format!("{key}={value}"));
        }
        args.push(container_id.clone());
        args.extend(self.config.interpreter.clone());
        args.push(action.command.clone());
        let output = run_process(
            &self.config.executable,
            &args,
            None,
            &BTreeMap::new(),
            options.timeout.unwrap_or(self.config.timeout),
        );
        apply_submit_marker(output)
    }

    fn get_template_vars(&self) -> Value {
        json!({
            "cwd": self.config.cwd,
            "env": self.config.env,
            "timeout": self.config.timeout.as_secs(),
            "image": self.config.image,
            "executable": self.config.executable,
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
                        "cwd": self.config.cwd,
                        "env": self.config.env,
                        "forward_env": self.config.forward_env,
                        "timeout": self.config.timeout.as_secs(),
                        "executable": self.config.executable,
                        "run_args": self.config.run_args,
                        "container_timeout": self.config.container_timeout,
                        "pull_timeout": self.config.pull_timeout.as_secs(),
                        "interpreter": self.config.interpreter
                    },
                    "environment_type": DOCKER_ENVIRONMENT_TYPE
                }
            }
        })
    }
}
