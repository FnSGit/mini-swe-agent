use crate::environment::ExecutionOutput;
use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;
use wait_timeout::ChildExt;

fn error_type(error: &std::io::Error) -> &'static str {
    match error.kind() {
        std::io::ErrorKind::NotFound => "NotFound",
        std::io::ErrorKind::PermissionDenied => "PermissionDenied",
        _ => "OSError",
    }
}

pub fn run_process(
    program: &str,
    args: &[String],
    cwd: Option<&Path>,
    env: &BTreeMap<String, String>,
    timeout: Duration,
) -> ExecutionOutput {
    let mut command = Command::new(program);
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
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let stdout_reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut stdout) = stdout {
            let _ = stdout.read_to_end(&mut bytes);
        }
        bytes
    });
    let stderr_reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut stderr) = stderr {
            let _ = stderr.read_to_end(&mut bytes);
        }
        bytes
    });
    let (timed_out, status) = match child.wait_timeout(timeout) {
        Ok(Some(status)) => (false, Some(status)),
        Ok(None) => {
            #[cfg(unix)]
            unsafe {
                libc::kill(-(child.id() as i32), libc::SIGKILL);
            }
            #[cfg(not(unix))]
            {
                let _ = child.kill();
            }
            (true, child.wait().ok())
        }
        Err(error) => {
            let _ = child.kill();
            let _ = child.wait();
            return ExecutionOutput::failure(
                String::new(),
                format!("An error occurred while executing the command: {error}"),
                error_type(&error),
                error.to_string(),
            );
        }
    };
    let stdout = stdout_reader.join().unwrap_or_default();
    let stderr = stderr_reader.join().unwrap_or_default();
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
