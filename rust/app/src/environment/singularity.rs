use crate::environment::process::run_process;
use crate::environment::{
    Action, Environment, ExecOptions, ExecutionOutput, apply_submit_marker,
};
use async_trait::async_trait;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct SingularityEnvironmentConfig {
    pub image: String,
    pub cwd: String,
    pub env: BTreeMap<String, String>,
    pub forward_env: Vec<String>,
    pub timeout: Duration,
    pub executable: String,
    pub sandbox_build_retries: u32,
    pub global_args: Vec<String>,
    pub exec_args: Vec<String>,
}

impl Default for SingularityEnvironmentConfig {
    fn default() -> Self {
        Self {
            image: String::new(),
            cwd: "/".into(),
            env: BTreeMap::new(),
            forward_env: Vec::new(),
            timeout: Duration::from_secs(30),
            executable: std::env::var("MSWEA_SINGULARITY_EXECUTABLE")
                .unwrap_or_else(|_| "singularity".into()),
            sandbox_build_retries: 3,
            global_args: vec!["--quiet".into()],
            exec_args: vec!["--contain".into(), "--cleanenv".into(), "--fakeroot".into()],
        }
    }
}

pub struct SingularityEnvironment {
    config: SingularityEnvironmentConfig,
    sandbox_dir: PathBuf,
}

impl SingularityEnvironment {
    pub fn new(config: SingularityEnvironmentConfig) -> anyhow::Result<Self> {
        let sandbox_dir = std::env::temp_dir().join(format!(
            "minisweagent-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let mut last_output = String::new();
        for _ in 0..config.sandbox_build_retries.max(1) {
            let args = vec![
                "build".to_string(),
                "--sandbox".into(),
                sandbox_dir.display().to_string(),
                config.image.clone(),
            ];
            let output = run_process(
                &config.executable,
                &args,
                None,
                &BTreeMap::new(),
                Duration::from_secs(300),
            );
            if output.returncode == 0 {
                return Ok(Self {
                    config,
                    sandbox_dir,
                });
            }
            last_output = output.output;
            let _ = std::fs::remove_dir_all(&sandbox_dir);
        }
        anyhow::bail!("failed to build singularity sandbox: {last_output}");
    }
}

impl Drop for SingularityEnvironment {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.sandbox_dir);
    }
}

#[async_trait]
impl Environment for SingularityEnvironment {
    async fn execute(&self, action: &Action, options: &ExecOptions) -> ExecutionOutput {
        let cwd = options
            .cwd
            .as_ref()
            .map(|p| p.display().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| self.config.cwd.clone());
        let mut args = self.config.global_args.clone();
        args.push("exec".into());
        args.extend(self.config.exec_args.clone());
        if !cwd.is_empty() && cwd != "/" {
            args.push("--pwd".into());
            args.push(cwd);
        }
        for key in &self.config.forward_env {
            if let Ok(value) = std::env::var(key) {
                args.push("--env".into());
                args.push(format!("{key}={value}"));
            }
        }
        let mut env = self.config.env.clone();
        env.extend(options.env.clone());
        for (key, value) in &env {
            args.push("--env".into());
            args.push(format!("{key}={value}"));
        }
        args.push("--writable".into());
        args.push(self.sandbox_dir.display().to_string());
        args.push("bash".into());
        args.push("-c".into());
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
                        "sandbox_build_retries": self.config.sandbox_build_retries,
                        "global_args": self.config.global_args,
                        "exec_args": self.config.exec_args
                    },
                    "environment_type": "minisweagent.environments.singularity.SingularityEnvironment"
                }
            }
        })
    }
}
