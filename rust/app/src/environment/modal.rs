use crate::environment::swerex::{SweRexConfig, SweRexEnvironment};
use crate::environment::{
    Action, Environment, ExecOptions, ExecutionOutput,
};
use anyhow::{Result, bail};
use async_trait::async_trait;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct SwerexModalConfig {
    pub host: Option<String>,
    pub port: Option<u16>,
    pub auth_token: Option<String>,
    pub cwd: String,
    pub timeout: Duration,
    pub env: BTreeMap<String, String>,
}

impl Default for SwerexModalConfig {
    fn default() -> Self {
        Self {
            host: None,
            port: None,
            auth_token: None,
            cwd: "/".into(),
            timeout: Duration::from_secs(30),
            env: BTreeMap::new(),
        }
    }
}

pub struct SwerexModalEnvironment {
    inner: SweRexEnvironment,
}

impl SwerexModalEnvironment {
    pub async fn new(config: SwerexModalConfig) -> Result<Self> {
        let Some(host) = config.host else {
            bail!(
                "Modal sandbox creation requires Modal's Python SDK; provide a pre-created SWE-ReX endpoint via host"
            );
        };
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
        Ok(Self { inner })
    }
}

#[async_trait]
impl Environment for SwerexModalEnvironment {
    async fn execute(&self, action: &Action, options: &ExecOptions) -> ExecutionOutput {
        self.inner.execute(action, options).await
    }

    fn get_template_vars(&self) -> Value {
        self.inner.get_template_vars()
    }

    fn serialize(&self) -> Value {
        json!({
            "info": {
                "config": {
                    "environment_type": "minisweagent.environments.extra.swerex_modal.SwerexModalEnvironment"
                }
            }
        })
    }
}
