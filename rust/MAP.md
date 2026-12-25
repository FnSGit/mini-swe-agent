# Rust port map

Measured with `rust-anything analyze . --whole-app --json --detail complete` on 2026-12-23.
Lifted with `rust-anything app lift .` on 2026-12-24; runtime crate split completed on 2026-12-25.

## Crates

| Crate | Responsibility |
| --- | --- |
| `minisweagent-core` | Messages, tools, model/environment/context contracts, agent runtime, events, limits, cancellation |
| `minisweagent-providers` | Sextant, OpenAI Chat, Anthropic Messages, deterministic models, streaming adapters |
| `minisweagent-envs` | local, docker, singularity, bubblewrap, contree, SWE-ReX |
| `minisweagent-compat` | Config, Python-compatible trajectory, CLI, benchmark, inspector, interactive agent, BashTool assembly |
| `minisweagent-rs` | Compatibility facade preserving existing import paths |
| `app` | `mini-swe-agent` / `mini-inspector` front door |
| `core-example` | External embedding example depending only on `minisweagent-core` |

## Python units

| Unit | State | Rust crate / module | Notes |
| --- | --- | --- | --- |
| `src/minisweagent/config/` | done | `minisweagent_compat::config` | YAML/key-value config; built-in YAML embedded from `rust/minisweagent-compat/assets/config/` |
| `src/minisweagent/config/benchmarks/` | done | `minisweagent_compat::config::builtin` | built-in benchmark YAML |
| `src/minisweagent/run/extra/` | done | — | empty package |
| `src/minisweagent/utils/` | done | `minisweagent_compat::trajectory` | Python-compatible JSON writer |
| `src/minisweagent/` (merged core) | done | `minisweagent_core` + `minisweagent_compat::{agent,context,model,cli,port}` | generic runtime plus compatibility assembly |
| `src/minisweagent/environments/extra/` | done | `minisweagent_envs::{bubblewrap,contree,modal,swerex}` | modal connects to a pre-created SWE-ReX endpoint |
| `src/minisweagent/models/extra/` | done | `minisweagent_providers::deterministic` | deterministic test model |
| `src/minisweagent/models/` (provider HTTP) | done | `minisweagent_providers::{provider,sextant,stream}` | direct OpenAI/Anthropic plus sextant |
| runtime streaming/session extensions | done | `minisweagent_core::runtime` + `minisweagent_compat::agent::session` | shared `llm-stream`; streaming, parallel tools, checkpoint/resume |
| `src/minisweagent/run/benchmarks/utils/` | done | `minisweagent_compat::benchmark::progress` | batch progress helpers |
| `src/minisweagent/run/benchmarks/` | done | `minisweagent_compat::benchmark` + `cli::benchmark` | SWE-bench, SWE-bench single, ProgramBench |

## Entry points

All routed through `rust/app` (`front_door_cli` → `units/minisweagent.rs` → `minisweagent_rs::port::run_cli`):
`mini`, `mini-swe-agent`, `mini-extra`, `mini-e`, `inspector`/`inspect`/`i`, `config`, `hello-world`,
`swebench`, `swebench-single`, `programbench`. Standalone `mini-inspector` uses `port::run_inspector`.

## Verification

- `cargo fmt --manifest-path rust/Cargo.toml --all -- --check`
- `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings`
- `cargo test --manifest-path rust/Cargo.toml --workspace`
- `cargo tree --manifest-path rust/Cargo.toml -p minisweagent-core` → no CLI/TUI/benchmark/HTTP dependencies
- `cargo check --manifest-path rust/Cargo.toml -p minisweagent-rs --no-default-features`
- `cargo run --manifest-path rust/Cargo.toml -p minisweagent-core-example`
- `PATH="$PWD/reference:$PATH" rust-anything app replay . --build "cargo run --quiet --manifest-path rust/app/Cargo.toml --bin mini-swe-agent --"` → 39/39, fallback 0%
- `PATH="$PWD/reference:$PATH" rust-anything app drift .` → original and port 39/39 match; unrecorded doc examples listed in `rust/app-cases/drift-report.md`

## Open questions

None. ADR-001 through ADR-034 record the accepted decisions.
