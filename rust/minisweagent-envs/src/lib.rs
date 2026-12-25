//! Environment implementations for mini-SWE-agent.

pub mod bubblewrap;
pub mod contree;
pub mod docker;
pub mod local;
pub mod modal;
pub mod process;
pub mod singularity;
pub mod swerex;

pub use bubblewrap::{BubblewrapEnvironment, BubblewrapEnvironmentConfig};
pub use contree::{ContreeConfig, ContreeEnvironment};
pub use docker::{DockerEnvironment, DockerEnvironmentConfig};
pub use local::{LocalEnvironment, LocalEnvironmentConfig};
pub use minisweagent_core::{Action, Environment, ExecOptions, ExecutionOutput};
pub use modal::{SwerexModalConfig, SwerexModalEnvironment};
pub use singularity::{SingularityEnvironment, SingularityEnvironmentConfig};
pub use swerex::{SweRexConfig, SweRexEnvironment, SwerexDockerConfig, SwerexDockerEnvironment};

pub const LOCAL_ENVIRONMENT_TYPE: &str = "minisweagent.environments.local.LocalEnvironment";
pub const DOCKER_ENVIRONMENT_TYPE: &str = "minisweagent.environments.docker.DockerEnvironment";

fn detect_submit(output: &str) -> Option<String> {
    let trimmed = output.trim_start();
    let mut lines = trimmed.split_inclusive('\n');
    let first = lines.next()?;
    if first.trim() == "COMPLETE_TASK_AND_SUBMIT_FINAL_OUTPUT" {
        Some(lines.collect())
    } else {
        None
    }
}

pub fn apply_submit_marker(mut output: ExecutionOutput) -> ExecutionOutput {
    if output.returncode == 0 {
        output.submitted = detect_submit(&output.output);
    }
    output
}
