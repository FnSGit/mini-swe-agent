use std::process::Command;

#[test]
fn mini_help_contains_expected_description() {
    let output = Command::new(env!("CARGO_BIN_EXE_mini-swe-agent"))
        .args(["mini", "--help"])
        .env("MSWEA_SILENT_STARTUP", "1")
        .env("MSWEA_CONFIGURED", "true")
        .output()
        .expect("run front door");
    assert!(output.status.success(), "status: {:?}", output.status);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Run mini-SWE-agent in your local environment."));
}
