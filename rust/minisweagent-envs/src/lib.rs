//! Environment implementations for mini-SWE-agent.

pub use minisweagent_core::{Action, Environment, ExecOptions, ExecutionOutput};

#[cfg(feature = "bubblewrap")]
pub mod bubblewrap;
#[cfg(feature = "contree")]
pub mod contree;
#[cfg(feature = "docker")]
pub mod docker;
#[cfg(feature = "local")]
pub mod local;
#[cfg(feature = "swerex")]
pub mod modal;
#[cfg(any(
    feature = "local",
    feature = "docker",
    feature = "singularity",
    feature = "bubblewrap",
    feature = "swerex"
))]
pub mod process;
#[cfg(feature = "singularity")]
pub mod singularity;
#[cfg(feature = "swerex")]
pub mod swerex;

#[cfg(feature = "bubblewrap")]
pub use bubblewrap::{BubblewrapEnvironment, BubblewrapEnvironmentConfig};
#[cfg(feature = "contree")]
pub use contree::{ContreeConfig, ContreeEnvironment};
#[cfg(feature = "docker")]
pub use docker::{DockerEnvironment, DockerEnvironmentConfig};
#[cfg(feature = "local")]
pub use local::{LocalEnvironment, LocalEnvironmentConfig};
#[cfg(feature = "swerex")]
pub use modal::{SwerexModalConfig, SwerexModalEnvironment};
#[cfg(feature = "singularity")]
pub use singularity::{SingularityEnvironment, SingularityEnvironmentConfig};
#[cfg(feature = "swerex")]
pub use swerex::{SweRexConfig, SweRexEnvironment, SwerexDockerConfig, SwerexDockerEnvironment};

#[cfg(feature = "local")]
pub const LOCAL_ENVIRONMENT_TYPE: &str = "minisweagent.environments.local.LocalEnvironment";
#[cfg(feature = "docker")]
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
