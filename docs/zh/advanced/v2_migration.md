# v2.0 迁移指南

!!! danger "破坏性变更"

    **mini-swe-agent v2.0** 带来了重大改进，但需要迁移。
    如果想继续使用 v1.x，请锁定依赖版本：`mini-swe-agent~=1.0`。
    参见 [v1 文档](https://mini-swe-agent.com/v1/) 或 [GitHub 上的 v1 分支](https://github.com/SWE-agent/mini-swe-agent/tree/v1)。

## 新增内容

- **工具调用**：原生支持工具调用 API（现已成为默认方式）
- **多模态输入**：支持图像及其他内容类型

## 我需要改动什么？

> 我只用 mini CLI 和默认配置

无需任何改动。

> 我使用自定义配置

你可能需要移动一些配置键。参见 [配置变更](#config-changes)。

> 我解析/分析 trajectory

部分元数据字段已移至 `extra`。参见 [Trajectory 格式](#trajectory-format)。

> 我使用 Python 绑定或自建了子类

你需要重构代码。可以让一个 agent 根据下面的说明来重构你的代码。

## 配置变更 {#config-changes}

如果你只修改过 `system_template` 和 `instance_template`，则无需任何改动。

**从 `agent` 移到 `model`：**

- `observation_template`（由 `action_observation_template` 重命名而来）
- `format_error_template`
- `action_regex`（仅用于基于文本的解析）

**已移除：**

- `timeout_template`

**代码块格式变更：**

默认 action 正则从 `` ```bash `` to `` ```mswea_bash_command ``，以避免与 prompt 中的 bash 示例冲突。

**完成信号变更：**

从 `echo MINI_SWE_AGENT_FINAL_OUTPUT` 改为 `echo COMPLETE_TASK_AND_SUBMIT_FINAL_OUTPUT`。

**新结构：**

```yaml
agent:
  system_template: "..."
  instance_template: "..."
  step_limit: 0
  cost_limit: 3.
environment:
  cwd: "..."
  timeout: 30
model:
  model_name: "..."
  observation_template: "..."
  format_error_template: "..."
```

**CLI 现在支持多配置文件和键值覆盖：**

```bash
mini -c mini.yaml -c model.model_kwargs.temperature=0.5
mini -c swebench.yaml -c agent.step_limit=100
mini -c mini.yaml -c /path/to/model.yaml
```

!!! warning
    如果你使用 `-c`，将不会加载完整的默认配置，因此务必在指定任何覆盖/更新项的同时，始终指定你的配置文件。

## 工具调用

v2.0 默认使用原生工具调用（而非基于正则的文本解析）。

**有什么区别？**

- 工具调用（默认）：模型使用原生工具调用 API 来调用 "bash" 工具
- 基于文本（旧方式）：模型在 markdown 代码块（或类似形式）中输出命令，再由正则提取

**如何使用：**

工具调用是默认方式。CLI 使用的 `mini.yaml` 和 `swebench.yaml` 都已配置为工具调用。

```bash
# Default (tool calling)
mini
python -m minisweagent.run.benchmarks.swebench
mini-extra swebench

# Text-based parsing
mini-extra swebench -c swebench_backticks.yaml
mini -c mini_textbased.yaml
```

**对于自定义配置：**

```yaml
model:
  model_class: litellm  # tool calling (default)
  model_name: anthropic/claude-sonnet-4-5-20250929

# or for text-based:
model:
  model_class: litellm_textbased
  action_regex: "```mswea_bash_command\\s*\\n(.*?)\\n```"
```

## Trajectory 格式 {#trajectory-format}

- 在 v1 中，trajectory 的 `messages` 字段里的所有消息都是“手工格式化”的，即拥有 `content: str` 和 `role: str` 字段。
- **在 v2 中，我们以模型的原生输出作为消息的基础，只在其上添加 `extra` 字段**。

如果你使用的模型走的是标准 `/completion` 端点，那么消息仍然总会包含 `content: str` 和 `role: str` 字段。
但如果你使用 [`/response`](https://platform.openai.com/docs/api-reference/responses) 端点，情况就可能不一样。

换句话说：具体的消息结构取决于你所使用的模型。

* 优点：支持任意模型的消息结构
* 缺点：如果你要解析 trajectory，可能需要适配所用模型的消息结构。

## 移除与重命名

**移除的功能：**

- **“可视化”UI**：用于替代的、基于文本的 `mini -v` CLI 的 `-v` 参数不再受支持。这是个艰难的决定，但最终可视化模式的采用率没有达到我们的预期，而且其维护复杂度明显高于默认界面。
- **轮换 API key**：使用 `::` 分隔符的 `ANTHROPIC_API_KEYS` 不再受支持。请使用单个 `ANTHROPIC_API_KEY`。
- **`github_issue` 运行脚本**：专用的 `github_issue.py` 运行脚本已移除。请改用 `mini` CLI。
- **`MSWEA_MODEL_API_KEY` 环境变量**：不再用于覆盖 API key。

**移除的 model 类：**

- **`anthropic` model 类**：已移除。Anthropic 模型请使用 `litellm` model 类（请确保启用了 cache control）。

**重命名的 model 类：**

| v1 名称 | v2 名称 |
|---------|---------|
| `litellm_response_api` | `litellm_response` |
| `portkey_response_api` | `portkey_response` |

**新增的 model 类：**

| 名称 | 说明 |
|------|-------------|
| `litellm_textbased` | 基于文本的解析（正则），而非工具调用 |
| `openrouter_textbased` | 面向 OpenRouter 的基于文本的解析 |
| `openrouter_response` | 使用 response API 的 OpenRouter |

**新增的 environment：**

- **`swerex_modal`**：在 Modal 上运行 environment（需要 `pip install mini-swe-agent[modal]`）

## 架构变更

1. **职责转移**：模型现在负责解析 action 和格式化 observation。这使得只需更换 model 类就能在工具调用与文本解析之间切换。Agent 类现在是一个更简单的协调者。

2. **无状态模型**：成本追踪移至 Agent。`cost` 和 `n_calls` 属性已从 Model 协议中移除。

3. **Pydantic 配置**：`AgentConfig`（以及其他配置）从 `dataclass` 改为 Pydantic 的 `BaseModel`。这要求 `pydantic >= 2.0`。

4. **新的协议方法**：所有类都实现 `get_template_vars()` 和 `serialize()`，而不再要求特定的属性。

### 协议变更

如果你想编写与 `mini-swe-agent` 兼容的自定义 Model、Environment 或 Agent，你不需要继承任何类。
相反，mini-swe-agent 完全采用鸭子类型，配合 [protocols](https://typing.python.org/en/latest/spec/protocol.html)
（简而言之：只要你实现了必需的方法，任何类都可以作为 Model、Environment 或 Agent 使用）。
像 `--config-class` 这样的配置项也接受完整的导入路径，因此你可以把类放在任何你想要的位置。

**Model 协议：**

```python
# Removed attributes
cost: float      # moved to Agent
n_calls: int     # moved to Agent

# New methods
def format_message(self, **kwargs) -> dict: ...
def format_observation_messages(self, message: dict, outputs: list[dict], template_vars: dict | None = None) -> list[dict]: ...
def serialize(self) -> dict: ...
```

**Environment 协议：**

```python
# Changed signature
def execute(self, action: dict, cwd: str = "") -> dict[str, Any]: ...  # was: (command: str) -> dict[str, str]

# New method
def serialize(self) -> dict: ...
```

**Agent 协议：**

```python
# Removed attributes (you don't need to implement these anymore, but you can)
model: Model
env: Environment
messages: list[dict]

# Changed return type
def run(self, task: str, **kwargs) -> dict: ...  # was: tuple[str, str]

# New method
def save(self, path: Path | None, *extra_dicts) -> dict: ...
```

### 异常变更

所有流程控制异常现在都继承自 `InterruptAgentFlow`，并移至 `minisweagent.exceptions`：

```python
InterruptAgentFlow (base)
├── Submitted (task completed)
├── LimitsExceeded (cost/step limit)
├── FormatError (invalid model output)
└── UserInterruption (user cancelled)  # new
```

**移除的异常类：**

- `NonTerminatingException` —— 请使用 `InterruptAgentFlow` 基类
- `TerminatingException` —— 请使用 `InterruptAgentFlow` 基类
- `ExecutionTimeoutError` —— 已移除（不再使用）

```python
# Old
from minisweagent.agents.default import Submitted, FormatError

# New
from minisweagent.exceptions import Submitted, FormatError
```

### Agent.run() 返回值

```python
# Old (v1)
submission, exit_status = agent.run(task)  # tuple[str, str]

# New (v2)
result = agent.run(task)  # dict
submission = result["submission"]
exit_status = result["exit_status"]
```

`run()` 方法返回最终退出消息中的 `extra` 字典。如需完整的 trajectory 数据，请使用 `agent.save(path)` 或 `agent.serialize()`。
