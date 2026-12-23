# YAML 配置文件

!!! abstract "Agent 配置文件"

    * 你可以使用 YAML 配置文件来配置 agent 的行为。本指南将介绍具体做法。
    * 你应该已经熟悉[快速开始指南](../quickstart.md)。
    * 关于全局 environment 设置（API key、默认 model 等，基本上任何可以通过环境变量设置的内容），请参阅[全局配置](global_configuration.md)。
    * 想要了解更多？请参阅 [python bindings](cookbook.md)，了解如何子类化并开发你自己的 agent。

## 整体结构

配置文件如下所示：

??? note "配置文件"

    ```yaml
    --8<-- "src/minisweagent/config/mini.yaml"
    ```

我们使用以下顶层键：

- `agent`：Agent 配置（prompt 模板、成本上限等）
- `environment`：Environment 配置（如果你想运行在 docker 容器中等）
- `model`：Model 配置（model 名称、推理强度等）
- `run`：运行配置（输出文件等）

## Agent 配置

不同的 agent 类可能具有略有差异的配置选项。
你可以在 [API reference](../reference/agents/default.md) 中找到完整的选项列表。

要使用不同的 agent 类，你可以将 `agent_class` 键设置为你想使用的 agent 类的名称，
甚至设置为一个导入路径（这样即使你自己的自定义 agent 类尚未包含在 mini-SWE-agent 包中，也可以使用它）。

### 上下文管理

默认情况下，当对话达到 model 上下文窗口的 90% 时，agent 会对其进行压缩：
它会要求 model 总结目前的工作，并从该总结继续。
上下文窗口来自 model（如果未知，请参阅[这里](../models/troubleshooting.md#unknown-context-window)）。
你可以通过 `context` 键更改此行为：

```yaml
agent:
  context:
    context_class: compact  # default. Alternatives: truncate (drop the oldest turns), full (always send everything)
    threshold: 0.9
```

### Prompt 模板

我们使用 [Jinja2](https://jinja.palletsprojects.com/) 来渲染模板（例如 instance 模板）。

简而言之：你用双 (!) 花括号引入变量，例如 `{{task}}` 用于引入提供给 agent 的任务。

不过，你也可以直接在模板中编写相当复杂的逻辑，如下所示：

??? note "示例：处理过长的观察结果"

    下面的代码片段会截短过长的观察结果，并在输出过长时显示一条警告。

    ```jinja
    <returncode>{{output.returncode}}</returncode>
    {% if output.output | length < 10000 -%}
        <output>
            {{ output.output -}}
        </output>
    {%- else -%}
        <warning>
            The output of your last command was too long.
            Please try a different command that produces less output.
            If you're looking at a file you can try use head, tail or sed to view a smaller number of lines selectively.
            If you're using grep or find and it produced too much output, you can use a more selective search pattern.
            If you really need to see something from the full command's output, you can redirect output to a file and then search in that file.
        </warning>

        {%- set elided_chars = output.output | length - 10000 -%}

        <output_head>
            {{ output.output[:5000] }}
        </output_head>

        <elided_chars>
            {{ elided_chars }} characters elided
        </elided_chars>

        <output_tail>
            {{ output.output[-5000:] }}
        </output_tail>
    {%- endif -%}
    ```

在所有内置 agent 中，你可以使用以下变量：

- 环境变量（仅 `LocalEnvironment`，相关讨论见[这里](https://github.com/SWE-agent/mini-swe-agent/pull/425)）
- Agent 配置变量（即在配置文件的 `agent` 部分中设置的任何内容，例如 `step_limit`、`cost_limit` 等）
- Environment 配置变量（即在配置文件的 `environment` 部分中设置的任何内容，例如 `cwd`、`timeout` 等）
- 传递给 agent 的 `run` 方法的变量（默认只有 `task`，但如果你愿意也可以传递其他变量）
- 上一次动作执行的输出（即 `execute_action` 方法中的 `output`）

### 使用 tool calls

请确保使用合适的 model 类以及与之匹配的配置。

### 从文本中自定义解析 Action

mini-SWE-agent 可以从 markdown 代码块（` ```mswea_bash_command ... ``` `）或 tool calls 中解析 action。
你可以通过设置 `action_regex` 字段来自定义这一行为，以支持 XML 之类的不同格式。

!!! warning "重要"

    如果你设置了自定义的 action_regex（例如 `<action>(.*?)</action>`），你必须在所有 prompt 模板（system_template、instance_template、format_error_template 等）中使用相同的输出格式，确保 LLM 相应地包裹命令。完整配置请参见下面的示例。


??? example "使用 XML 格式而非 markdown"

    这个示例使用与默认 mini.yaml 配置相同的结构，但用 `<action>` 标签替代 markdown 代码块：

    ```yaml
    --8<-- "src/minisweagent/config/benchmarks/swebench_xml.yaml"
    ```

    你也可以通过指定 `--config swebench_xml` 直接加载这个配置。


??? example "默认的 markdown 格式"

    这是默认配置（本来就是默认值，你无需显式指定）：


    ```yaml
    model:
      action_regex: ```mswea_bash_command\s*\n(.*?)\n```
    agent:
      system_template: |
        Your response must contain exactly ONE bash code block.

        ```mswea_bash_command
        your_command_here
        ```
    ```

!!! warning "换行与转义"

    在 `yaml` 配置文件中指定 `action_regex` 时，请确保你理解 yaml 文件中的转义机制。
    例如，当你使用 `|` 原语时，你的正则表达式末尾可能会带有一个换行，这可能并不是你想要的。
    最好的做法是把正则表达式保持在同一行，并且不要在它周围使用任何引号。你不需要对正则表达式中的任何字符进行转义。示例：`action_regex: <bash_code>(.*?)</bash_code>`

## Model 配置

关于 model 配置的更多细节，请参阅[本指南](../models/quickstart.md)。

## Environment 配置

关于 environment 配置的更多细节，请参阅[本指南](../advanced/environments.md)。

## 运行配置

请参阅“Usage”中的信息。

{% include-markdown "zh/_footer.md" %}
