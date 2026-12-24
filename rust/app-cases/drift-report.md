# App drift

Original: 39/39 cases match

Build: `/home/fengshuai/orca/workspaces/mini-swe-agent/blunt-dev-rust/rust/app/target/debug/mini-swe-agent`: 39/39 cases match


## New examples

Documented but not recorded; `rust-anything app record .` (pass the same `--inputs <file>` if the recording used one, or the cases that came from it are removed) adds them.

- `all_entrypoints`
- `all_entrypoints config setup`
- `all_entrypoints config unset KEY`
- `all_entrypoints config unset ANTHROPIC_API_KEY`
- `all_entrypoints config edit`
- `all_entrypoints -c mini.yaml -c model.model_kwargs.temperature=0.5`
- `all_entrypoints -c swebench.yaml -c agent.step_limit=100`
- `all_entrypoints -c mini.yaml -c /path/to/model.yaml`
- `all_entrypoints swebench`
- `all_entrypoints swebench -c swebench_backticks.yaml`
- `all_entrypoints -c mini_textbased.yaml`
- `all_entrypoints config set OPENAI_API_KEY sk-test123`
- `all_entrypoints config set MSWEA_MODEL_NAME anthropic/claude-sonnet-4-5-20250929`
- `all_entrypoints swebench --output test/ --subset verified --split test --filter '^(django__django-11099)$'`
- `all_entrypoints -m moonshotai/kimi-k2-0905 --model-class openrouter`
- `all_entrypoints -m claude-sonnet-4-5-20250929 --model-class portkey`
- `all_entrypoints -m openai/gpt-5.2 --model-class litellm_response`
- `all_entrypoints config set`
- `all_entrypoints config unset MSWEA_MODEL_NAME`
- `all_entrypoints inspector`
- `all_entrypoints i`
- `all_entrypoints programbench --help`
- `all_entrypoints programbench --model anthropic/claude-sonnet-4-5-20250929 --workers 4`
- `all_entrypoints swebench --help`
- `all_entrypoints swebench --model anthropic/claude-sonnet-4-5-20250929 --subset verified --split test --workers 4`
- `all_entrypoints swebench-single --help`
- `all_entrypoints swebench-single --subset verified --split test --model anthropic/claude-sonnet-4-5-20250929 -i sympy__sympy-15599`
- `all_entrypoints swebench-single --subset verified --split test -m anthropic/claude-sonnet-4-5-20250929 -i 0`
