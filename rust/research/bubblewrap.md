# Bubblewrap environment research

Primary source: `src/minisweagent/environments/extra/bubblewrap.py`.

- Config: `cwd`, `env`, `timeout`, `executable` (`MSWEA_BUBBLEWRAP_EXECUTABLE` or `bwrap`), and `wrapper_args` with default bind mounts and namespace flags.
- Each environment creates a temporary working directory `minisweagent-<id>`.
- Command shape: `<bwrap> <wrapper_args> --bind <cwd> <cwd> --chdir <cwd> --setenv K V ... bash -c <command>`.
- Output merges stdout/stderr, UTF-8 replacement, timeout kills the child, and the submit marker is recognized.
- Cleanup removes the temporary working directory.

Rust adapter: `rust/app/src/environment/bubblewrap.rs`. It uses a native subprocess with process-group timeout and Drop cleanup.
