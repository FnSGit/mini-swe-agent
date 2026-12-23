# Rust port map

Measured with `rust-anything analyze . --whole-app --json --detail complete` on 2026-12-23.

Goal: pure Rust `rust/app` with zero Python fallback.

## Units

| Unit | Wave | State | Notes |
| --- | --- | --- | --- |
| `src/minisweagent/config/` | 0 | open | YAML/key-value config and merge; 3 exports |
| `src/minisweagent/config/benchmarks/` | 0 | open | built-in benchmark YAML |
| `src/minisweagent/run/extra/` | 0 | open | empty package |
| `src/minisweagent/utils/` | 0 | open | serialization helpers |
| `src/minisweagent/` (merged core) | 1 | open | agents/context/environments/models/run; dynamic imports are analyzer false positives for factory registries |
| `src/minisweagent/environments/extra/` | 2 | open | bubblewrap, contree, swerex, modal |
| `src/minisweagent/models/extra/` | 2 | open | roulette test model |
| `src/minisweagent/run/benchmarks/utils/` | 2 | open | batch progress helpers |
| `src/minisweagent/run/benchmarks/` | 3 | open | SWE-bench, SWE-bench single, ProgramBench |

## Entry points

`mini`, `mini-swe-agent`, `mini-extra`, `mini-e`, `src/minisweagent/__main__.py`, `run/hello_world.py`, `run/utilities/config.py`, `run/utilities/inspector.py`, `run/benchmarks/swebench.py`, `swebench_single.py`, `programbench.py`.

## Open questions

None. ADR-001 through ADR-008 record the accepted decisions.
