# Sextant integration research

Sources:

- `/home/fengshuai/projects/ai-agent/sextant/Cargo.toml`
- `/home/fengshuai/projects/ai-agent/sextant/README.md`
- `/home/fengshuai/projects/ai-agent/sextant/src/lib.rs`
- `/home/fengshuai/projects/ai-agent/sextant/src/proxy/streaming_proxy.rs`
- `/home/fengshuai/projects/ai-agent/sextant/src/proxy/integration_tests.rs`

## Facts

- `sextant` is a standalone binary and library, default listener `127.0.0.1:24080`.
- HTTP endpoints: `POST /v1/messages`, `POST /v1/chat/completions`, `POST /v1/responses`, `GET /v1/models`, `GET /health`.
- `GET /v1/models` returns tier/model metadata including `context_window`.
- Streaming and non-streaming responses include `x-sextant-provider` and `x-sextant-model` headers for the actual upstream route.
- `/admin/api/model-prices` returns provider/model price rows; prices may be null.
- Loopback listener is keyless; non-loopback requires API keys.
- The core forwarding function is `pub(crate)` and handlers depend on Topcoat, so in-process embedding is not the intended integration.

## Decision

Call sextant over local HTTP with `reqwest`. Keep tool-call parsing and the agent loop in the Rust agent. Use response headers for exact cost lookup and `/v1/models` for context-window defaults.

## Risks

- A running sextant may have no configured provider; configuration is dynamic in `admin.db`.
- Response usage carries tokens, not dollars.
- `x-sextant-model` is the real upstream model and may differ from the requested tier alias.
- Admin price lookup needs `SEXTANT_ADMIN_TOKEN` when configured.
