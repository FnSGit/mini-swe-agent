# `mini`

!!! abstract "概览"

    * `mini` 是一个 REPL 风格的交互式命令行界面，用于在本地环境中使用 mini-SWE-agent（相对于需要沙箱隔离或大规模批处理的工作流）。

<figure markdown="span">
  <div class="gif-container gif-container-styled" data-glightbox-disabled>
    <img src="https://github.com/SWE-agent/swe-agent-media/blob/main/media/mini/png/mini.png?raw=true"
         data-gif="https://github.com/SWE-agent/swe-agent-media/blob/main/media/mini/gif/mini.gif?raw=true"
         alt="mini" data-glightbox="false" width="600" />
  </div>
</figure>


## 命令行选项

常用的开关：

- `-h`/`--help`：显示帮助
- `-t`/`--task`：指定要运行的任务（否则系统会提示你输入）
- `-c`/`--config`：指定要使用的 config 文件，否则我们会使用 [`mini.yaml`](https://github.com/swe-agent/mini-swe-agent/blob/main/src/minisweagent/config/mini.yaml) 或 `MSWEA_MINI_CONFIG_PATH` 环境变量指定的 config（参见[全局配置](../advanced/global_configuration.md)）。
  只需指定 config 文件的名称即可，例如 `-c mini.yaml`（其解析方式参见[全局配置](../advanced/global_configuration.md)）。
- `-m`/`--model`：指定要使用的 model，否则我们会使用 `MSWEA_MODEL_NAME` 环境变量指定的 model（参见[全局配置](../advanced/global_configuration.md)）
- `-y`/`--yolo`：以 `yolo` 模式启动（见下文）

## 运行模式

`mini` 提供三种不同的运行模式

- `confirm`（`/c`）：LM 提出一个动作，用户被提示确认（按 Enter）或拒绝（输入一条拒绝消息）
- `yolo`（`/y`）：LM 给出的动作无需确认，立即执行
- `human`（`/u`）：由用户接管，自行输入并执行命令

你可以在 agent 等待输入的任意时刻使用 `/c`、`/y`、`/u` 命令在这些模式之间切换。
你也可以随时按 `Ctrl+C` 中断 agent，从而切换模式。

`mini` 默认以 `confirm` 模式启动。若要以 `yolo` 模式启动，可以在命令行中添加 `-y`/`--yolo`。

## 其他提示

- `mini` 会将你上一次运行的完整历史记录保存到你的全局 config 目录。
  启动 `mini` 时会打印该目录的路径。

## 实现

??? note "默认 config"

    - [Read on GitHub](https://github.com/swe-agent/mini-swe-agent/blob/main/src/minisweagent/config/mini.yaml)

    ```yaml
    --8<-- "src/minisweagent/config/mini.yaml"
    ```

??? note "运行脚本"

    - [Read on GitHub](https://github.com/swe-agent/mini-swe-agent/blob/main/src/minisweagent/run/mini.py)
    - [API reference](../reference/run/mini.md)

    ```python
    --8<-- "src/minisweagent/run/mini.py"
    ```

??? note "Agent 类"

    - [Read on GitHub](https://github.com/swe-agent/mini-swe-agent/blob/main/src/minisweagent/agents/interactive.py)
    - [API reference](../reference/agents/interactive.md)

    ```python
    --8<-- "src/minisweagent/agents/interactive.py"
    ```

{% include-markdown "zh/_footer.md" %}
