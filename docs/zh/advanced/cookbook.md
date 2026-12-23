# Cookbook

!!! abstract "改造与扩展 mini"

    * 本指南展示如何混搭 `mini` agent 的不同组件，打造你自己的定制版本。
    * 你可能想先看看[默认 agent 的控制流](control_flow.md)


!!! note "开发环境设置"

    请确保按照 [quickstart.md](../quickstart.md) 中的开发环境设置说明操作。

我们为 agent 提供了多个不同的入口，
例如 [hello world](https://github.com/SWE-agent/mini-swe-agent/blob/main/src/minisweagent/run/hello_world.py)，
或者[调用 `mini` 时的默认入口](https://github.com/SWE-agent/mini-swe-agent/blob/main/src/minisweagent/run/mini.py)。

想动手做一个定制版本，而 config 又不够用？
那就按照下面的配方来做：

1. 你需要什么样的控制流？选择一个 [agent 类](https://github.com/SWE-agent/mini-swe-agent/blob/main/src/minisweagent/agents)（例如，[最简单的示例](https://github.com/SWE-agent/mini-swe-agent/blob/main/src/minisweagent/agents/default.py)、[带 human in the loop 的示例](https://github.com/SWE-agent/mini-swe-agent/blob/main/src/minisweagent/agents/interactive.py)）
2. 动作应该如何执行？选择一个 [environment 类](https://github.com/SWE-agent/mini-swe-agent/blob/main/src/minisweagent/environments)（例如，[local](https://github.com/SWE-agent/mini-swe-agent/blob/main/src/minisweagent/environments/local.py) 或 [docker](https://github.com/SWE-agent/mini-swe-agent/blob/main/src/minisweagent/environments/docker.py)）
3. 如何查询 LM？选择一个 [model 类](https://github.com/SWE-agent/mini-swe-agent/blob/main/src/minisweagent/models)（例如，[litellm](https://github.com/SWE-agent/mini-swe-agent/blob/main/src/minisweagent/models/litellm_model.py)）
4. 如何调用 agent？在 [run 脚本](https://github.com/SWE-agent/mini-swe-agent/blob/main/src/minisweagent/run)中把它们全部绑定起来，必要时从 [config](https://github.com/SWE-agent/mini-swe-agent/blob/main/src/minisweagent/config) 读取（例如，[hello world](https://github.com/SWE-agent/mini-swe-agent/blob/main/src/minisweagent/run/hello_world.py) 或 [`mini` 入口](https://github.com/SWE-agent/mini-swe-agent/blob/main/src/minisweagent/run/mini.py)）

我们的目标是让所有这些组件都非常简单，同时在它们之间提供大量选择——足以覆盖你想要完成的广泛任务。

你可以把 `MSWEA_DEFAULT_RUN` 环境变量设置为你的 run 脚本的导入路径，从而覆盖默认入口点。

## Hello world

最基础的示例请参见 [Python 绑定](../usage/python_bindings.md)。

## 自由组合

### 模型

=== "Hello world（使用自动模型选择）"

    ```python
    from minisweagent.agents.default import DefaultAgent
    from minisweagent.models import get_model
    from minisweagent.environments.local import LocalEnvironment

    model_name = "anthropic/claude-sonnet-4-5-20250929"

    agent = DefaultAgent(
        get_model(input_model_name=model_name),
        LocalEnvironment(),
    )
    agent.run(task)
    ```

=== "Hello world（Litellm）"

    ```python
    from minisweagent.agents.default import DefaultAgent
    from minisweagent.models.litellm_model import LitellmModel
    from minisweagent.environments.local import LocalEnvironment

    model_name = "gpt-4o"

    agent = DefaultAgent(
        LitellmModel(model_name=model_name),
        LocalEnvironment(),
    )
    agent.run(task)
    ```

### Environment

=== "本地执行的 Hello world"

    ```python
    from minisweagent.environments.local import LocalEnvironment

    agent = DefaultAgent(
        LitellmModel(model_name=model_name),
        LocalEnvironment(),
    )
    ```

=== "docker 执行的 Hello world"

    ```python
    from minisweagent.environments.docker import DockerEnvironment

    agent = DefaultAgent(
        LitellmModel(model_name=model_name),
        DockerEnvironment(),
    )
    ```

### Agent

=== "默认 agent"

    ```python
    from minisweagent.agents.default import DefaultAgent
    from minisweagent.models import get_model
    from minisweagent.environments.local import LocalEnvironment

    agent = DefaultAgent(
        get_model(input_model_name=model_name),
        LocalEnvironment(),
    )
    ```

=== "人在回路"

    ```python
    from minisweagent.agents.interactive import InteractiveAgent
    from minisweagent.models import get_model
    from minisweagent.environments.local import LocalEnvironment

    agent = InteractiveAgent(
        get_model(input_model_name=model_name),
        LocalEnvironment(),
    )
    ```

## 进阶

### 自定义执行

对某些动作使用 python 函数的 agent：


=== "子类化 agent"

    ```python
    from minisweagent.agents.default import DefaultAgent
    import shlex

    def python_function(*args) -> dict:
        ...
        return {"output": "..."}

    class AgentWithPythonFunctions(DefaultAgent):
        def execute_actions(self, message: dict) -> list[dict]:
            for action in message.get("extra", {}).get("actions", []):
                command = action.get("command", "")
                if command.startswith("python_function"):
                    args = shlex.split(command.removeprefix("python_function").strip())
                    return self.add_messages(self.model.format_observation_messages(
                        message, [python_function(*args)], self.get_template_vars()
                    ))
            # everything else works as usual
            return super().execute_actions(message)
    ```


=== "子类化 environment"

    ```python
    from minisweagent.agents.default import DefaultAgent
    from minisweagent.environments.local import LocalEnvironment
    import shlex

    def python_function(*args) -> dict:
        ...
        return {"output": "..."}

    class EnvironmentWithPythonFunctions(LocalEnvironment):
        def execute(self, action: dict, cwd: str = "") -> dict:
            command = action.get("command", "")
            if command.startswith("python_function"):
                args = shlex.split(command.removeprefix("python_function").strip())
                return python_function(*args)
            # all other commands are executed as usual
            return super().execute(action, cwd)

    agent = DefaultAgent(
        LitellmModel(model_name=model_name),
        EnvironmentWithPythonFunctions(),
    )
    ```

在发出 `submit` 命令时退出的 agent：

=== "子类化 agent"

    ```python
    from minisweagent.agents.default import DefaultAgent
    from minisweagent.exceptions import Submitted

    class AgentQuitsOnSubmit(DefaultAgent):
        def execute_actions(self, message: dict) -> list[dict]:
            for action in message.get("extra", {}).get("actions", []):
                if action.get("command", "") == "submit":
                    # The `Submitted` exception will be caught by the agent and
                    # the final output will be printed.
                    raise Submitted({
                        "role": "exit",
                        "content": "The agent has finished its task.",
                        "extra": {"exit_status": "Submitted", "submission": ""},
                    })
            return super().execute_actions(message)
    ```

=== "子类化 environment"

    ```python
    from minisweagent.agents.default import DefaultAgent
    from minisweagent.environments.local import LocalEnvironment
    from minisweagent.exceptions import Submitted

    class EnvironmentQuitsOnSubmit(LocalEnvironment):
        def execute(self, action: dict, cwd: str = "") -> dict:
            if action.get("command", "") == "submit":
                raise Submitted({
                    "role": "exit",
                    "content": "The agent has finished its task.",
                    "extra": {"exit_status": "Submitted", "submission": ""},
                })
            return super().execute(action, cwd)

    agent = DefaultAgent(
        LitellmModel(model_name=model_name),
        EnvironmentQuitsOnSubmit(),
    )
    ```


在执行前校验动作的 agent（同时也是如何使用扩展 config 类的示例）：

=== "子类化 agent"

    ```python
    import re
    from minisweagent.agents.default import DefaultAgent, AgentConfig
    from minisweagent.exceptions import FormatError
    from pydantic import BaseModel

    class ValidatingAgentConfig(AgentConfig):
        forbidden_patterns: list[str] = [
            r"rm -rf /",
            r"sudo.*passwd",
            r"mkfs\.",
        ]

    class ValidatingAgent(DefaultAgent):
        def __init__(self, *args, **kwargs):
            super().__init__(*args, **kwargs, config_class=ValidatingAgentConfig)

        def execute_actions(self, message: dict) -> list[dict]:
            for action in message.get("extra", {}).get("actions", []):
                command = action.get("command", "")
                for pattern in self.config.forbidden_patterns:
                    if re.search(pattern, command, re.IGNORECASE):
                        raise FormatError(self.model.format_message(
                            role="user", content="Action blocked: forbidden pattern detected"
                        ))
            return super().execute_actions(message)
    ```

=== "子类化 environment"

    ```python
    import re
    from minisweagent.agents.default import DefaultAgent
    from minisweagent.environments.local import LocalEnvironment, LocalEnvironmentConfig
    from minisweagent.models.litellm_model import LitellmModel

    class EnvironmentWithForbiddenPatternsConfig(LocalEnvironmentConfig):
        forbidden_patterns: list[str] = [
            r"rm -rf /",
            r"sudo.*passwd",
            r"mkfs\.",
        ]

    class EnvironmentWithForbiddenPatterns(LocalEnvironment):
        def __init__(self, *args, **kwargs):
            super().__init__(*args, **kwargs, config_class=EnvironmentWithForbiddenPatternsConfig)

        def execute(self, action: dict, cwd: str = "") -> dict:
            command = action.get("command", "")
            for pattern in self.config.forbidden_patterns:
                if re.search(pattern, command, re.IGNORECASE):
                    return {"output": "Action blocked: forbidden pattern detected", "returncode": 1}
            return super().execute(action, cwd)

    agent = DefaultAgent(
        LitellmModel(model_name=model_name),
        EnvironmentWithForbiddenPatterns(),
    )
    ```

### 在 Ray 上运行 mini-swe-agent

[这篇博客文章](https://www.anyscale.com/blog/massively-parallel-agentic-simulations-with-ray)
介绍了如何用 Ray 将 mini-swe-agent 的运行并行化。

{% include-markdown "zh/_footer.md" %}
