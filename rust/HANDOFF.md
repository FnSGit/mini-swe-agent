# Rust port handoff

Date: 2026-12-23
Branch: `blunt/dev-rust`
Worktree: `/home/fengshuai/orca/workspaces/mini-swe-agent/blunt-dev-rust`

## Current state

- Rust workspace: `rust/Cargo.toml`, package `mini-swe-agent` in `rust/app`.
- Implemented and tested:
  - config merge/YAML/key-value specs and Python-compatible trajectory JSON
  - Sextant HTTP model, deterministic model, tool-call parsing and cost lookup
  - local, Docker, Singularity, bubblewrap, Contree, SWE-ReX Docker and remote Modal-entry environments
  - full/truncate/compact context managers
  - `DefaultAgent` and `InteractiveAgent`
  - clap CLI for `mini`/`mini-swe-agent` with recorded help/error compatibility
  - benchmark helpers, dataset loading, progress YAML, preds files and submission copy
  - ratatui trajectory inspector and `mini-inspector` binary
- Verification:
  - `cargo fmt --manifest-path rust/Cargo.toml --all -- --check`
  - `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings`
  - `cargo test --manifest-path rust/Cargo.toml --workspace` → 63 passed
  - `rust-anything app replay . --build "cargo run --quiet --manifest-path rust/app/Cargo.toml --bin mini-swe-agent --"` → 18/18 passed, fallback 0% for recorded cases

## Blockers before lift

1. `rust-anything obligations . --check` reports 561 blockers: 555 obligations without recorded cases (export 399, command 4, flag 51, env 23, error-path 78) and 6 unattested families. The Python public API obligations are not covered by the Rust library and need either recorded cases, bindings, waivers, or a scoped obligation source.
2. `rust/app/src/main.rs` still contains `mod original`, `original::report_fallbacks()` and `original::run` for unported commands. Lift requires removing the Python fallback after every command is wired.
3. `mini-extra` actual subcommands (`config`, `inspect`, benchmark execution) and standalone benchmark entry points are not all routed through Rust yet; help/unknown cases are handled.
4. Modal sandbox creation requires the Modal Python SDK; `SwerexModalEnvironment` currently connects to a pre-created SWE-ReX endpoint (`rust/research/modal.md`).

## Next steps

1. Wire `mini-extra config`, `mini-extra inspect`, benchmark runners and `hello-world` to Rust.
2. Record/cover the remaining command, flag, env and error-path obligations.
3. Resolve Modal sandbox creation or obtain user approval for the pre-created endpoint limitation.
4. Remove the generated Python fallback and rerun `rust-anything app lift`.
