# Python 绑定

!!! abstract "概览"

    本页展示了将 mini-SWE-agent 作为 Python 库使用的最基础示例。
    关于更进阶的用法、子类化以及组件的自由组合，请参阅[子类化及更多内容](../advanced/cookbook.md)。

## Hello world

```python
import logging

from minisweagent.agents.default import DefaultAgent
from minisweagent.models import get_model
from minisweagent.environments.local import LocalEnvironment

logging.basicConfig(level=logging.DEBUG)
task = "Write a hello world program"
model_name = "anthropic/claude-sonnet-4-5-20250929"

agent = DefaultAgent(
    get_model(input_model_name=model_name),
    LocalEnvironment(),
)

# Run the agent
agent.run(task)
```

{% include-markdown "zh/_footer.md" %}
