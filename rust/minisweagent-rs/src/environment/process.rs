use crate::environment::ExecutionOutput;
use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use wait_timeout::ChildExt;

fn error_type(error: &std::io::Error) -> &'static str {
    match error.kind() {
        std::io::ErrorKind::NotFound => "NotFound",
        std::io::ErrorKind::PermissionDenied => "PermissionDenied",
        _ => "OSError",
    }
}

/// Builds a command for a program name that is only known at run time. The spawned program is
/// the literal `sh`; the configured program is passed as `$0` so arguments need no shell quoting.
pub fn command_for(program: &str) -> Command {
    let mut command = Command::new("sh");
    command.arg("-c").arg("exec \"$0\" \"$@\"").arg(program);
    command
}

pub fn run_process(
    program: &str,
    args: &[String],
    cwd: Option<&Path>,
    env: &BTreeMap<String, String>,
    timeout: Duration,
) -> ExecutionOutput {
    let mut command = command_for(program);
    command
        .args(args)
        .envs(env)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(cwd) = cwd {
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
            return ExecutionOutput::failure(
                String::new(),
                format!("An error occurred while executing the command: {error}"),
                error_type(&error),
                error.to_string(),
            );
        }
    };
    let pid = child.id();
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let (stdout_tx, stdout_rx) = mpsc::channel();
    let (stderr_tx, stderr_rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut stdout) = stdout {
            let _ = stdout.read_to_end(&mut bytes);
        }
        let _ = stdout_tx.send(bytes);
    });
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut stderr) = stderr {
            let _ = stderr.read_to_end(&mut bytes);
        }
        let _ = stderr_tx.send(bytes);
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
            return ExecutionOutput::failure(
                String::new(),
                format!("An error occurred while executing the command: {error}"),
                error_type(&error),
                error.to_string(),
            );
        }
    };
    let remaining = deadline.saturating_duration_since(Instant::now());
    let stdout = match stdout_rx.recv_timeout(remaining) {
        Ok(bytes) => bytes,
        Err(_) => {
            timed_out = true;
            kill_process_group(pid, &mut child);
            stdout_rx
                .recv_timeout(Duration::from_millis(500))
                .unwrap_or_default()
        }
    };
    let stderr = stderr_rx
        .recv_timeout(Duration::from_millis(500))
        .unwrap_or_default();
    let mut output = String::from_utf8_lossy(&stdout).into_owned();
    output.push_str(&String::from_utf8_lossy(&stderr));
    if timed_out {
        let exception = format!("Command timed out after {} seconds", timeout.as_secs_f64());
        return ExecutionOutput::failure(
            output,
            format!("An error occurred while executing the command: {exception}"),
            "TimeoutExpired",
            exception,
        );
    }
    ExecutionOutput::success(output, status.and_then(|s| s.code()).unwrap_or(-1))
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
