# Model 概览

本页概览 mini-SWE-agent 中所有可用的 model 类。

## Model 类

| 类 | 快捷方式 | 端点 | 工具调用 | 说明 |
|-------|----------|----------|-----------|-------------|
| [`LitellmModel`](litellm.md) | `litellm` | `/completion` | ✅ | 默认 model，借助 [LiteLLM](https://docs.litellm.ai/docs/providers) 支持广泛的提供商（OpenAI、Anthropic、100 多家提供商） |
| [`LitellmTextbasedModel`](litellm.md) | `litellm_textbased` | `/completion` | ❌ | 使用基于文本动作的 LiteLLM（不支持原生工具调用） |
| [`LitellmResponseModel`](litellm_response_toolcall.md) | `litellm_response` | `/response` | ✅ | LiteLLM，支持 [OpenAI Responses API](https://platform.openai.com/docs/api-reference/responses) 与原生工具调用 |
| [`OpenRouterModel`](openrouter.md) | `openrouter` | `/completion` | ✅ | 集成 [OpenRouter](https://openrouter.ai/) API |
| [`OpenRouterTextbasedModel`](openrouter.md) | `openrouter_textbased` | `/completion` | ❌ | 使用基于文本动作的 OpenRouter |
| [`OpenRouterResponseModel`](openrouter.md) | `openrouter_response` | `/response` | ✅ | OpenRouter Responses API，支持原生工具调用 |
| [`PortkeyModel`](portkey.md) | `portkey` | `/completion` | ✅ | 集成 [Portkey](https://portkey.ai/) AI 网关 |
| [`PortkeyResponseAPIModel`](portkey_response.md) | `portkey_response` | `/response` | ✅ | Portkey，支持 Responses API |
| [`RequestyModel`](requesty.md) | `requesty` | `/completion` | ✅ | 集成 [Requesty](https://requesty.ai/) API |
| [`DeterministicModel`](test_models.md) | `deterministic` | N/A | ❌ | 返回预定义的输出（用于测试） |
| [`RouletteModel`](extra.md) | — | Meta | ❌ | 从多个 model 中随机选择 |
| [`InterleavingModel`](extra.md) | — | Meta | ❌ | 按顺序在多个 model 之间交替 |

{% include-markdown "zh/_footer.md" %}
