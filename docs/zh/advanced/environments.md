# Environment 类

!!! abstract "Environment 类"

    * Environment 是负责执行 LM/agent 生成的代码的组件。
    * 我们提供了不同的类，既可以直接在宿主机上执行代码，也可以在容器中执行（例如 Docker、Singularity 等）。

我们通过不同的 backend 支持多种用于执行代码的 environment。

如果你运行 [`mini`](../usage/mini.md) CLI，默认会在 `local` environment 中运行。

不过，尤其是在 SWE-bench 上进行评测时，你希望在隔离的 environment 中运行，因此我们提供了多种可供使用的 "backend"。

你可以通过 `--environment-class` 标志，或 [agent config 文件](yaml_configuration.md) 中的 `environment.environment_class` 键来指定 environment 类。

* **`local`**（[`LocalEnvironment`](../reference/environments/local.md)）。使用 `subprocess.run` 直接在宿主机上执行命令。没有隔离。直接在你当前的 Python environment 中工作。

* **`docker`**（[`DockerEnvironment`](../reference/environments/docker.md)）。通过 `docker exec` 执行命令。

* **`singularity`**（[`SingularityEnvironment`](../reference/environments/singularity.md)）—— 在 Singularity/Apptainer 容器中执行命令。在无法使用 Docker 的 HPC 环境中，它是 Docker 的良好替代方案。

除此之外，还有几个更专门的 environment 类可供使用：

* **`swerex_docker`**（[`SwerexDockerEnvironment`](../reference/environments/swerex_docker.md)）—— 通过 [SWE-ReX](https://github.com/swe-agent/swe-rex) 进行 Docker 执行

* **`swerex_modal`**（[`SwerexModalEnvironment`](../reference/environments/swerex_modal.md)）—— 通过 [SWE-ReX](https://github.com/swe-agent/swe-rex) 使用 [Modal](https://modal.com) 云端执行。适用于借助远程执行大规模训练 coding agent。

* **`bubblewrap`**（[`BubblewrapEnvironment`](../reference/environments/bubblewrap.md)）—— **仅支持 Linux**。使用 [bubblewrap](https://github.com/containers/bubblewrap) 实现轻量级、非特权的沙箱隔离。实验性。

* **`contree`**（[`ContreeEnvironment`](../reference/environments/contree.md)）—— 使用 [ConTree](https://contree.dev/) 实现安全的代码执行沙箱。这是一个专为 agent 打造、支持类 Git 执行方式的 platform。
