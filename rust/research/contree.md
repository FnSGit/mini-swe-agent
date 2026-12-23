# Contree protocol

Primary source: installed `contree-sdk 0.3.6` under `.venv/lib/python3.14/site-packages/contree_sdk`.

- HTTP REST API, not gRPC.
- Auth headers: `Authorization: Bearer <token>` and `Project: <project_id>`.
- Image import: `POST /v1/images/import` with `{registry: {url, credentials?}, tag, timeout}`, returning `{"uuid": operation_id}`.
- Existing tag lookup: `GET /v1/inspect/?tag=<tag>`.
- Operation polling: `GET /v1/operations/{operation_id}`; statuses `ASSIGNED`, `PENDING`, `EXECUTING`, `SUCCESS`, `FAILED`, `CANCELLED`.
- Command execution: `POST /v1/instances` with `command`, `image`, `hostname`, `args`, `shell`, `env`, `cwd`, `disposable`, `timeout`, `stdin`, `files`, `truncate_output_at`, `preserve_env`; returns an operation uuid.
- Operation metadata carries `state.exit_code`, `state.timed_out`, and `stdout`/`stderr` stream descriptions encoded as `base64` or `ascii`.

Rust adapter: `rust/app/src/environment/contree.rs`. It uses native `reqwest`, imports images, polls operations and decodes stdout/stderr.
