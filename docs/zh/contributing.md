# ❤️ 贡献

我们非常欢迎贡献！

## 需要帮助的方向

- 文档、示例、教程等。特别是，我们正在寻找：
    - 该库在实际中被使用的示例
    - [cookbook](advanced/cookbook.md) 的更多示例
- 支持更多 model（凡是 `litellm` 无法开箱即用的都可以）
- 支持更多 environment 与部署方式（例如，把它作为 GitHub action 运行等）
- 看看 [issues](https://github.com/SWE-agent/mini-swe-agent/issues)，寻找标记为 `good-first-issue` 或 `help-wanted` 的 issue（请先阅读下面的准则）

## 设计与架构

- `mini-swe-agent` 力求精简、易于 hack，并保持高质量的代码。
- 要扩展功能，我们更倾向于新增一个四组件之一的新版本（见 [cookbook](advanced/cookbook.md)），而不是让现有组件变得更复杂。
- 组件应当相对自包含，但如果有可以共享的工具代码，就添加一个 `utils` 文件夹（比如[这个](https://github.com/SWE-agent/mini-swe-agent/tree/main/src/minisweagent/models/utils)）。但请保持简单！
- 如果你的组件比较特定，就把它放进 `extra` 文件夹（比如[这个](https://github.com/SWE-agent/mini-swe-agent/tree/main/src/minisweagent/run/extra)）
- 我们的目标读者是任何不介意改一点代码（尤其是运行脚本）来得到自己想要结果的人。
- 因此，并非所有东西都需要通过 config 文件来配置，但应该能轻松地创建一个运行脚本来利用它。
- 许多 LM 会写出非常冗长的代码——请把它清理干净！测试也一样。它们应当保持简洁易读。
- 请安装 `pre-commit`（`pip install pre-commit && pre-commit install`），并在提交前运行它。这会强制执行我们的风格规范。

## 开发环境搭建

请务必按照 [quickstart.md](quickstart.md) 中的开发环境搭建说明操作。

之后你可以用 `pytest -n auto` 运行 `pytest`（这会在所有核心上并行执行测试以加速）。

## 翻译

中文译文位于 `docs/zh/`，与 `docs/` 逐页对应。修改英文页面或新增页面后：

```bash
python scripts/translate_docs.py                  # translate new or changed pages
python scripts/translate_docs.py usage/mini.md    # restrict to path suffixes
python scripts/translate_docs.py --force          # retranslate everything
python scripts/translate_docs.py --check          # verify the mirror, no model calls
```

脚本调用 OpenAI 兼容接口（`TRANSLATE_BASE_URL`、`TRANSLATE_MODEL`，默认是提供 `qwen4-35b` 的本地代理），校验代码围栏、链接、mkdocs 指令、admonition 类型与 HTML 标签在翻译后保持一致，并把每个已翻译页面的源文件哈希记录在 `docs/zh/.translate-manifest.json`。

{% include-markdown "zh/_footer.md" %}
