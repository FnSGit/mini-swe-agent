# ConTree

!!! note "ConTree Environment 类"

    - [在 GitHub 上阅读](https://github.com/swe-agent/mini-swe-agent/blob/main/src/minisweagent/environments/extra/contree.py)
    - 需要 [ConTree](https://contree.dev) token

    ??? note "完整源代码"

        ```python
        --8<-- "src/minisweagent/environments/extra/contree.py"
        ```

::: minisweagent.environments.extra.contree

该 environment 使用 [ConTree SDK](https://github.com/nebius/contree-sdk) 在 [ConTree](https://contree.dev) 沙箱中执行命令

## 配置

1. 安装依赖：
   ```bash
   pip install "mini-swe-agent[contree]"
   ```

2. 设置 ConTree token 和 base_url：
   ```bash
   export CONTREE_TOKEN="your-contree-token"
   export CONTREE_BASE_URL="your-given-base-url-for-contree"
   ```

## 用法

像使用其他 environment 一样运行 mini-swe-agent：
```
mini-extra swebench \
    --subset verified \
    --split test \
    --workers 100
    --environment-class contree
```

既可以通过 cli 参数指定，也可以在 swebench.yaml config 中将 `environment_class` 设为 `contree`

{% include-markdown "zh/_footer.md" %}
