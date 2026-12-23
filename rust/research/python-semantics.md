# Python semantics research

Sources: existing Python source and tests in this repository.

## Facts

- `json.dumps(..., indent=2)` uses insertion order, two-space indentation and `ensure_ascii=True` by default.
- `recursive_merge` skips an `UNSET` sentinel and recursively merges dictionaries; explicit `0`, `false` and `""` are valid values.
- Python `str` indexing and slicing count code points; Rust `String` indexing is byte-based.
- `LocalEnvironment` starts a new process group, merges stderr into stdout, decodes UTF-8 with replacement, and kills the process group on timeout.
- Trajectory `info.config.agent_type`, `model_type` and `environment_type` contain Python dotted paths in existing fixtures.
- Python integers are arbitrary precision; core agent limits and counters are small but config values can arrive as JSON numbers.
- `GLOBAL_MODEL_STATS` enforces process-wide cost/call limits and is shared across batch workers.

## Decisions

- Use a dedicated Python-compatible pretty JSON writer for trajectory files.
- Keep legacy dotted type strings as constants only.
- Use explicit integer/float parsing and preserve JSON numbers where pass-through matters.
- Use `chars()` for user-visible string indexing.
- Inject `SharedModelStats` explicitly instead of a hidden global.
