# SWE-ReX protocol

Primary source: installed `swerex 1.4.0` under `.venv/lib/python3.14/site-packages/swerex`.

- Remote runtime is HTTP.
- Auth header: `X-API-Key: <token>` when configured.
- Idempotency header: `X-Request-ID`.
- Liveness: `GET /is_alive`.
- Execute command: `POST /execute` with `{command, timeout, shell, check, error_msg, env, cwd, merge_output_streams}`.
- Response: `{stdout, stderr, exit_code}`.
- Docker deployment runs a container serving `swerex-remote --auth-token <token>` on port 8000, mapped to a free host port.
- Modal deployment creates a Modal sandbox using the Modal Python SDK and then talks to the same SWE-ReX HTTP runtime.

Rust adapter: `rust/app/src/environment/swerex.rs`. It implements the native HTTP runtime and Docker deployment. `SwerexModalEnvironment` requires a pre-created SWE-ReX endpoint because Modal sandbox creation is not available without the Modal SDK.
