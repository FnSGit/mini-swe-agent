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
pub struct BubblewrapEnvironmentConfig {
    pub cwd: PathBuf,
    pub env: BTreeMap<String, String>,
    pub timeout: Duration,
    pub executable: String,
    pub wrapper_args: Vec<String>,
}

impl Default for BubblewrapEnvironmentConfig {
    fn default() -> Self {
        Self {
            cwd: PathBuf::new(),
            env: BTreeMap::new(),
            timeout: Duration::from_secs(30),
            executable: std::env::var("MSWEA_BUBBLEWRAP_EXECUTABLE")
                .unwrap_or_else(|_| "bwrap".into()),
            wrapper_args: vec![
                "--unshare-user-try".into(),
                "--ro-bind".into(),
                "/usr".into(),
                "/usr".into(),
                "--ro-bind".into(),
                "/bin".into(),
                "/bin".into(),
                "--ro-bind".into(),
                "/lib".into(),
                "/lib".into(),
                "--ro-bind".into(),
                "/lib64".into(),
                "/lib64".into(),
                "--ro-bind".into(),
                "/etc".into(),
                "/etc".into(),
                "--tmpfs".into(),
                "/tmp".into(),
                "--proc".into(),
                "/proc".into(),
                "--dev".into(),
                "/dev".into(),
                "--new-session".into(),
                "--setenv".into(),
                "PATH".into(),
                "/usr/local/bin:/usr/sbin:/usr/bin:/bin".into(),
            ],
        }
    }
}

pub struct BubblewrapEnvironment {
    config: BubblewrapEnvironmentConfig,
    working_dir: PathBuf,
}

impl BubblewrapEnvironment {
    pub fn new(config: BubblewrapEnvironmentConfig) -> anyhow::Result<Self> {
        let working_dir = std::env::temp_dir().join(format!(
            "minisweagent-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&working_dir)?;
        Ok(Self {
            config,
            working_dir,
        })
    }
}

impl Drop for BubblewrapEnvironment {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.working_dir);
    }
}

#[async_trait]
impl Environment for BubblewrapEnvironment {
    async fn execute(&self, action: &Action, options: &ExecOptions) -> ExecutionOutput {
        let cwd = options
            .cwd
            .clone()
            .or_else(|| (!self.config.cwd.as_os_str().is_empty()).then(|| self.config.cwd.clone()))
            .unwrap_or_else(|| self.working_dir.clone());
        let cwd_string = cwd.display().to_string();
        let mut args = self.config.wrapper_args.clone();
        args.push("--bind".into());
        args.push(cwd_string.clone());
        args.push(cwd_string.clone());
        args.push("--chdir".into());
        args.push(cwd_string);
        let mut env = self.config.env.clone();
        env.extend(options.env.clone());
        for (key, value) in &env {
            args.push("--setenv".into());
            args.push(key.clone());
            args.push(value.clone());
        }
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
            "cwd": self.config.cwd.display().to_string(),
            "env": self.config.env,
            "timeout": self.config.timeout.as_secs(),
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
                        "cwd": self.config.cwd.display().to_string(),
                        "env": self.config.env,
                        "timeout": self.config.timeout.as_secs(),
                        "executable": self.config.executable,
                        "wrapper_args": self.config.wrapper_args
                    },
                    "environment_type": "minisweagent.environments.extra.bubblewrap.BubblewrapEnvironment"
                }
            }
        })
    }
}
