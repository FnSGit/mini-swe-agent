# SWE-bench

!!! abstract "概览"

    * 我们提供了两个脚本，用于在 [SWE-bench](https://www.swebench.com/) 基准上运行。
    * `mini-extra swebench` 以批处理模式运行所有任务实例。
    * `mini-extra swebench-single` 以交互方式运行单个任务实例（便于调试）。
    * 你也可以查看这些运行脚本，了解如何搭建自己的批处理流水线。

<figure markdown="span">
  <div class="gif-container gif-container-styled" data-glightbox-disabled>
    <img src="https://github.com/SWE-agent/swe-agent-media/blob/main/media/mini/png/swebench.png?raw=true"
         data-gif="https://github.com/SWE-agent/swe-agent-media/blob/main/media/mini/gif/swebench.gif?raw=true"
         alt="swebench" data-glightbox="false" width="600" />
  </div>
</figure>

## 用法

!!! warning "Docker 容器的可用性"

    面向 Linux 的 docker 容器假定使用 x86 Linux 架构；
    你可能无法在其他架构上运行它们。


!!! tip "快速开始"

    我们提供了两个不同的脚本：`swebench` 和 `swebench-single`：

    === "批处理模式"

        批处理模式会并行运行所有任务实例。

        ```bash
        mini-extra swebench --help
        # or
        python src/minisweagent/run/benchmarks/swebench.py --help
        # Example:
        mini-extra swebench \
            --model anthropic/claude-sonnet-4-5-20250929 \
            --subset verified \
            --split test \
            --workers 4
        ```

        基本参数：

        - `-o`、`--output` —— 输出目录
        - `-m`、`--model` —— 要使用的 model
        - `-c`、`--config` —— 配置文件路径（默认为 `config` 目录下的 `swebench.yaml`）
        - `-w`、`--workers` —— 用于并行处理的工作线程数（默认为 `1`）

        数据选择参数：

        - `--subset` —— 要使用的 SWEBench 子集或数据集路径（默认为 `lite`）
        - `--split` —— 数据集划分（默认为 `dev`）
        - `--slice` —— 切片规格（例如 '0:5' 表示前 5 个实例）
        - `--filter` —— 按正则表达式筛选实例 ID
        - `--shuffle` —— 打乱实例顺序（默认为 `False`）
        - `--redo-existing` —— 重跑已存在的实例（默认为 `False`）

        高级参数：

        - `--environment-class` —— 要使用的 environment 类型（推荐使用 `docker` 或 `singularity`）

    === "单实例（用于调试）"

        单实例模式以交互方式运行单个任务实例。该模式用于调试，因此与上面的批处理模式命令不同，它不会生成 preds.json 文件。

        ```bash
        mini-extra swebench-single --help
        # or
        python src/minisweagent/run/benchmarks/swebench_single.py --help
        # Example:
        mini-extra swebench-single \
            --subset verified \
            --split test \
            --model anthropic/claude-sonnet-4-5-20250929 \
            -i sympy__sympy-15599
        # or
        mini-extra swebench-single \
            --subset verified \
            --split test \
            -m anthropic/claude-sonnet-4-5-20250929 \
            -i 0  # instance index
        ```

        注意：如果你希望脚本在退出时不提示确认，
        请添加 `--exit-immediately` 参数。

        基本参数：

        - `-m`、`--model` —— 要使用的 model
        - `-c`、`--config` —— 配置文件路径（默认为 `config` 目录下的 `swebench.yaml`）
        - `-o`、`--output` —— 输出 trajectory 文件（默认保存到全局配置目录）

        数据选择参数：

        - `--subset` —— 要使用的 SWEBench 子集或数据集路径（默认为 `lite`）
        - `--split` —— 数据集划分（默认为 `dev`）
        - `-i`、`--instance` —— SWE-Bench 实例 ID（默认为 `0`）

        高级参数：

        - `--environment-class` —— 要使用的 environment 类型（推荐使用 `docker` 或 `singularity`）
        - `--exit-immediately` —— 当 agent 想要结束时立即退出，而不进行提示（默认为 `False`）

!!! tip "在 SWE-bench 上进行评测"

    在 SWE-bench 上评测有两种选择：我们免费的云端评测，或者 SWE-bench CLI。

    === "云端评测"

        你可以使用 [sb-cli](https://www.swebench.com/sb-cli/) 进行极快的云端评测
        （而且是免费的！）。安装并获取 token 后，只需运行：

        ```bash
        sb-cli submit swe-bench_verified test --predictions_path preds.json --run_id some-id-for-your-run
        ```

        通常你会在 20 分钟内拿到结果（这不受你运行实例数量的限制，
        而取决于 SWE-bench 中最慢的那个待评测实例）。

    === "本地评测"

        你也可以使用本地安装的 [SWE-bench](https://github.com/SWE-bench/SWE-bench)
        进行评测：

        ```bash
        python -m swebench.harness.run_evaluation \
            --dataset_name princeton-nlp/SWE-bench_Verified \
            --predictions_path preds.jsonl \
            --max_workers <num_workers> \
            --run_id <run_id>
        ```

## 常见问题 {#faq}

> 我可以设置全局成本上限吗？

可以，你可以通过 `MSWEA_GLOBAL_CALL_LIMIT` 和 `MSWEA_GLOBAL_COST_LIMIT` 环境变量/全局配置来设置全局成本上限。
更多细节请参阅[全局配置](../advanced/global_configuration.md)。

> 当我用 KeyboardInterrupt 中止时，未完成的任务会怎样？

trajectory 只在完成时保存，因此大多数情况下，你只需重新运行脚本即可在下次完成任务。
不过，你仍应检查 `preds.json` 中是否存在 `KeyboardInterrupt`，以防某些任务被中止但仍被保存。

> 某些任务一直卡住，即使我已经删除了 trajectory。

已完成的实例是从 `preds.json` 推断出来的。请从该文件中删除对应的条目。

> 我要如何在不同的数据集上运行？

只要它遵循 SWE-bench 格式，你就可以使用 `--subset /path/to/your/dataset` 在自定义数据集上运行。
该数据集需要能被 `datasets.load_dataset(path, split=split)` 加载。

> 某些进度运行器在 'initializing task' 状态卡住很长时间 / 超时

它们可能正在拉取 docker 容器——下次运行时应该会立即开始。
如果你看到因 `docker pull` 操作导致的超时，可以考虑将 `environment.pull_timeout`
从默认的 `120`（秒）调大。

> 我遇到了一些 docker 问题

尝试手动运行 docker 命令，看看具体情况（命令应该会打印在控制台中）。
用 `docker ps` 确认它正在运行，并确认你能用 `docker exec -it <container-id> ls` 得到一些输出。

> 我的 HPC 集群上没有 Docker。

你可以在 [agent 配置文件](../advanced/yaml_configuration.md)中将 `environment.environment_class` 设为 `singularity`，
从而使用 singularity/apptainer 后端，
或者在命令行中指定 `--environment-class singularity`

> 我可以在 environment 中运行启动命令吗？

可以，你可以使用 `run.env_startup_command` 配置项，在 agent 启动之前在 environment 中运行一条命令。
例如：

```yaml
run:
  env_startup_command: "apt-get update && apt-get install -y python3-pip"
```

该命令会使用 `jinja2`，以实例变量作为模板变量进行渲染。
例如，你可以使用

```yaml
run:
  env_startup_command: "git clone {{ repo_url }} . --force"
```

在使用 [`bubblewrap`](../reference/environments/bubblewrap.md) 之类的 environment 运行时，这可能特别有用。

> 我可以为 SWE-bench 使用哪种 environment？

更多细节请参阅[本指南](../advanced/environments.md)。

## 实现

??? note "默认配置"

    - [在 GitHub 上阅读](https://github.com/swe-agent/mini-swe-agent/blob/main/src/minisweagent/config/benchmarks/swebench.yaml)

    ```yaml
    --8<-- "src/minisweagent/config/benchmarks/swebench.yaml"
    ```

??? note "`swebench.py` 运行脚本"

    - [在 GitHub 上阅读](https://github.com/swe-agent/mini-swe-agent/blob/main/src/minisweagent/run/benchmarks/swebench.py)
    - [API 参考](../reference/run/swebench.md)

    ```python
    --8<-- "src/minisweagent/run/benchmarks/swebench.py"
    ```

??? note "`swebench_single.py` 运行脚本"

    - [在 GitHub 上阅读](https://github.com/swe-agent/mini-swe-agent/blob/main/src/minisweagent/run/benchmarks/swebench_single.py)
    - [API 参考](../reference/run/swebench_single.md)

    ```python
    --8<-- "src/minisweagent/run/benchmarks/swebench_single.py"
    ```

{% include-markdown "zh/_footer.md" %}
