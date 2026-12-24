use minisweagent_rs::environment::{
    Action, Environment, ExecOptions, LocalEnvironment, LocalEnvironmentConfig,
};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

fn local() -> LocalEnvironment {
    LocalEnvironment::new(LocalEnvironmentConfig::default()).unwrap()
}

#[tokio::test]
async fn merges_stdout_and_stderr_and_returns_exit_code() {
    let output = local()
        .execute(
            &Action::new("echo out; echo err >&2; exit 3"),
            &ExecOptions::default(),
        )
        .await;
    assert_eq!(output.returncode, 3);
    assert!(output.output.contains("out\n"), "{:?}", output.output);
    assert!(output.output.contains("err\n"), "{:?}", output.output);
    assert!(output.exception_info.is_empty());
}

#[tokio::test]
async fn applies_cwd_and_env_overrides() {
    let dir = tempfile::tempdir().unwrap();
    let mut env = BTreeMap::new();
    env.insert("MY_VALUE".into(), "from-config".into());
    let output = local()
        .execute(
            &Action::new("printf '%s:%s' \"$MY_VALUE\" \"$(pwd)\""),
            &ExecOptions {
                cwd: Some(dir.path().to_path_buf()),
                timeout: None,
                env,
            },
        )
        .await;
    assert_eq!(output.returncode, 0);
    let expected = format!("from-config:{}", dir.path().display());
    assert_eq!(output.output, expected);
}

#[tokio::test]
async fn replaces_invalid_utf8() {
    let output = local()
        .execute(&Action::new("printf '\\377'"), &ExecOptions::default())
        .await;
    assert_eq!(output.returncode, 0);
    assert!(output.output.contains('\u{fffd}'));
}

#[tokio::test]
async fn detects_submit_marker() {
    let output = local()
        .execute(
            &Action::new("printf 'COMPLETE_TASK_AND_SUBMIT_FINAL_OUTPUT\\nhello\\n'"),
            &ExecOptions::default(),
        )
        .await;
    assert_eq!(output.submitted.as_deref(), Some("hello\n"));
}

#[tokio::test]
async fn missing_cwd_is_reported_without_panicking() {
    let output = local()
        .execute(
            &Action::new("pwd"),
            &ExecOptions {
                cwd: Some("/definitely/missing/mini-swe-agent".into()),
                timeout: None,
                env: BTreeMap::new(),
            },
        )
        .await;
    assert_eq!(output.returncode, -1);
    assert!(!output.exception_info.is_empty());
    assert_eq!(output.extra["exception_type"], "NotFound");
}

#[tokio::test]
async fn timeout_does_not_hang_when_background_child_holds_stdout() {
    let start = Instant::now();
    let output = local()
        .execute(
            &Action::new("sleep 5 &"),
            &ExecOptions {
                cwd: None,
                timeout: Some(Duration::from_millis(150)),
                env: BTreeMap::new(),
            },
        )
        .await;
    assert!(start.elapsed() < Duration::from_secs(2));
    assert_eq!(output.returncode, -1);
    assert!(output.exception_info.contains("timed out"));
}

#[tokio::test]
async fn timeout_kills_process_group_and_preserves_partial_output() {
    let start = Instant::now();
    let output = local()
        .execute(
            &Action::new("printf 'before'; sleep 5"),
            &ExecOptions {
                cwd: None,
                timeout: Some(Duration::from_millis(150)),
                env: BTreeMap::new(),
            },
        )
        .await;
    assert!(start.elapsed() < Duration::from_secs(2));
    assert_eq!(output.returncode, -1);
    assert!(output.output.contains("before"));
    assert!(output.exception_info.contains("timed out"));
    assert_eq!(output.extra["exception_type"], "TimeoutExpired");
}
