# `mini-extra config`

!!! abstract "概览"

    * `mini-extra config` 是用于管理全局配置文件的工具。
    * 可通过 `mini-extra config` 或 `mini-e config` 快速启动它。

## 命令

### `setup`

交互式配置向导，帮助你配置默认 model 和 API key。

```bash
mini-extra config setup
```

它会提示你输入：

1. 你的默认 model（例如 `anthropic/claude-sonnet-4-5-20250929`）
2. 你的 API key 名称和值（例如 `ANTHROPIC_API_KEY`）

### `set`

在全局配置文件中设置某个特定的键。

```bash
# example: set default model
mini-extra config set MSWEA_MODEL_NAME anthropic/claude-sonnet-4-5-20250929
# or interactively
mini-extra config set
```

### `unset`

从全局配置文件中移除某个键。

```bash
mini-extra config unset MSWEA_MODEL_NAME
```

### `edit`

在你的默认编辑器中打开全局配置文件（使用 `$EDITOR` 或 `nano`）。

```bash
mini-extra config edit
```

## 配置键

有关更多配置选项，请参阅[全局配置](../advanced/global_configuration.md)。

## 实现

??? note "运行脚本"

    - [在 GitHub 上阅读](https://github.com/swe-agent/mini-swe-agent/blob/main/src/minisweagent/run/utilities/config.py)
    - [API 参考](../reference/run/config.md)

    ```python
    --8<-- "src/minisweagent/run/utilities/config.py"
    ```

{% include-markdown "zh/_footer.md" %}
