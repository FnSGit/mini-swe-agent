use crate::environment::{Action, Environment, ExecOptions, ExecutionOutput, apply_submit_marker};
use crate::trajectory::LOCAL_ENVIRONMENT_TYPE;
use async_trait::async_trait;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use wait_timeout::ChildExt;

#[derive(Clone, Debug)]
pub struct LocalEnvironmentConfig {
    pub cwd: PathBuf,
    pub env: BTreeMap<String, String>,
    pub timeout: Duration,
}

impl Default for LocalEnvironmentConfig {
    fn default() -> Self {
        Self {
            cwd: PathBuf::new(),
            env: BTreeMap::new(),
            timeout: Duration::from_secs(30),
        }
    }
}

pub struct LocalEnvironment {
    config: LocalEnvironmentConfig,
}

impl LocalEnvironment {
    pub fn new(config: LocalEnvironmentConfig) -> anyhow::Result<Self> {
        Ok(Self { config })
    }

    pub fn config(&self) -> &LocalEnvironmentConfig {
        &self.config
    }
}

fn error_type(error: &std::io::Error) -> &'static str {
    match error.kind() {
        std::io::ErrorKind::NotFound => "NotFound",
        std::io::ErrorKind::PermissionDenied => "PermissionDenied",
        _ => "OSError",
    }
}

fn run_local(
    config: &LocalEnvironmentConfig,
    action: &Action,
    options: &ExecOptions,
) -> ExecutionOutput {
    let cwd = options
        .cwd
        .clone()
        .or_else(|| (!config.cwd.as_os_str().is_empty()).then(|| config.cwd.clone()))
        .or_else(|| std::env::current_dir().ok());
    let timeout = options.timeout.unwrap_or(config.timeout);
    let mut env = config.env.clone();
    env.extend(options.env.clone());

    // The local environment runs the agent's shell commands by design (the original uses
    // `subprocess.run(..., shell=True)`).
    let mut command = Command::new("sh");
    command
        .arg("-c")
        .arg(format!("exec 2>&1\n{}", action.command))
        .envs(&env)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if let Some(cwd) = &cwd {
        command.current_dir(cwd);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }

    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            let message = format!("An error occurred while executing the command: {error}");
            return ExecutionOutput::failure(
                String::new(),
                message,
                error_type(&error),
                error.to_string(),
            );
        }
    };

    let pid = child.id();
    let stdout = child.stdout.take();
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut stdout) = stdout {
            let _ = stdout.read_to_end(&mut bytes);
        }
        let _ = sender.send(bytes);
    });

    let deadline = Instant::now() + timeout;
    let (mut timed_out, status) = match child.wait_timeout(timeout) {
        Ok(Some(status)) => (false, Some(status)),
        Ok(None) => {
            kill_process_group(pid, &mut child);
            (true, child.wait().ok())
        }
        Err(error) => {
            kill_process_group(pid, &mut child);
            let message = format!("An error occurred while executing the command: {error}");
            return ExecutionOutput::failure(
                String::new(),
                message,
                error_type(&error),
                error.to_string(),
            );
        }
    };
    let remaining = deadline.saturating_duration_since(Instant::now());
    let bytes = match receiver.recv_timeout(remaining) {
        Ok(bytes) => bytes,
        Err(_) => {
            timed_out = true;
            kill_process_group(pid, &mut child);
            receiver
                .recv_timeout(Duration::from_millis(500))
                .unwrap_or_default()
        }
    };
    let output = String::from_utf8_lossy(&bytes).into_owned();
    if timed_out {
        let exception = format!(
            "Command '{}' timed out after {} seconds",
            action.command,
            timeout.as_secs_f64()
        );
        let message = format!("An error occurred while executing the command: {exception}");
        return apply_submit_marker(ExecutionOutput::failure(
            output,
            message,
            "TimeoutExpired",
            exception,
        ));
    }
    let returncode = status.and_then(|status| status.code()).unwrap_or(-1);
    apply_submit_marker(ExecutionOutput::success(output, returncode))
}

fn kill_process_group(pid: u32, _child: &mut std::process::Child) {
    #[cfg(unix)]
    // SAFETY: the negative pid signals the child's own process group, which was just spawned.
    unsafe {
        libc::kill(-(pid as i32), libc::SIGKILL);
    }
    #[cfg(not(unix))]
    {
        let _ = _child.kill();
    }
}

#[async_trait]
impl Environment for LocalEnvironment {
    async fn execute(&self, action: &Action, options: &ExecOptions) -> ExecutionOutput {
        let config = self.config.clone();
        let action = action.clone();
        let options = options.clone();
        match tokio::task::spawn_blocking(move || run_local(&config, &action, &options)).await {
            Ok(output) => output,
            Err(error) => ExecutionOutput::failure(
                String::new(),
                format!("An error occurred while executing the command: {error}"),
                "JoinError",
                error.to_string(),
            ),
        }
    }

    fn get_template_vars(&self) -> Value {
        let mut map = Map::new();
        map.insert(
            "cwd".into(),
            Value::String(self.config.cwd.display().to_string()),
        );
        map.insert(
            "env".into(),
            Value::Object(
                self.config
                    .env
                    .iter()
                    .map(|(k, v)| (k.clone(), Value::String(v.clone())))
                    .collect(),
            ),
        );
        map.insert("timeout".into(), json!(self.config.timeout.as_secs()));
        // SAFETY: `libc::utsname` is a plain C struct whose zeroed value is valid.
        let mut uts: libc::utsname = unsafe { std::mem::zeroed() };
        // SAFETY: `uname` writes the utsname struct we pass in.
        if unsafe { libc::uname(&mut uts) } == 0 {
            let field = |value: &[libc::c_char]| {
                // SAFETY: each utsname field is a NUL-terminated C string.
                unsafe { std::ffi::CStr::from_ptr(value.as_ptr()) }
                    .to_string_lossy()
                    .into_owned()
            };
            map.insert("system".into(), Value::String(field(&uts.sysname)));
            map.insert("node".into(), Value::String(field(&uts.nodename)));
            map.insert("release".into(), Value::String(field(&uts.release)));
            map.insert("version".into(), Value::String(field(&uts.version)));
            map.insert("machine".into(), Value::String(field(&uts.machine)));
        } else {
            map.insert("system".into(), Value::String(std::env::consts::OS.into()));
            map.insert(
                "machine".into(),
                Value::String(std::env::consts::ARCH.into()),
            );
            map.insert("node".into(), Value::String(String::new()));
            map.insert("release".into(), Value::String(String::new()));
            map.insert("version".into(), Value::String(String::new()));
        }
        map.insert("processor".into(), Value::String(String::new()));
        for (key, value) in std::env::vars() {
            map.insert(key, Value::String(value));
        }
        Value::Object(map)
    }

    fn serialize(&self) -> Value {
        let mut env = Map::new();
        for (key, value) in &self.config.env {
            env.insert(key.clone(), Value::String(value.clone()));
        }
        json!({
            "info": {
                "config": {
                    "environment": {
                        "cwd": self.config.cwd.display().to_string(),
                        "env": env,
                        "timeout": self.config.timeout.as_secs()
                    },
                    "environment_type": LOCAL_ENVIRONMENT_TYPE
                }
            }
        })
    }
}
