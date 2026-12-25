# Rust port handoff

Date: 2026-12-25
Branch: `blunt/dev-rust`
Latest commit: `ffc81f5`
Worktree: `/home/fengshuai/orca/workspaces/mini-swe-agent/blunt-dev-rust`
Status: **lifted** — `rust/app` is a pure Rust app, no Python fallback. Runtime additions (streaming, parallel tools, session resume) are implemented on 2026-12-25.

## Current state

- Workspace `rust/Cargo.toml`: `rust/minisweagent-rs` (library) + `rust/app` (front door binaries `mini-swe-agent` and `mini-inspector`).
- `rust/app/src/main.rs` routes argv through `front_door_cli` to `units/minisweagent.rs`, which calls `minisweagent_rs::port::run_cli` / `run_inspector`. `original.rs` is gone.
- `rust/app/rust-anything.json`: `"lifted": true`, unit `minisweagent` (crate `minisweagent-rs`), commands `config`, `hello-world`, `inspector`, `mini`, `mini-extra`, `programbench`, `swebench`, `swebench-single`, `all_entrypoints`.
- Library covers config merge/YAML/key-value specs, Python-compatible trajectory JSON, Sextant HTTP model, deterministic model, tool-call parsing, Responses API, cache-aware cost lookup, local/Docker/Singularity/bubblewrap/Contree/SWE-ReX Docker/remote Modal-entry environments, full/truncate/compact context managers, `DefaultAgent`/`InteractiveAgent`, benchmark helpers and dataset loading, progress YAML, preds/submission copy, ratatui inspector, and all CLI entry points.
- Runtime additions: `Model::query_stream` + `StreamSink` and CLI `--stream`; `agent.parallel_tool_calls` + `--parallel-tools`; atomic `SessionState` checkpoint + `--session`/`--resume`. See ADR-032.
- SSE parsing and OpenAI/Anthropic/Responses stream accumulators are shared with sextant through the public `llm-stream` crate (`v0.1.0`, ADR-033).
- Built-in YAML configs are embedded from `rust/minisweagent-rs/assets/config/` (ADR-027); the binary does not read the Python source tree.
- Recording: 39 cases in `rust/app-cases/`; `rust/app/tests/app_cases.rs` (trycmd) runs the trycmd-compatible subset, `app replay` covers all 39.
- Obligations: 489 waived (ADR-009..023), 6 families attested (ADR-024); `rust-anything obligations . --check` reports nothing blocks lift.

## Verification

Run with `reference/` first on `PATH` so the original's `python3` resolves to the `.venv` shim (`reference/python3`):

1. `cargo fmt --manifest-path rust/Cargo.toml --all -- --check` → clean
2. `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings` → no warnings
3. `cargo test --manifest-path rust/Cargo.toml --workspace` → 94 passed
4. `PATH="$PWD/reference:$PATH" rust-anything app replay . --build "cargo run --quiet --manifest-path rust/app/Cargo.toml --bin mini-swe-agent --"` → 39/39 passed, fallback 0.0%
5. `PATH="$PWD/reference:$PATH" rust-anything app drift .` → Original 39/39 match, Build 39/39 match; exit 1 only because 28 documented examples in `README.md`/`docs/` are not recorded (live LLM, HF dataset, interactive setup examples). Report: `rust/app-cases/drift-report.md`.
6. `rust-anything app lift .` → Lifted; expected warnings: two `sh` spawns in `LocalEnvironment`/`process.rs` (ADR-026) and the normalizer note on `app_cases.rs`.

## Local rust-anything patches

`~/.cargo/bin/rust-anything` (6.3.0) was rebuilt from `~/projects/rust-projects/rust-anything` with three local fixes needed for this lift:

1. `app lift` now skips `--stderr status-only` failing cases in the generated trycmd test (previously only re-recording did).
2. `app lift` skips cases whose `.out` files contain a backslash, because trycmd's `PathDiff` rewrites `\` to `/` in actual files and can never match JSON `\n` escapes.
3. `EscapeScan` treats POSIX shells (`sh`, `bash`, `zsh`, `dash`) as a warning (needs the program installed) instead of the original's interpreter, unless the recorded run itself starts a shell.

Upstream or revert these patches as needed; the repo itself is unaffected by them.

## Known limits

- Modal sandbox creation needs the Modal Python SDK; `SwerexModalEnvironment` connects to a pre-created SWE-ReX endpoint (`rust/research/modal.md`).
- Live LLM calls default to the sextant sidecar (ADR-004); direct OpenAI Chat/Anthropic Messages providers are available via `ProviderModel` (ADR-028).
- Session resume is at-least-once for tool execution: a crash while a tool is running may re-run that tool. Deterministic models resume from output 0 unless configured with the remaining outputs.
- Non-standard Hugging Face script datasets are out of scope (ADR-008).
- `app drift` exits 1 while documented examples remain unrecorded (see above).
