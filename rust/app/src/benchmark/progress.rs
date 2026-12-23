use anyhow::{Context, Result};
use serde_json::{Map, Value, json};
use std::path::PathBuf;

pub struct RunBatchProgressManager {
    total_instances: usize,
    yaml_report_path: Option<PathBuf>,
    instances_by_exit_status: Vec<(String, Vec<String>)>,
    completed: usize,
}

impl RunBatchProgressManager {
    pub fn new(num_instances: usize, yaml_report_path: Option<PathBuf>) -> Self {
        Self {
            total_instances: num_instances,
            yaml_report_path,
            instances_by_exit_status: Vec::new(),
            completed: 0,
        }
    }

    pub fn n_completed(&self) -> usize {
        self.completed
    }

    pub fn total_instances(&self) -> usize {
        self.total_instances
    }

    pub fn on_instance_start(&mut self, _instance_id: &str) {}

    pub fn update_instance_status(&mut self, _instance_id: &str, _message: &str) {}

    pub fn on_instance_end(&mut self, instance_id: &str, exit_status: Option<&str>) {
        let key = exit_status.unwrap_or("None").to_string();
        if let Some((_, instances)) = self
            .instances_by_exit_status
            .iter_mut()
            .find(|(status, _)| status == &key)
        {
            instances.push(instance_id.to_string());
        } else {
            self.instances_by_exit_status
                .push((key, vec![instance_id.to_string()]));
        }
        self.completed += 1;
        let _ = self.save_overview_data_yaml();
    }

    pub fn on_uncaught_exception(&mut self, instance_id: &str, exception_name: &str) {
        self.on_instance_end(instance_id, Some(&format!("Uncaught {exception_name}")));
    }

    pub fn print_report(&self) {
        for (status, instances) in &self.instances_by_exit_status {
            println!("{status}: {}", instances.len());
            for instance in instances {
                println!("  {instance}");
            }
        }
    }

    pub fn overview_data(&self) -> Value {
        let mut statuses = Map::new();
        for (status, instances) in &self.instances_by_exit_status {
            statuses.insert(
                status.clone(),
                Value::Array(instances.iter().cloned().map(Value::String).collect()),
            );
        }
        json!({"instances_by_exit_status": statuses})
    }

    pub fn save_overview_data_yaml(&self) -> Result<()> {
        let Some(path) = &self.yaml_report_path else {
            return Ok(());
        };
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let text = serde_yaml_ng::to_string(&self.overview_data())?;
        std::fs::write(path, text).with_context(|| format!("failed to write {}", path.display()))
    }
}

