# 快速开始

!!! tip "安装选项"

    === "pip"

        使用 pip 在当前环境中安装 `mini`：

        ```bash
        pip install mini-swe-agent
        ```

        然后试用我们的命令行界面

        ```bash
        mini  # CLI
        mini-extra  # extra utilities
        ```

    === "uv (isolated)"

        使用 `uv`/`uvx`（[安装方式](https://docs.astral.sh/uv/getting-started/installation/)）直接运行 `mini` CLI。
        如果你只关心 CLI 而不需要 python 绑定，请使用这种方式（`mini` 会被安装在一个匿名虚拟环境中）。

        快速安装 + 运行：

        ```bash
        uvx mini-swe-agent  # CLI
        uvx --from mini-swe-agent mini-extra  # extra utilities
        ```

        永久安装

        ```bash
        uv tool install mini-swe-agent
        # then
        mini  # CLI
        mini-extra  # extra utilities
        ```

    === "pipx (isolated)"

        使用 pipx（[安装方式](https://pipx.pypa.io/stable/installation/)）直接运行 `mini` CLI。
        如果你只关心 CLI 而不需要 python 绑定，请使用这种方式（`mini` 会被安装在一个匿名虚拟环境中）。

        快速安装 + 运行：

        ```bash
        # CLI
        pipx run mini-swe-agent
        # Extra utilities
        pipx run --spec mini-swe-agent mini-extra
        ```

        或者进行持久化安装（推荐）：

        ```bash
        pipx install mini-swe-agent
        # then
        mini  # CLI
        mini-extra  # extra utilities
        ```

        如果调用后没有立即生效，你可能需要运行 `pipx ensurepath`。

    === "从源码/开发安装"

        用于开发，或者当你想要定制 agent 时：

        ```bash
        git clone https://github.com/SWE-agent/mini-swe-agent.git
        cd mini-swe-agent
        pip install -e .
        ```

        然后运行：

        ```bash
        mini  # CLI
        mini-extra  # extra utilities
        ```

        或者选择一个[运行脚本](https://github.com/SWE-agent/mini-swe-agent/tree/main/src/minisweagent/run)：

        ```bash
        python src/minisweagent/run/hello_world.py
        ```

        如果你打算贡献代码，请同时安装开发依赖
        以及 `pre-commit` 钩子：

        ```bash
        pip install -e '.[dev]'
        pip install pre-commit && pre-commit install
        ```

        要检查安装是否成功，你可以在根目录下运行 `pytest -n auto`。
        这会并行运行所有测试（大约需要 3 分钟）。

        请注意，仍有一些额外依赖默认不会被安装
        （基本上就是位于 `.../extra/...` 文件夹中的所有内容）。
        如果你确实想获得最完整的包，可以运行 `pip install -e '.[full]'`

!!! note "更新日志"

        关于近期的变更，请参阅 [github release notes](https://github.com/SWE-agent/mini-swe-agent/releases)。

!!! info "要升级到 v2 吗？"

        查看我们的 [v2 迁移指南](advanced/v2_migration.md)，了解所有变更以及如何更新你的代码。

!!! example "示例 Prompt"

        用以下示例 prompt 试用 mini-SWE-agent：

        - 在 `sudoku` 文件夹中用 python 实现一个数独求解器。确保代码库是模块化的，并且用 pytest 做了充分的测试。
        - 请在当前项目上运行 pytest，找出失败的单元测试并帮我修复它们。务必确保对最终方案进行测试。
        - 帮我通过添加简短的 docstring 和类型提示来为代码库补充文档和类型标注。

## 模型

!!! note "首次运行 `mini` 时应完成模型配置"

    * 如果你错过了配置向导，只需运行 `mini-extra config setup`
    * 更多信息请查看[模型配置快速上手](models/quickstart.md)。
    * 如果你想使用本地模型，请查看这份[指南](models/local_models.md)。

    提示：请始终在模型名称中包含提供商，例如 `anthropic/claude-...`。

!!! success "该用哪个模型？"

        对于大多数任务，我们推荐使用 `anthropic/claude-opus-4-6-20260205`。
        对于 openai 模型，我们推荐使用 `openai/gpt-5.4` 或 `openai/gpt-5.4-mini`。
        你可以在我们的 [SWE-bench (bash-only)](https://swebench.com) 排行榜上查看不同模型的得分。
