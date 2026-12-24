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

#[test]
fn mini_extra_dispatches_config_subcommand() {
    for (entry, key, value) in [
        ("mini-extra", "MSWEA_MODEL_NAME", "demo/model"),
        ("mini-e", "MSWEA_CONFIGURED", "true"),
    ] {
        let dir = tempfile::tempdir().expect("tempdir");
        let output = Command::new(env!("CARGO_BIN_EXE_mini-swe-agent"))
            .args([entry, "config", "set", key, value])
            .env("MSWEA_SILENT_STARTUP", "1")
            .env("MSWEA_CONFIGURED", "true")
            .env("MSWEA_GLOBAL_CONFIG_DIR", dir.path())
            .output()
            .expect("run front door");
        assert!(output.status.success(), "status: {:?}", output.status);
        assert_eq!(
            std::fs::read_to_string(dir.path().join(".env")).expect(".env written"),
            format!("{key}='{value}'\n")
        );
    }
}
