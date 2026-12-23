# ProgramBench

!!! abstract "概览"

    * `mini-extra programbench` 以批处理模式在全部 [ProgramBench](https://github.com/facebookresearch/programbench) 任务实例上运行 agent。
    * 输出与 `programbench eval` 直接兼容。
    * ProgramBench 是一个逆向工程基准：agent 被放入一个包含已编译二进制的容器中，
      必须产出一份全新的源代码库，重现该二进制的行为。解答的评分方式是针对重建出的
      可执行文件运行测试。

## 用法

!!! warning "Docker 容器的可用性"

    ProgramBench 的 docker 容器（以 `programbench/<instance>:task_cleanroom` 形式发布）
    假定 x86 Linux 架构；你可能无法在其他架构上运行它们。


!!! warning "先安装 ``programbench``"

    运行器会导入 ``programbench`` 来发现任务实例。运行前请先安装
    ``pip install programbench`` (or ``uvx programbench``)。


!!! tip "快速开始"

    ```bash
    mini-extra programbench --help
    # or
    python src/minisweagent/run/benchmarks/programbench.py --help
    # Example:
    mini-extra programbench \
        --model anthropic/claude-sonnet-4-5-20250929 \
        --workers 4
    ```

    基本参数：

    - `-o`、`--output` - 输出目录（默认：带时间戳的 `programbench_results_<ts>/`）
    - `-m`、`--model` - 要使用的 model
    - `-c`、`--config` - config 文件路径（默认：`config` 目录下的 `programbench.yaml`）
    - `-w`、`--workers` - 用于并行处理的 worker 线程数（默认：`1`）

    数据选择参数：

    - `--slice` - 切片规格（例如 `0:5` 表示前 5 个实例）
    - `--filter` - 按正则表达式过滤实例 ID
    - `--shuffle` - 打乱实例顺序（默认：`False`）
    - `--redo-existing` - 重跑已存在的实例（默认：`False`）

    高级参数：

    - `--environment-class` - 要使用的 environment 类型（推荐：`docker` 或 `singularity`）
    - `--model-class` - 要使用的 model 类

    docker 镜像标签硬编码为 ``:task_cleanroom``（不含构建产物的镜像）。

!!! tip "输出布局"

    每个实例会在 ``<output>/<instance_id>/`` 下写入两个文件：

    - ``submission.tar.gz`` - the agent's workspace (gzipped tar of ``/workspace`` inside the container)，即 agent 的工作区
    - ``<instance_id>.traj.json`` - 完整的 agent trajectory

    该目录可以直接传给 ``programbench eval``：

    ```bash
    programbench eval <output>/
    ```

!!! tip "网络隔离"

    默认 config 以 ``--network none`` 启动每个容器。因此 agent 无法从互联网安装依赖、
    克隆 GitHub 仓库或下载源码压缩包——整个逆向工程工作都必须在离线状态下针对所提供的
    二进制文件及其随附文档完成。如果你需要放行特定主机，请在 config 中覆盖
    ``environment.run_args``。

## 常见问题

参见 [SWE-bench 常见问题](swebench.md#faq)——其中大部分条目（成本上限、KeyboardInterrupt 行为、
docker 排障、singularity 后端）同样适用于 ProgramBench。

## 实现

??? note "默认 config"

    - [Read on GitHub](https://github.com/swe-agent/mini-swe-agent/blob/main/src/minisweagent/config/benchmarks/programbench.yaml)

    ```yaml
    --8<-- "src/minisweagent/config/benchmarks/programbench.yaml"
    ```

??? note "`programbench.py` 运行脚本"

    - [Read on GitHub](https://github.com/swe-agent/mini-swe-agent/blob/main/src/minisweagent/run/benchmarks/programbench.py)
    - [API reference](../reference/run/programbench.md)

    ```python
    --8<-- "src/minisweagent/run/benchmarks/programbench.py"
    ```

{% include-markdown "zh/_footer.md" %}
