# ❤️ Contributing

We happily accept contributions!

## Areas of help

- Documentation, examples, tutorials, etc. In particular, we're looking for
    - examples of how this library is used in the wild
    - additional examples for the [cookbook](advanced/cookbook.md)
- Support for more models (anything where `litellm` doesn't work out of the box)
- Support for more environments & deployments (e.g., run it as a github action, etc.)
- Take a look at the [issues](https://github.com/SWE-agent/mini-swe-agent/issues) and look for issues marked `good-first-issue` or `help-wanted` (please read the guidelines below first)

## Design & Architecture

- `mini-swe-agent` aims to stay minimalistic, hackable, and of high quality code.
- To extend features, we prefer to add a new version of the one of the four components (see [cookbook](advanced/cookbook.md)), rather than making the existing components more complex.
- Components should be relatively self-contained, but if there are utilities that might be shared, add a `utils` folder (like [this one](https://github.com/SWE-agent/mini-swe-agent/tree/main/src/minisweagent/models/utils)). But keep it simple!
- If your component is a bit more specific, add it into an `extra` folder (like [this one](https://github.com/SWE-agent/mini-swe-agent/tree/main/src/minisweagent/run/extra))
- Our target audience is anyone who doesn't shy away from modifying a bit of code (especially a run script) to get what they want.
- Therefore, not everything needs to be configurable with the config files, but it should be easy to create a run script that makes use of it.
- Many LMs write very verbose code -- please clean it up! Same goes for the tests. They should still be concise and readable.
- Please install `pre-commit` (`pip install pre-commit && pre-commit install`) and run it before committing. This will enforce our style guide.

## Development setup

Make sure to follow the dev setup instructions in [quickstart.md](quickstart.md).

After that you can run `pytest` with `pytest -n auto` (this parallelizes the tests across all cores for speedup).

## Translations

The Chinese translation lives in `docs/zh/` and mirrors `docs/` page by page. After changing an English page, or after adding a new one:

```bash
python scripts/translate_docs.py                  # translate new or changed pages
python scripts/translate_docs.py usage/mini.md    # restrict to path suffixes
python scripts/translate_docs.py --force          # retranslate everything
python scripts/translate_docs.py --check          # verify the mirror, no model calls
```

The script calls an OpenAI-compatible endpoint (`TRANSLATE_BASE_URL`, `TRANSLATE_MODEL`, by default a local proxy serving `qwen4-35b`), verifies that code fences, links, mkdocs directives, admonition types and HTML tags survive the translation, and records the source hash of every translated page in `docs/zh/.translate-manifest.json`.

{% include-markdown "_footer.md" %}
