# Interactive Sextant Setup Implementation Plan

**Goal:** Make first-run configuration usable without reading docs: discover sextant models, present a numbered menu, and persist the selection.

**Architecture:** Keep the existing non-interactive setup path unchanged for replay compatibility. Terminal setup uses blocking `reqwest` to fetch `/v1/models`, deduplicates model IDs, and writes `MSWEA_MODEL_NAME`, `SEXTANT_BASE_URL`, and `MSWEA_CONFIGURED` without asking for provider API keys.

**Tech Stack:** Rust, reqwest blocking client, serde_json, portable-pty integration tests.

**Spec:** `docs/superpowers/specs/2026-12-25-interactive-sextant-setup-design.md`

## Global Constraints

- Preserve all 39 recorded CLI cases, including non-interactive `config setup`.
- Do not print or persist provider secrets.
- Default sextant URL remains `http://127.0.0.1:24080`.
- First run with no `MSWEA_CONFIGURED=true` must invoke the same interactive wizard.

## Review Focus

- Sextant unreachable: fall back to a manual model prompt without looping or blocking.
- Duplicate `/v1/models` rows: show one selectable entry per model ID.
- Custom base URL ending in `/v1`: avoid `/v1/v1/models`.
- Invalid menu input: re-prompt until a valid selection or manual model is entered.
- Non-interactive stdin: retain the legacy prompt sequence and recorded output.

---

### Task 1: Sextant model discovery and menu parsing

**Files:**
- Modify: `rust/minisweagent-compat/src/cli/mod.rs`
- Test: `rust/app/tests/config_setup_pty.rs`

**Interfaces:**
- Produces: `SetupModel { id: String, tier: Option<String>, context_window: Option<u64> }`, `parse_setup_models(&Value) -> Result<Vec<SetupModel>>`, `fetch_setup_models(&str) -> Result<Vec<SetupModel>>`.

- [ ] Add unit tests for deduplication, tier aliases, and missing optional fields; watch them fail.
- [ ] Implement parsing and fetching with a short timeout and `/v1` aware URL joining.
- [ ] Run the focused tests and verify they pass.

### Task 2: Interactive setup wizard and first-run trigger

**Files:**
- Modify: `rust/minisweagent-compat/src/cli/mod.rs`
- Modify: `rust/README.md`

**Interfaces:**
- Consumes: Task 1 helpers.
- Produces: `run_interactive_setup() -> Result<()>`, `run_legacy_setup() -> Result<()>`, `run_setup() -> Result<()>`.

- [ ] Add a PTY integration test that serves `/v1/models`, runs `./mini-swe-agent config setup`, selects a menu entry, and asserts the global `.env` contents; watch it fail.
- [ ] Implement the numbered menu, custom URL retry, manual fallback, and secret-free persistence.
- [ ] Route terminal setup to the wizard and non-terminal setup to the legacy path; verify first-run uses `run_setup`.
- [ ] Update README setup documentation and run focused tests.

### Task 3: Regression and review

- [ ] Run `cargo fmt --all -- --check`.
- [ ] Run `cargo clippy --workspace --all-targets -- -D warnings`.
- [ ] Run `cargo test --workspace`.
- [ ] Run `rust-anything app replay` and `app drift`.
- [ ] Run LSP diagnostics on changed Rust files.
- [ ] Review the final diff for configuration regressions and commit.
