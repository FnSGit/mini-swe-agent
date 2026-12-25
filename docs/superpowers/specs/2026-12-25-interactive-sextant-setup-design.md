# Interactive Sextant Setup Design

## Intent

A first-time user should be able to run the Rust CLI, see the models sextant already offers, choose one by number, and start an agent without reading configuration docs or inventing provider API-key variable names.

## Goals

- `./mini-swe-agent config setup` discovers sextant at `SEXTANT_BASE_URL` or `http://127.0.0.1:24080`.
- Fetch `/v1/models`, deduplicate model IDs, and show tier aliases plus concrete models as a numbered menu.
- Persist `MSWEA_MODEL_NAME`, `SEXTANT_BASE_URL`, and `MSWEA_CONFIGURED=true`.
- Do not ask for provider API keys in sextant mode; sextant owns provider credentials.
- First run without `MSWEA_CONFIGURED=true` invokes the same wizard.
- If sextant is unreachable, allow a custom URL retry and then a manual model-name fallback.
- Preserve the existing non-interactive setup output for recorded CLI compatibility.

## Non-goals

- No direct OpenAI/Anthropic provider wizard in this change.
- No provider management UI; providers remain managed by sextant.
- No changes to model routing or request protocols.

## Constraints

- Setup HTTP requests must time out quickly and must not loop indefinitely.
- Model IDs duplicated by tier must appear once in the menu.
- Custom base URLs ending in `/v1` must not produce `/v1/v1/models`.
- Secrets must never be printed.

## Approaches considered

1. **Sextant-first numbered wizard (chosen):** lowest friction for the default architecture; reuses sextant's model catalog and credentials.
2. **Manual prompt plus model menu:** simpler, but still asks users to understand API-key names that sextant makes unnecessary.
3. **Full provider wizard:** supports direct providers, but adds protocol, URL, and key branches beyond the immediate need.

## Behavior

Terminal `config setup`:

1. Resolve the sextant URL from the environment or default.
2. Fetch and parse the model catalog.
3. Show numbered choices with tier and context window.
4. Accept a number, a model ID, or Enter for the highlighted default.
5. Save the selection and mark configuration complete.

If discovery fails, prompt for a custom sextant URL and retry once. If that also fails, prompt for a model name manually and save the URL for later use.

Non-terminal `config setup` retains the legacy model/API-key prompt sequence so existing replay cases remain byte-compatible.
