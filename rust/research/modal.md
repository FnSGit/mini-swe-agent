# Modal integration research

Primary source: `swerex 1.4.0` `swerex/deployment/modal.py` and installed `modal 1.7.1`.

- `ModalDeployment` creates a `modal.Sandbox` through the Modal Python SDK, exposes port 8880 via a tunnel, then connects `RemoteRuntime` to the tunnel URL with an auth token.
- Sandbox image construction supports Dockerfile, registry image, ECR image, pipx installation, and arbitrary `modal_sandbox_kwargs`.
- The Modal SDK is the only primary implementation inspected; no stable standalone HTTP endpoint for sandbox creation was found in the SDK surface used by SWE-ReX.
- The Rust adapter supports connecting to a pre-created SWE-ReX Modal endpoint (`host`, optional `port`, `auth_token`). It does not claim to create Modal sandboxes without the Modal SDK.

Blocker: full automatic Modal sandbox creation needs either a documented Modal HTTP/CLI protocol or a separately maintained Rust Modal client. Do not silently invoke Python from the Rust runtime.
