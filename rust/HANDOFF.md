# Rust port handoff

Date: 2026-12-23
Branch: `blunt/dev-rust`
Latest commit: `45902bc`
Worktree: `/home/fengshuai/orca/workspaces/mini-swe-agent/blunt-dev-rust`
Remote branch: `origin/blunt/dev-rust`

## Current state

- Rust workspace: `rust/Cargo.toml`, package `mini-swe-agent` in `rust/app`.
- Implemented and tested:
  - config merge/YAML/key-value specs and Python-compatible trajectory JSON
  - Sextant HTTP model, deterministic model, tool-call parsing, Responses API, cache-aware cost lookup
  - local, Docker, Singularity, bubblewrap, Contree, SWE-ReX Docker and remote Modal-entry environments
  - full/truncate/compact context managers
  - `DefaultAgent` and `InteractiveAgent` with format-error handling and `confirm_exit`
  - Rust CLI routing for `mini`/`mini-swe-agent`, `mini-extra config`, `mini-extra inspect`, `config`, `inspector`, `hello-world`
  - benchmark helpers, dataset loading, progress YAML, preds files and submission copy
  - ratatui trajectory inspector and `mini-inspector` binary
- Review fixes already applied:
  - CLI environment dispatch no longer falls back to local
  - SWE-ReX random token and loopback port binding
  - whitelist regex start matching
  - local/process stdout pipe timeout handling for background children
  - FormatError cost charging and InteractiveAgent error handling
  - Responses API endpoint
  - context-window resolution usage
  - cache token billing
  - Contree per-execution timeout
  - inspector terminal restore guard
- Verification:
  - `cargo fmt --manifest-path rust/Cargo.toml --all -- --check`
  - `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings`
  - `cargo test --manifest-path rust/Cargo.toml --workspace` → 69 passed
  - `MSWEA_GLOBAL_CONFIG_DIR=/tmp/mini-swe-agent-record-global MSWEA_CONFIGURED=true MSWEA_SILENT_STARTUP=1 rust-anything app replay . --build "cargo run --quiet --manifest-path rust/app/Cargo.toml --bin mini-swe-agent --"` → 18/18 passed, fallback 0% for recorded cases

## Blockers before lift

1. `rust-anything obligations . --check` reports 561 blockers: 555 obligations without recorded cases (export 399, command 4, flag 51, env 23, error-path 78) and 6 unattested families. The Python public API exports are not covered by the Rust library and need either recorded cases, bindings, waivers, or a scoped obligation source.
2. `rust/app/src/main.rs` still contains `mod original`, `original::report_fallbacks()` and `original::run` for unported commands. Lift requires removing the Python fallback after every command is wired.
3. `mini-extra` benchmark subcommands and standalone `swebench` / `swebench-single` / `programbench` execution are still not routed through Rust; only their help/error cases are handled.
4. Modal sandbox creation requires the Modal Python SDK; `SwerexModalEnvironment` currently connects to a pre-created SWE-ReX endpoint (`rust/research/modal.md`).

## Resume checklist

1. `git fetch origin && git checkout blunt/dev-rust`.
2. Read `docs/superpowers/specs/2026-12-23-rust-port-design.md` and `rust/DECISIONS.md`.
3. Choose the lift scope:
   - strict: cover/bridge all 561 obligations and implement native Modal sandbox creation;
   - scoped: waive Python import API exports per ADR-001, cover CLI obligations, accept pre-created Modal endpoint.
4. Wire remaining benchmark CLI entry points and remove the generated fallback in `rust/app/src/main.rs`.
5. Run the verification commands above, then `rust-anything app lift .` and `rust-anything app drift .`.
