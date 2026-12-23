# Agent 控制流

!!! note "理解 AI agent 基础"

    我们最近还编写了一篇关于理解构建 AI agent 基础知识的长教程：[点此查看](https://minimal-agent.com)。

!!! abstract "理解默认 agent"

    * 本指南展示默认 agent 的控制流。
    * 读完之后，你就可以着手 [remix & extend mini](cookbook.md) 了

下图展示了 mini agent 的控制流：

```mermaid
flowchart TD
    subgraph run["<b><code>Agent.run(task)</code></b>"]
        direction TB
        A["<b><code>Initialize messages</code></b>"] --> B
        B["<b><code>Agent.step</code></b>"] --> C{"<b><code>Exception?</code></b>"}
        C -->|Yes| D["<b><code>Agent.add_messages</code></b><br/>(also re-raises exceptions that don't inherit from InterruptAgentFlow)"]
        C -->|No| E{"<b><code>messages[-1].role == exit?</code></b>"}
        D --> E
        E -->|No| B
        E -->|Yes| F["<b><code>Return result</code></b>"]
    end

    subgraph step["<b><code>Agent.step()</code></b><br>Single iteration</br>"]
        direction TB
        S1["<b><code>Agent.query</code></b>"] --> S2["<b><code>Agent.execute_actions</code></b>"]
    end

    subgraph query["<b><code>Agent.query()</code></b><br>Also checks for cost limits</br><br></br>"]
        direction TB
        Q3["<b><code>Model.query</code></b>"] --> Q4["<b><code>Agent.add_messages</code></b>"]
    end

    subgraph execute_actions["<b><code>Agent.execute_actions(message)</code></b>"]
        direction TB
        E2["<b><code>Environment.execute</code></b><br/>Also raises the Submitted exception if we're done"] --> E3["<b><code>Model.format_observation_messages</code></b>"]
        E3 --> E4["<b><code>Agent.add_messages</code></b>"]
    end

    B -.-> step
    S1 -.-> query
    S2 -.-> execute_actions
```

以下是实现它的代码：

??? note "默认 agent 类"

    - [在 GitHub 上阅读](https://github.com/swe-agent/mini-swe-agent/blob/main/src/minisweagent/agents/default.py)
    - [API 参考](../reference/agents/default.md)

    ```python
    --8<-- "src/minisweagent/agents/default.py"
    ```

从本质上讲，`DefaultAgent.run` 会在循环中调用 `DefaultAgent.step`，直到 agent 完成任务为止。

`step` 方法是 agent 的核心：

```python
def step(self) -> list[dict]:
    return self.execute_actions(self.query())
```

它执行以下操作：

1. 基于当前 messages 向 model 请求响应（`DefaultAgent.query`，内部调用 `Model.query`）
2. 执行响应中的所有 action（`DefaultAgent.execute_actions`，对每个 action 调用 `Environment.execute`）
3. 通过 `Model.format_observation_messages` 格式化 observation messages
4. 将这些 observation 添加到 messages 中

下面是 `query`：

```python
def query(self) -> dict:
    # ... limit checks ...
    message = self.model.query(self.messages)
    self.add_messages(message)
    return message
```

以及 `execute_actions`：

```python
def execute_actions(self, message: dict) -> list[dict]:
    outputs = [self.env.execute(action) for action in message.get...
    return self.add_messages(*self.model.format_observation_messages(...))
```

有意思的部分是我们如何处理错误情况和结束条件：
这里使用了继承自 `InterruptAgentFlow` 的异常。所有这些异常都携带 messages，它们会被添加到 trajectory 中。

- 当 agent 完成任务时会抛出 `Submitted`。例如，environment 会检查命令输出是否以某个魔法字符串开头：

    ```python
    # In Environment.execute
    def _check_finished(self, output: dict):
        lines = output.get("output", "").lstrip().splitlines(keepends=True)
        if lines and lines[0].strip() == "COMPLETE_TASK_AND_SUBMIT_FINAL_OUTPUT":
            raise Submitted({"role": "exit", "content": ..., "extra": {...}})
    ```

- 当触及成本或步数上限时会抛出 `LimitsExceeded`
- 当 LM 的输出不符合预期格式时会抛出 `FormatError`
- 当 action 执行耗时过长时会抛出 `TimeoutError`
- 当用户中断 agent 时会抛出 `UserInterruption`

`DefaultAgent.run` 方法会捕获这些异常，并通过将相应的 messages 添加到 messages 列表中来处理它们。循环会一直继续，直到添加了 `role="exit"` 的 message 为止。

```python
while True:
    try:
        self.step()
    except InterruptAgentFlow as e:
        self.add_messages(*e.messages)
    if self.messages[-1].get("role") == "exit":
        break
```

用异常来表达控制流，比到处传递标志位和状态要容易得多，尤其是在扩展或派生子类 agent 的时候。

{% include-markdown "zh/_footer.md" %}
