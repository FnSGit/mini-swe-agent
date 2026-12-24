use crate::model::shared_stats;
use anyhow::{Context, Result};
use serde_json::Value;
use std::path::PathBuf;
use std::time::Instant;

pub struct RunBatchProgressManager {
    total_instances: usize,
    yaml_report_path: Option<PathBuf>,
    instances_by_exit_status: Vec<(Option<String>, Vec<String>)>,
    completed: usize,
    start: Instant,
}

fn format_timedelta(seconds: u64) -> String {
    let days = seconds / 86_400;
    let rest = seconds % 86_400;
    let hours = rest / 3_600;
    let minutes = (rest % 3_600) / 60;
    let secs = rest % 60;
    if days > 0 {
        format!(
            "{days} day{}, {hours}:{minutes:02}:{secs:02}",
            if days == 1 { "" } else { "s" }
        )
    } else {
        format!("{hours}:{minutes:02}:{secs:02}")
    }
}

fn shorten_str(text: &str, max_len: usize) -> String {
    if text.chars().count() > max_len {
        let cut: String = text.chars().take(max_len.saturating_sub(3)).collect();
        format!("{cut}...")
    } else {
        text.to_string()
    }
}

/// A YAML scalar as PyYAML's `yaml.dump` writes it for the simple strings in the report.
fn yaml_scalar(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let needs_quotes = text.is_empty()
        || text.starts_with([
            '-', '?', ':', ',', '[', ']', '{', '}', '#', '&', '*', '!', '|', '>', '\'', '"', '%',
            '@', '`', ' ',
        ])
        || text.ends_with(' ')
        || text.contains([':', '#', '\n', '\t', '"', '\''])
        || matches!(
            lower.as_str(),
            "null" | "~" | "true" | "false" | "yes" | "no" | "on" | "off"
        )
        || text.parse::<f64>().is_ok();
    if needs_quotes {
        format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
    } else {
        text.to_string()
    }
}

impl RunBatchProgressManager {
    pub fn new(num_instances: usize, yaml_report_path: Option<PathBuf>) -> Self {
        Self {
            total_instances: num_instances,
            yaml_report_path,
            instances_by_exit_status: Vec::new(),
            completed: 0,
            start: Instant::now(),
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
        let key = exit_status.map(str::to_string);
        if let Some((_, instances)) = self
            .instances_by_exit_status
            .iter_mut()
            .find(|(status, _)| *status == key)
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
            println!(
                "{}: {}",
                status.as_deref().unwrap_or("None"),
                instances.len()
            );
            for instance in instances {
                println!("  {instance}");
            }
        }
    }

    pub fn overview_data(&self) -> Value {
        let mut statuses = serde_json::Map::new();
        for (status, instances) in &self.instances_by_exit_status {
            statuses.insert(
                status.clone().unwrap_or_else(|| "null".to_string()),
                Value::Array(instances.iter().cloned().map(Value::String).collect()),
            );
        }
        serde_json::json!({"instances_by_exit_status": statuses})
    }

    /// Writes the report the way PyYAML's `yaml.dump(data, indent=4)` does: keys sorted, four
    /// space indent, list items at the key's indent, `null` for a missing exit status.
    pub fn save_overview_data_yaml(&self) -> Result<()> {
        let Some(path) = &self.yaml_report_path else {
            return Ok(());
        };
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut text = String::new();
        if self.instances_by_exit_status.is_empty() {
            text.push_str("instances_by_exit_status: {}\n");
        } else {
            text.push_str("instances_by_exit_status:\n");
            let mut entries: Vec<&(Option<String>, Vec<String>)> =
                self.instances_by_exit_status.iter().collect();
            entries.sort_by(|a, b| {
                (a.0.is_some(), a.0.as_deref().unwrap_or_default())
                    .cmp(&(b.0.is_some(), b.0.as_deref().unwrap_or_default()))
            });
            for (status, instances) in entries {
                let key = match status {
                    Some(status) => yaml_scalar(status),
                    None => "null".to_string(),
                };
                if instances.is_empty() {
                    text.push_str(&format!("    {key}: []\n"));
                } else {
                    text.push_str(&format!("    {key}:\n"));
                    for instance in instances {
                        text.push_str(&format!("    - {}\n", yaml_scalar(instance)));
                    }
                }
            }
        }
        std::fs::write(path, text).with_context(|| format!("failed to write {}", path.display()))
    }

    /// The final frame Rich's `Live` prints when stdout is not a terminal: the overall progress
    /// line, then the exit-status table.
    pub fn render_frame(&self) -> String {
        let width = crate::cli::logging::console_width();
        let cost = shared_stats().lock().unwrap().cost;
        let total = self.total_instances;
        let completed = self.completed;
        let percent = if total == 0 {
            0.0
        } else {
            100.0 * completed as f64 / total as f64
        };
        let pct_text = format!("{percent:>3.0}%");
        let elapsed_text = format_timedelta(self.start.elapsed().as_secs());
        let eta_text = if completed == 0 {
            String::new()
        } else {
            let remaining = (self.start.elapsed().as_secs_f64() / completed as f64)
                * (total - completed) as f64;
            format!("eta: {}", format_timedelta(remaining as u64))
        };
        let prefix = format!("  Overall Progress (${cost:.2}) ");
        let suffix = format!(" {completed}/{total} {pct_text} {elapsed_text} {eta_text}");
        let fixed = prefix.chars().count() + suffix.chars().count();
        let bar_width = 40usize.min(width.saturating_sub(fixed));
        let mut out = String::new();
        out.push_str(&prefix);
        out.push_str(&"━".repeat(bar_width));
        out.push_str(&suffix);

        if !self.instances_by_exit_status.is_empty() {
            let mut entries: Vec<&(Option<String>, Vec<String>)> =
                self.instances_by_exit_status.iter().collect();
            entries.sort_by_key(|entry| std::cmp::Reverse(entry.1.len()));
            let status_texts: Vec<String> = entries
                .iter()
                .map(|(status, _)| status.clone().unwrap_or_default())
                .collect();
            let count_texts: Vec<String> = entries
                .iter()
                .map(|(_, instances)| instances.len().to_string())
                .collect();
            let col1 = status_texts
                .iter()
                .map(|text| text.chars().count())
                .chain(std::iter::once("Exit Status".len()))
                .max()
                .unwrap_or(0)
                + 2;
            let col2 = count_texts
                .iter()
                .map(String::len)
                .chain(std::iter::once("Count".len()))
                .max()
                .unwrap_or(0)
                + 2;
            let col3 = 57usize.min(width.saturating_sub(4 + col1 + col2));
            let cell = |content: &str, col: usize, right: bool| -> String {
                let inner = col.saturating_sub(2);
                let text: String = content.chars().take(inner).collect();
                let padded = if right {
                    format!("{text:>inner$}")
                } else {
                    format!("{text:<inner$}")
                };
                format!(" {padded} ")
            };
            out.push('\n');
            out.push_str(&format!(
                "┏{}┳{}┳{}┓",
                "━".repeat(col1),
                "━".repeat(col2),
                "━".repeat(col3)
            ));
            out.push('\n');
            out.push_str(&format!(
                "┃{}┃{}┃{}┃",
                cell("Exit Status", col1, false),
                cell("Count", col2, false),
                cell("Most recent instances", col3, false)
            ));
            out.push('\n');
            out.push_str(&format!(
                "┡{}╇{}╇{}┩",
                "━".repeat(col1),
                "━".repeat(col2),
                "━".repeat(col3)
            ));
            for ((status, instances), count_text) in entries.iter().zip(count_texts.iter()) {
                let status_text = status.clone().unwrap_or_default();
                let joined = instances
                    .iter()
                    .rev()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ");
                let recent = shorten_str(&joined, 55);
                out.push('\n');
                out.push_str(&format!(
                    "│{}│{}│{}│",
                    cell(&status_text, col1, false),
                    cell(count_text, col2, true),
                    cell(&recent, col3, false)
                ));
            }
            out.push('\n');
            out.push_str(&format!(
                "└{}┴{}┴{}┘",
                "─".repeat(col1),
                "─".repeat(col2),
                "─".repeat(col3)
            ));
        }
        out
    }
}
