use minisweagent_rs::benchmark::dataset::{load_instances, load_local_instances};
use minisweagent_rs::benchmark::programbench::copy_submission_from_docker;
use minisweagent_rs::benchmark::progress::RunBatchProgressManager;
use minisweagent_rs::benchmark::python_random::PyRandom;
use minisweagent_rs::benchmark::swebench::{
    dataset_path, filter_existing_instances, filter_instances, get_swebench_docker_image_name,
    prepare_environment_config, remove_from_preds_file, render_startup_command, update_preds_file,
};
use serde_json::{Value, json};
use std::os::unix::fs::PermissionsExt;

#[tokio::test]
async fn dataset_mapping_and_local_loading() {
    assert_eq!(dataset_path("lite"), "princeton-nlp/SWE-Bench_Lite");
    assert_eq!(dataset_path("custom/path"), "custom/path");
    let dir = tempfile::tempdir().unwrap();
    let jsonl = dir.path().join("instances.jsonl");
    std::fs::write(&jsonl, "{\"instance_id\":\"a\"}\n{\"instance_id\":\"b\"}\n").unwrap();
    let rows = load_local_instances(&jsonl).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["instance_id"], "a");
    let loaded = load_instances(jsonl.to_str().unwrap(), "test")
        .await
        .unwrap();
    assert_eq!(loaded, rows);
}

#[test]
fn swebench_image_name_matches_python_rules() {
    assert_eq!(
        get_swebench_docker_image_name(
            &json!({"image_name": "custom/image:tag", "instance_id": "x"})
        ),
        "custom/image:tag"
    );
    assert_eq!(
        get_swebench_docker_image_name(&json!({"instance_id": "swe-agent__test-repo__1"})),
        "docker.io/swebench/sweb.eval.x86_64.swe-agent_1776_test-repo_1776_1:latest"
    );
    assert_eq!(
        get_swebench_docker_image_name(
            &json!({"image_name": null, "instance_id": "django__django__4.0"})
        ),
        "docker.io/swebench/sweb.eval.x86_64.django_1776_django_1776_4.0:latest"
    );
}

#[test]
fn filters_slices_and_deterministically_shuffles_instances() {
    let instances: Vec<Value> = (0..10)
        .map(|i| json!({"instance_id": format!("repo{i:02}__test{i}")}))
        .collect();
    let filtered = filter_instances(instances.clone(), r"repo0[1-3]__.*", "", false);
    assert_eq!(filtered.len(), 3);
    let sliced = filter_instances(instances.clone(), "", "2:5", false);
    assert_eq!(sliced.len(), 3);
    assert_eq!(sliced[0]["instance_id"], "repo02__test2");
    let shuffled1 = filter_instances(instances.clone(), "", "", true);
    let shuffled2 = filter_instances(instances.clone(), "", "", true);
    assert_eq!(shuffled1, shuffled2);
    assert_ne!(shuffled1, instances);
    assert_eq!(
        filter_instances(vec![], ".*", "0:5", true),
        Vec::<Value>::new()
    );
}

#[test]
fn preds_file_update_remove_and_existing_filter() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preds.json");
    update_preds_file(&path, "a", "model", "patch-a").unwrap();
    update_preds_file(&path, "b", "model", "patch-b").unwrap();
    let value: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(value["a"]["model_patch"], "patch-a");
    assert_eq!(value["b"]["instance_id"], "b");
    let instances = vec![json!({"instance_id": "a"}), json!({"instance_id": "c"})];
    let remaining = filter_existing_instances(instances, &path);
    assert_eq!(remaining, vec![json!({"instance_id": "c"})]);
    remove_from_preds_file(&path, "a").unwrap();
    let value: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert!(value.get("a").is_none());
    assert!(value.get("b").is_some());
}

#[test]
fn environment_config_is_not_mutated_and_startup_renders() {
    let config = json!({"environment": {"environment_class": "docker"}, "run": {"env_startup_command": "echo {{instance_id}}"}});
    let instance = json!({"instance_id": "repo1__test1", "image_name": "custom/image:tag"});
    let prepared = prepare_environment_config(&config, &instance);
    assert_eq!(prepared["environment"]["image"], "custom/image:tag");
    assert!(config["environment"].get("image").is_none());
    assert_eq!(
        render_startup_command("echo {{instance_id}}", &instance).unwrap(),
        "echo repo1__test1"
    );
    let singularity = prepare_environment_config(
        &json!({"environment": {"environment_class": "singularity"}}),
        &instance,
    );
    assert_eq!(
        singularity["environment"]["image"],
        "docker://custom/image:tag"
    );
}

#[test]
fn progress_manager_writes_expected_yaml() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("exit_statuses.yaml");
    let mut manager = RunBatchProgressManager::new(3, Some(path.clone()));
    manager.on_instance_start("a");
    manager.on_instance_end("a", Some("success"));
    manager.on_instance_start("b");
    manager.on_instance_end("b", Some("success"));
    manager.on_instance_start("c");
    manager.on_uncaught_exception("c", "ValueError");
    assert_eq!(manager.n_completed(), 3);
    manager.save_overview_data_yaml().unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    let data: Value = serde_yaml_ng::from_str(&text).unwrap();
    assert_eq!(
        data["instances_by_exit_status"]["success"],
        json!(["a", "b"])
    );
    assert_eq!(
        data["instances_by_exit_status"]["Uncaught ValueError"],
        json!(["c"])
    );
}

#[tokio::test]
async fn programbench_copy_submission_uses_docker_cp() {
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("submission.tar.gz");
    let script = dir.path().join("fake-docker");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}/args'\nprintf 'tar-data' > '{}'\n",
            dir.path().display(),
            dest.display()
        ),
    )
    .unwrap();
    let mut permissions = std::fs::metadata(&script).unwrap().permissions();
    permissions.set_mode(0o755);
    std::fs::set_permissions(&script, permissions).unwrap();
    copy_submission_from_docker(
        script.to_str().unwrap(),
        "container-1",
        "/tmp/_submission.tar.gz",
        &dest,
    )
    .unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), b"tar-data");
    let args = std::fs::read_to_string(dir.path().join("args")).unwrap();
    assert!(args.contains("cp"));
    assert!(args.contains("container-1:/tmp/_submission.tar.gz"));
}

#[test]
fn shuffle_matches_python_random_seed_42() {
    let mut items: Vec<u32> = (0..10).collect();
    PyRandom::new(42).shuffle(&mut items);
    assert_eq!(items, vec![7, 3, 2, 8, 5, 6, 9, 4, 0, 1]);
    let mut five: Vec<u32> = (0..5).collect();
    PyRandom::new(42).shuffle(&mut five);
    assert_eq!(five, vec![3, 1, 2, 4, 0]);
}
