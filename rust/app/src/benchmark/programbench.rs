use anyhow::{Context, Result};
use std::path::Path;
use std::process::Command;

pub fn copy_submission_from_docker(
    executable: &str,
    container_id: &str,
    source: &str,
    destination: &Path,
) -> Result<()> {
    if let Some(parent) = destination.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let status = Command::new(executable)
        .args([
            "cp",
            &format!("{container_id}:{source}"),
            &destination.display().to_string(),
        ])
        .status()
        .with_context(|| format!("failed to invoke {executable} cp"))?;
    if !status.success() {
        anyhow::bail!("{executable} cp failed with {status}");
    }
    Ok(())
}
