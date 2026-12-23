# 全局配置

!!! abstract "配置 mini"

    * 本指南介绍如何配置 `mini` agent 的全局设置（API key、默认 model 等）。
      基本上，凡是以环境变量或类似方式设置的内容都包含在内。
    * 你应该已经熟悉[快速上手指南](../quickstart.md)。
    * 关于 agent 特定的更多设置，参见 [YAML 配置文件指南](yaml_configuration.md)。

!!! tip "设置 model"

    [快速上手指南](../quickstart.md)中也涵盖了 model 的设置。

## 设置全局配置

所有全局配置既可以设置为环境变量，也可以写在 `.env` 文件中（运行 `mini` 时会打印出该文件的确切位置）。
环境变量的优先级高于 `.env` 文件中设置的变量。

我们提供了若干辅助函数来更新全局配置。

例如，要设置默认 model 和 API key，你可以运行：

```bash
mini-extra config setup
```

或者更新特定设置：

```
mini-extra config set KEY VALUE
# e.g.,
mini-extra config set MSWEA_MODEL_NAME "anthropic/claude-sonnet-4-5-20250929"
mini-extra config set ANTHROPIC_API_KEY "sk-..."
```

或者取消设置某个 key：

```bash
mini-extra config unset KEY
# e.g.,
mini-extra config unset ANTHROPIC_API_KEY
```

你也可以直接编辑 `.env` 文件，我们为此提供了一个辅助函数：

```bash
mini-extra config edit
```

设置环境变量（推荐用于临时试验或 API key）：

```bash
export KEY="value"
# windows:
setx KEY "value"
```

## Model、key、成本

!!! tip "另请参阅"

    请先阅读[快速上手指南](../quickstart.md)——其中已经涵盖了这里的大部分内容。

```bash
# Default model name
# (default: not set)
MSWEA_MODEL_NAME="anthropic/claude-sonnet-4-5-20250929"
```

若要忽略成本追踪检查产生的错误（例如针对免费 model），请设置：

```bash
# CAREFUL: This can lead to unmanaged spending!
MSWEA_COST_TRACKING="ignore_errors"
```

若要向 litellm 注册额外的 model（更多细节参见[本地 model](../models/local_models.md)），你可以在 agent 文件中指定路径，或者设置

```bash
LITELLM_MODEL_REGISTRY_PATH="/path/to/your/model/registry.json"
```

全局成本上限：

```bash
# Global limit on number of model calls (0 = no limit)
# (default: 0)
MSWEA_GLOBAL_CALL_LIMIT="100"

# Global cost limit in dollars (0 = no limit)
# (default: 0)
MSWEA_GLOBAL_COST_LIMIT="10.00"

# Number of retry attempts for model API calls
# (default: 10)
MSWEA_MODEL_RETRY_STOP_AFTER_ATTEMPT="10"
```

## 默认配置文件

```bash
# Set a custom directory for agent config files in addition to the builtin ones
# This allows to specify them by names
MSWEA_CONFIG_DIR="/path/to/your/own/config/dir"

# Config path for mini run script
# (default: package_dir / "config" / "mini.yaml")
MSWEA_MINI_CONFIG_PATH="/path/to/your/own/config"

# Custom style path for trajectory inspector
# (default: package_dir / "config" / "inspector.tcss")
MSWEA_INSPECTOR_STYLE_PATH="/path/to/your/inspector/style.tcss"
```

### environment 相关设置

```bash
# Path/name to the singularity/apptainer executable
# (default: "singularity")
MSWEA_SINGULARITY_EXECUTABLE="singularity"

# Path/name to the docker executable
# (default: "docker")
MSWEA_DOCKER_EXECUTABLE="docker"

# Path/name to the bubblewrap executable
# (default: "bwrap")
MSWEA_BUBBLEWRAP_EXECUTABLE="bwrap"
```

## 默认运行文件

```bash
# Default run script entry point for the main CLI
# (default: "minisweagent.run.mini")
MSWEA_DEFAULT_RUN="minisweagent.run.mini"
```

{% include-markdown "zh/_footer.md" %}
