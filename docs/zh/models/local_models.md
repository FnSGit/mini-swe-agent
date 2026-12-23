!!! abstract "本地模型"

    * 本指南介绍如何设置本地模型。
    * 你应该已经熟悉[快速上手指南](../quickstart.md)。
    * 你也应该快速浏览一下[全局配置指南](../advanced/global_configuration.md)，以理解全局配置，以及 [yaml 配置文件指南](../advanced/yaml_configuration.md)。


!!! tip "示例"

    * [Issue #303](https://github.com/SWE-agent/mini-swe-agent/issues/303) 中有若干使用本地模型的示例。
    * 我们也欢迎通过 pull request 向本指南提交关于如何使用本地模型的具体示例。

## 使用 litellm

目前，模型默认通过 [`litellm`](https://www.litellm.ai/) 提供支持。

使用本地模型通常有两个步骤：

1. 编辑 agent 配置文件，添加 `custom_llm_provider` 和 `api_base` 等设置。
2. 要么忽略成本跟踪产生的错误，要么更新模型注册表以包含你的本地模型。

### 设置 API base/provider

如果你使用本地模型，很可能需要为 `litellm` 调用添加一些额外的关键字参数。
这是通过 `model_kwargs` 字典完成的，它会直接传给 `litellm.completion`。

换句话说，我们就是这样调用 litellm 的：

```python
litellm.completion(
    model=model_name,
    messages=messages,
    **model_kwargs
)
```

你可以在 agent 配置文件中设置 `model_kwargs`，如下所示：

??? note "默认配置文件"

    ```yaml
    --8<-- "src/minisweagent/config/mini.yaml"
    ```

在最后一节中，你可以添加

```yaml
model:
  model_name: "my-local-model"
  model_kwargs:
    custom_llm_provider: "openai"
    api_base: "https://..."
    ...
  ...
```

!!! tip "更新默认的 `mini` 配置文件"

    你可以设置 `MSWEA_MINI_CONFIG_PATH` 来指定默认 `mini` 配置文件的路径。
    这样你就可以用自己的配置文件覆盖默认配置文件。
    更多细节请参阅[全局配置指南](../advanced/global_configuration.md)。

如果这还不够，我们的模型类应该很容易修改：

??? note "完整的模型类"

    - [在 GitHub 上阅读](https://github.com/swe-agent/mini-swe-agent/blob/main/src/minisweagent/models/litellm_model.py)
    - [API 参考](../reference/models/litellm.md)

    ```python
    --8<-- "src/minisweagent/models/litellm_model.py"
    ```

另一件你很可能需要弄清楚的事情是成本。
用 `litellm` 有两种做法：

1. 你搭建一个 litellm 代理服务（它可以让你对所有 LM 调用有更强的控制）
2. 你更新模型注册表（下一节）

### 成本跟踪

如果你按上述方式运行，很可能会收到关于缺少成本信息的错误。

如果你不需要成本跟踪，可以忽略这些错误，最好的方式是编辑你的 agent 配置文件并添加：

```yaml
model:
  cost_tracking: "ignore_errors"
  ...
...
```

或者，你也可以设置全局设置：

```bash
export MSWEA_COST_TRACKING="ignore_errors"
```

但请注意，这是一个全局设置，会影响所有模型！

不过，处理成本问题的最佳方式是给 litellm 添加一个模型注册表，把你的本地模型包含进去。

LiteLLM 从[这个文件](https://github.com/BerriAI/litellm/blob/main/model_prices_and_context_window.json)获取成本和模型元数据。如果该文件已过时或缺少你想要的模型，你可以通过包含一个自定义注册表文件来覆盖或补充其中的数据。

模型注册表 JSON 文件应遵循 LiteLLM 的格式：

```json
{
  "my-custom-model": {
    "max_tokens": 4096,
    "input_cost_per_token": 0.0001,
    "output_cost_per_token": 0.0002,
    "litellm_provider": "openai",
    "mode": "chat"
  },
  "my-local-model": {
    "max_tokens": 8192,
    "input_cost_per_token": 0.0,
    "output_cost_per_token": 0.0,
    "litellm_provider": "ollama",
    "mode": "chat"
  }
}
```

另外，请在你的条目中加上 `max_input_tokens`，这样 mini-SWE-agent 才知道何时压缩对话（或者直接设置 `model.context_window`）。

!!! warning "模型名称"

    模型名称区分大小写。请确保完全匹配。

!!! warning "模型 provider"

    如果你使用了 `custom_llm_provider`，或者在模型名称前加了 provider 前缀（例如 `openai/...`），
    那么它也必须与配置中的 `litellm_provider` 匹配！

设置模型注册表路径有两种方式：

1. 设置 `LITELLM_MODEL_REGISTRY_PATH`（例如 `mini-extra config set LITELLM_MODEL_REGISTRY_PATH /path/to/model_registry.json`）
2. 在 agent 配置文件中设置 `litellm_model_registry`

```yaml
model:
  litellm_model_registry: "/path/to/model_registry.json"
  ...
...
```

## 具体示例

### 使用 vLLM 生成 SWE-bench trajectory

本示例展示如何使用 [vLLM](https://docs.vllm.ai/en/latest/) 作为本地推理引擎来生成 SWE-bench trajectory。

首先，用你选择的模型启动一个 vLLM 服务器。例如：

```bash
vllm serve ricdomolm/mini-coder-1.7b &
```

默认情况下，服务器将在 `http://localhost:8000` 上可用。

其次，编辑位于 `src/minisweagent/config/benchmarks/swebench.yaml` 的 mini-swe-agent SWE-bench 配置文件，加入你的本地 vLLM 模型：

```yaml
model:
  model_name: "hosted_vllm/ricdomolm/mini-coder-1.7b"  # or hosted_vllm/path/to/local/model
  model_kwargs:
    api_base: "http://localhost:8000/v1"  # adjust if using a non-default port/address
```

如果你需要自定义注册表（如上所述），请创建一个 `registry.json` 文件：

```bash
cat > registry.json <<'EOF'
{
  "ricdomolm/mini-coder-1.7b": {
    "max_tokens": 40960,
    "input_cost_per_token": 0.0,
    "output_cost_per_token": 0.0,
    "litellm_provider": "hosted_vllm",
    "mode": "chat"
  }
}
EOF
```

现在你可以生成 trajectory 了！我们来解决 SWE-bench Verified 中的 `django__django-11099` 实例：

```bash
LITELLM_MODEL_REGISTRY_PATH=registry.json mini-extra swebench \
    --output test/ --subset verified --split test --filter '^(django__django-11099)$'
```

现在你应该能在 `test/` 目录中看到生成的 trajectory。

--8<-- "docs/zh/_footer.md"
