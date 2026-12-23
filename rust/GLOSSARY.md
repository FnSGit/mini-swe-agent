# Glossary

| Python term | Meaning | Rust name |
| --- | --- | --- |
| `DefaultAgent` | Linear query/execute loop with limits and trajectory saving | `agent::DefaultAgent` |
| `InteractiveAgent` | Human/confirm/yolo loop with confirmations and slash commands | `agent::InteractiveAgent` |
| `Model` | LLM query and message formatting protocol | `model::Model` |
| `LitellmModel` / provider models | Provider-specific model clients | `model::SextantModel` |
| `DeterministicModel` | Fixture-driven model used by tests | `model::DeterministicModel` |
| `Environment` | Command execution protocol | `environment::Environment` |
| `LocalEnvironment` | Local subprocess execution | `environment::LocalEnvironment` |
| `DockerEnvironment` | Docker/Podman container execution | `environment::DockerEnvironment` |
| `SingularityEnvironment` | Singularity/Apptainer execution | `environment::SingularityEnvironment` |
| `ContextManager` | Selects or compacts messages before model calls | `context::ContextManager` |
| `AgentConfig` | Agent limits, templates and output path | `agent::AgentConfig` |
| `Message` | Role/content/extra JSON message | `trajectory::Message` |
| `trajectory` | Serialized agent run, format `mini-swe-agent-1.1` | `trajectory` |
| `model_stats` | Cost and API call counters | `model::ModelStats` |
| `exit_status` | Final status such as `Submitted` or `LimitsExceeded` | `trajectory` extra field |
| `submission` | Final submitted output | `trajectory` extra field |
| `GLOBAL_MODEL_STATS` | Process-wide cost/call limits | `model::SharedModelStats` |
| `Sextant` | Local LLM proxy sidecar | `sextant` HTTP service |
