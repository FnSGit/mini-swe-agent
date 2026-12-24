use minisweagent_rs::environment::bubblewrap::{
    BubblewrapEnvironment, BubblewrapEnvironmentConfig,
};
use minisweagent_rs::environment::contree::{ContreeConfig, ContreeEnvironment};
use minisweagent_rs::environment::docker::{DockerEnvironment, DockerEnvironmentConfig};
use minisweagent_rs::environment::singularity::{
    SingularityEnvironment, SingularityEnvironmentConfig,
};
use minisweagent_rs::environment::swerex::{SweRexConfig, SweRexEnvironment};
use minisweagent_rs::environment::{Action, Environment, ExecOptions};
use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::time::Duration;
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn script(dir: &tempfile::TempDir, body: &str) -> PathBuf {
    let path = dir.path().join("fake-bin");
    std::fs::write(&path, body).unwrap();
    let mut permissions = std::fs::metadata(&path).unwrap().permissions();
    permissions.set_mode(0o755);
    std::fs::set_permissions(&path, permissions).unwrap();
    path
}

#[tokio::test]
async fn docker_constructs_run_and_exec_argv() {
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("args.log");
    let executable = script(
        &dir,
        &format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" >> '{}'\nif [ \"$1\" = run ]; then echo container-123; else echo docker-ok; fi\n",
            log.display()
        ),
    );
    let env = DockerEnvironment::new(DockerEnvironmentConfig {
        image: "img:latest".into(),
        cwd: "/work".into(),
        env: BTreeMap::from([("FOO".into(), "bar".into())]),
        forward_env: vec!["HOME".into()],
        timeout: Duration::from_secs(5),
        executable: executable.display().to_string(),
        run_args: vec!["--rm".into()],
        container_timeout: "2h".into(),
        pull_timeout: Duration::from_secs(5),
        interpreter: vec!["bash".into(), "-lc".into()],
    })
    .unwrap();
    let output = env
        .execute(&Action::new("echo hi"), &ExecOptions::default())
        .await;
    assert_eq!(output.returncode, 0);
    assert!(output.output.contains("docker-ok"));
    let logged = std::fs::read_to_string(&log).unwrap();
    assert!(logged.contains("run"));
    assert!(logged.contains("img:latest"));
    assert!(logged.contains("exec"));
    assert!(logged.contains("container-123"));
    assert!(logged.contains("FOO=bar"));
}

#[tokio::test]
async fn singularity_builds_sandbox_and_executes_command() {
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("args.log");
    let executable = script(
        &dir,
        &format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" >> '{}'\nif [ \"$1\" = build ]; then mkdir -p \"$3\"; echo built; else echo sing-ok; fi\n",
            log.display()
        ),
    );
    let env = SingularityEnvironment::new(SingularityEnvironmentConfig {
        image: "docker://img".into(),
        cwd: "/work".into(),
        env: BTreeMap::from([("FOO".into(), "bar".into())]),
        forward_env: vec![],
        timeout: Duration::from_secs(5),
        executable: executable.display().to_string(),
        sandbox_build_retries: 1,
        global_args: vec!["--quiet".into()],
        exec_args: vec!["--contain".into()],
    })
    .unwrap();
    let output = env
        .execute(&Action::new("echo hi"), &ExecOptions::default())
        .await;
    assert_eq!(output.returncode, 0);
    assert!(output.output.contains("sing-ok"));
    let logged = std::fs::read_to_string(&log).unwrap();
    assert!(logged.contains("build"));
    assert!(logged.contains("--sandbox"));
    assert!(logged.contains("--pwd"));
    assert!(logged.contains("--env"));
}

#[tokio::test]
async fn bubblewrap_builds_sandbox_argv() {
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("args.log");
    let executable = script(
        &dir,
        &format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" >> '{}'\necho bwrap-ok\n",
            log.display()
        ),
    );
    let env = BubblewrapEnvironment::new(BubblewrapEnvironmentConfig {
        cwd: dir.path().to_path_buf(),
        env: BTreeMap::from([("FOO".into(), "bar".into())]),
        timeout: Duration::from_secs(5),
        executable: executable.display().to_string(),
        wrapper_args: vec![
            "--unshare-user-try".into(),
            "--ro-bind".into(),
            "/usr".into(),
            "/usr".into(),
        ],
    })
    .unwrap();
    let output = env
        .execute(&Action::new("echo hi"), &ExecOptions::default())
        .await;
    assert_eq!(output.returncode, 0);
    assert!(output.output.contains("bwrap-ok"));
    let logged = std::fs::read_to_string(&log).unwrap();
    assert!(logged.contains("--unshare-user-try"));
    assert!(logged.contains("--bind"));
    assert!(logged.contains("--chdir"));
    assert!(logged.contains("--setenv"));
}

#[tokio::test]
async fn swerex_remote_executes_command_over_http() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/execute"))
        .and(header("x-api-key", "secret"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "stdout": "ok\n", "stderr": "", "exit_code": 0
        })))
        .mount(&server)
        .await;
    let env = SweRexEnvironment::new(SweRexConfig {
        base_url: server.uri(),
        auth_token: Some("secret".into()),
        cwd: "/work".into(),
        timeout: Duration::from_secs(10),
        env: BTreeMap::from([("FOO".into(), "bar".into())]),
    })
    .unwrap();
    let output = env
        .execute(&Action::new("echo hi"), &ExecOptions::default())
        .await;
    assert_eq!(output.returncode, 0);
    assert_eq!(output.output, "ok\n");
    let requests = server.received_requests().await.unwrap();
    let body: serde_json::Value = serde_json::from_slice(&requests[0].body).unwrap();
    assert_eq!(body["command"], "echo hi");
    assert_eq!(body["shell"], true);
    assert_eq!(body["cwd"], "/work");
    assert_eq!(body["merge_output_streams"], true);
}

#[tokio::test]
async fn contree_imports_image_and_executes_via_operations() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/images/import"))
        .and(header("authorization", "Bearer tok"))
        .and(header("project", "proj"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!({"uuid": "op-import"})),
        )
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/operations/op-import"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "status": "SUCCESS",
            "metadata": null,
            "result": {"image": "image-1", "tag": null}
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/instances"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!({"uuid": "op-run"})),
        )
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/operations/op-run"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "status": "SUCCESS",
            "metadata": {
                "state": {"exit_code": 0, "timed_out": false},
                "stdout": {"value": "aGVsbG8=", "encoding": "base64", "truncated": false},
                "stderr": {"value": "", "encoding": "base64", "truncated": false}
            },
            "result": {"image": "image-2", "tag": null}
        })))
        .mount(&server)
        .await;
    let env = ContreeEnvironment::new(ContreeConfig {
        base_url: server.uri(),
        token: "tok".into(),
        project_id: "proj".into(),
        image: "docker://img".into(),
        image_tag: None,
        cwd: "/work".into(),
        cwd_auto_create: false,
        env: BTreeMap::new(),
        forward_env: vec![],
        interpreter: vec!["bash".into(), "-c".into()],
        timeout: Duration::from_secs(10),
        import_username: None,
        import_password: None,
    })
    .await
    .unwrap();
    let output = env
        .execute(&Action::new("echo hi"), &ExecOptions::default())
        .await;
    assert_eq!(output.returncode, 0);
    assert_eq!(output.output, "hello");
}
