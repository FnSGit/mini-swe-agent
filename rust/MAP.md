# Rust port map

Measured with `rust-anything analyze . --whole-app --json --detail complete` on 2026-12-23.
Lifted with `rust-anything app lift .` on 2026-12-24: `rust/app` is a pure Rust app.

## Units

| Unit | Wave | State | Rust crate / module | Notes |
| --- | --- | --- | --- | --- |
| `src/minisweagent/config/` | 0 | done | `minisweagent_rs::config` | YAML/key-value config and merge; built-in YAML embedded from `rust/minisweagent-rs/assets/config/` |
| `src/minisweagent/config/benchmarks/` | 0 | done | `minisweagent_rs::config::builtin` | built-in benchmark YAML |
| `src/minisweagent/run/extra/` | 0 | done | — | empty package |
| `src/minisweagent/utils/` | 0 | done | `minisweagent_rs::trajectory` | serialization helpers, Python-compatible JSON writer |
| `src/minisweagent/` (merged core) | 1 | done | `minisweagent_rs::{agent,context,environment,model,cli,port}` | agents/context/environments/models/run; dynamic imports replaced by registry |
| `src/minisweagent/environments/extra/` | 2 | done | `minisweagent_rs::environment::{bubblewrap,contree,modal,swerex}` | modal entry connects to a pre-created SWE-ReX endpoint |
| `src/minisweagent/models/extra/` | 2 | done | `minisweagent_rs::model` | deterministic test models |
| `src/minisweagent/models/` (provider HTTP) | 2 | done | `minisweagent_rs::model::provider` | direct OpenAI Chat/Anthropic Messages plus sextant default |
| runtime streaming/session extensions | — | done | `minisweagent_rs::model::stream`, `agent::session` | shared `llm-stream` SSE/accumulators; streaming sink, parallel tools, checkpoint/resume |
| `src/minisweagent/run/benchmarks/utils/` | 2 | done | `minisweagent_rs::benchmark::progress` | batch progress helpers |
| `src/minisweagent/run/benchmarks/` | 3 | done | `minisweagent_rs::benchmark` + `cli::benchmark` | SWE-bench, SWE-bench single, ProgramBench |

## Entry points

All routed through `rust/app` (`front_door_cli` → `units/minisweagent.rs` → `minisweagent_rs::port::run_cli`):
`mini`, `mini-swe-agent`, `mini-extra`, `mini-e`, `inspector`/`inspect`/`i`, `config`, `hello-world`,
`swebench`, `swebench-single`, `programbench`. Standalone `mini-inspector` binary uses `port::run_inspector`.

## Verification

- `cargo fmt --manifest-path rust/Cargo.toml --all -- --check`
- `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings`
- `cargo test --manifest-path rust/Cargo.toml --workspace`
- `PATH="$PWD/reference:$PATH" rust-anything app replay . --build "cargo run --quiet --manifest-path rust/app/Cargo.toml --bin mini-swe-agent --"` → 39/39, fallback 0%
- `PATH="$PWD/reference:$PATH" rust-anything app drift .` → original and port 39/39 match; unrecorded doc examples listed in `rust/app-cases/drift-report.md`

## Open questions

None. ADR-001 through ADR-033 record the accepted decisions.
