use portable_pty::{CommandBuilder, PtySize, native_pty_system};
use std::io::{Read, Write};
use std::sync::mpsc;
use std::time::Duration;

#[test]
fn inspector_renders_and_quits_in_pty() {
    let fixture = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/test_data/local.traj.json");
    let pty = native_pty_system()
        .openpty(PtySize {
            rows: 30,
            cols: 100,
            pixel_width: 0,
            pixel_height: 0,
        })
        .unwrap();
    let mut command = CommandBuilder::new(env!("CARGO_BIN_EXE_mini-inspector"));
    command.arg(fixture);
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
    let mut seen = String::new();
    let ansi = regex::Regex::new(r"\x1b\[[0-?]*[ -/]*[@-~]").unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while std::time::Instant::now() < deadline {
        if let Ok(snapshot) = rx.recv_timeout(Duration::from_millis(100)) {
            seen = snapshot;
        }
        if ansi.replace_all(&seen, "").contains("Trajectory") {
            break;
        }
    }
    let plain = ansi.replace_all(&seen, "").into_owned();
    assert!(plain.contains("Trajectory"), "screen was: {seen:?}");
    assert!(plain.contains("local.traj.json"), "screen was: {seen:?}");
    writer.write_all(b"q").unwrap();
    writer.flush().unwrap();
    let status = child.wait().unwrap();
    assert!(status.success());
}
