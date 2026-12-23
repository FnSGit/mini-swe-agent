# Litellm Response Model

!!! note "LiteLLM Response API Model 类"

    - [在 GitHub 上阅读](https://github.com/swe-agent/mini-swe-agent/blob/main/src/minisweagent/models/litellm_response_model.py)

    ??? note "完整源代码"

        ```python
        --8<-- "src/minisweagent/models/litellm_response_model.py"
        ```

!!! tip "何时使用该 model"

    * 当你希望使用 OpenAI 的 [Responses API](https://platform.openai.com/docs/api-reference/responses) 并配合原生 tool calling 时，请使用该 model 类。
    * 这对于 GPT-5 这类能从 Responses API 提供的扩展思考/推理能力中获益的 model 尤为有用。
    * 该 model 使用 `previous_response_id` 在各轮次之间维护对话状态。

## 用法

要使用 Response API model，请在 agent config 中指定 `model_class: "litellm_response"`：

```yaml
model:
  model_class: "litellm_response"
  model_name: "openai/gpt-5.2"
  model_kwargs:
    drop_params: true
    reasoning:
      effort: "high"
```

或通过命令行：

```bash
mini -m "openai/gpt-5.2" --model-class litellm_response
```

::: minisweagent.models.litellm_response_model

{% include-markdown "zh/_footer.md" %}
