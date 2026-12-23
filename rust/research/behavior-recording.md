# Behavior recording

Date: 2026-12-23

## Recorded

`rust-anything app record . --inputs rust/app-cases/record-inputs.jsonl --fresh reference --no-traps --normalize timestamps --normalize uuids -- python3 reference/all_entrypoints.py`

Result: 18 stable cases in `rust/app-cases/`; `rust-anything app replay .` passes 18/18 with the Python reference.

Coverage:

- `mini` help, missing option value, unknown option, deterministic submit, missing config error.
- `mini-extra` help, config/inspect/swebench/swebench-single/programbench help, unknown subcommand.
- `hello-world`, `config`, `inspector`, `swebench`, `swebench-single`, `programbench` help.

## Excluded from app recording

Documented benchmark examples and generated semantic traps were excluded because they invoke real dataset downloads and write timestamped `exit_statuses_*.yaml` files, making the original nondeterministic. Benchmark behavior is covered by dedicated Rust tests and the original Python tests instead.

## Reference dispatcher

`reference/all_entrypoints.py` is a test-only dispatcher. The Rust runtime never imports or invokes it.
