use portable_pty::{CommandBuilder, PtySize, native_pty_system};
use regex::Regex;
use std::io::{Read, Write};
use std::sync::mpsc;
use std::time::{Duration, Instant};

#[tokio::test]
async fn interactive_mini_submits_task_on_enter() {
    let dir = tempfile::tempdir().unwrap();
    let config_path = dir.path().join("mini.yaml");
    let output_path = dir.path().join("run.traj.json");
    std::fs::write(
        &config_path,
        r#"
agent:
  system_template: "You are a helpful assistant."
  instance_template: "Task: {{task}}"
  step_limit: 5
  cost_limit: 10.0
  mode: yolo
  confirm_exit: false
  context:
    context_class: full
environment:
  cwd: ""
  env:
    PAGER: cat
  timeout: 10
model:
  model_class: deterministic
  model_name: deterministic
  cost_per_call: 1.0
  context_window: 100000
  outputs:
    - role: assistant
      content: "Finishing the task."
      extra:
        actions:
          - command: "echo COMPLETE_TASK_AND_SUBMIT_FINAL_OUTPUT"
        cost: 1.0
"#,
    )
    .unwrap();

    let pty = native_pty_system()
        .openpty(PtySize {
            rows: 30,
            cols: 120,
            pixel_width: 0,
            pixel_height: 0,
        })
        .unwrap();
    let mut command = CommandBuilder::new(env!("CARGO_BIN_EXE_mini-swe-agent"));
    command.arg("mini");
    command.arg("-c");
    command.arg(config_path);
    command.arg("-o");
    command.arg(&output_path);
    command.arg("--exit-immediately");
    command.env("MSWEA_GLOBAL_CONFIG_DIR", dir.path().join("global"));
    command.env("MSWEA_CONFIGURED", "true");
    command.env("MSWEA_SILENT_STARTUP", "1");
    command.cwd(dir.path());
    let mut child = pty.slave.spawn_command(command).unwrap();
    let mut reader = pty.master.try_clone_reader().unwrap();
    let mut writer = pty.master.take_writer().unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut buffer = Vec::new();
        let mut chunk = [0u8; 4096];
        while let Ok(count) = reader.read(&mut chunk) {
            if count == 0 {
                break;
            }
            buffer.extend_from_slice(&chunk[..count]);
            let _ = tx.send(String::from_utf8_lossy(&buffer).into_owned());
        }
    });

    let ansi = Regex::new(r"\x1b\[[0-?]*[ -/]*[@-~]").unwrap();
    let mut seen = String::new();
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if let Ok(snapshot) = rx.recv_timeout(Duration::from_millis(100)) {
            seen = snapshot;
        }
        if ansi
            .replace_all(&seen, "")
            .contains("What do you want to do?")
        {
            break;
        }
    }
    let plain = ansi.replace_all(&seen, "").into_owned();
    assert!(
        plain.contains("What do you want to do?"),
        "interactive task prompt missing: {seen:?}"
    );

    writer.write_all(b"1+1\n").unwrap();
    writer.flush().unwrap();

    let deadline = Instant::now() + Duration::from_secs(5);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if Instant::now() >= deadline {
            child.kill().unwrap();
            panic!("mini did not exit after Enter; output: {plain}");
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    assert!(status.success(), "mini exited with {status:?}: {plain}");

    let trajectory = std::fs::read_to_string(output_path).unwrap();
    assert!(trajectory.contains("1+1"), "trajectory: {trajectory}");
}
