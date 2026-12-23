# FAQ

## 通用问题

!!! question "mini-SWE-agent 能在我的系统上运行吗？"

    只要系统具备 bash shell，或者使用容器运行时（例如 docker、singularity、apptainer 等）来模拟一个 bash shell，mini-SWE-agent 就应该可以运行。

??? question "我应该用 mini-SWE-agent 还是 swe-agent？"

    在以下情况下你应该使用 `mini-swe-agent`：

    - 你想要一个可以在本地运行的轻量命令行工具
    - 你想要一个控制流非常简单的 agent
    - 你想要更快、更简单、更稳定的沙箱与基准评测方案
    - 你在做 FT 或 RL，不希望过拟合到某个特定的 agent 脚手架

    在以下情况下你应该使用 `swe-agent`：

    - 你需要特定的工具，或者想尝试不同的工具
    - 你想尝试不同的历史处理器
    - 你想在不改动代码的情况下使用非常强大的 YAML 配置

    两者都能给你：

    - 在 SWE-Bench 上的出色表现
    - 一个 trajectory 浏览器

??? question "`mini` 比 `swe-agent` 简单在哪里？"

    `mini` 比 `swe-agent` 更简单，因为：

    - 除了 bash 之外不带任何工具——它甚至不使用 LM 的工具调用接口。
      这意味着你无需在运行环境中安装任何东西。`bash` 就是你所需要的全部。
    - 历史是完全线性的——agent 的每一步只是往消息里追加内容，仅此而已。
    - 使用 `subprocess.run` 执行动作——每个动作都完全独立（而不是维持一个有状态的 shell 会话）。
      这[避免了大量问题](#why-no-shell-session)，相信我。

??? question "mini-SWE-agent 有哪些限制？"

    mini-SWE-agent 可以很容易地在多个方面进行扩展，以下假设使用的是默认配置。
    正如它在 SWE-bench 上的高分所体现的，以下这些限制在实践中都不构成问题。

    - 除 bash 外没有其他工具
    - 动作是从三反引号代码块中解析出来的（而不是假定采用函数调用/工具调用格式）
    - 默认情况下，动作以 `subprocess.run` 执行，也就是说每个动作都独立于之前的动作。
      （这意味着 agent 不能切换目录或导出环境变量；不过环境变量可以按动作单独设置）。这[避免了大量问题](#why-no-shell-session)，相信我。

    如果你在这些方面需要更高的灵活性，可以改用 [SWE-agent](https://swe-agent.com/)。

??? question "全局配置存放在哪里？"

    全局配置存放在配置目录下的 `.env` 文件中。
    运行 `mini --help` 时会打印出该位置。

    `.env` 文件是一个简单的键值文件，由 `dotenv` 库读取。


## 模型

!!! question "你们支持哪些模型？"

    目前，mini-SWE-agent 支持 [litellm](https://github.com/BerriAI/litellm)
    或 [OpenRouter](https://openrouter.ai/) 所支持的所有模型，
    如果 `litellm` 不支持某些模型，我们也乐意扩展 `models/` 目录来加入更多模型。

!!! question "我该如何为某个模型设置 API key？"

    API key 既可以存为环境变量（注意，除非你在 `~/.bashrc` 或类似文件中设置，否则环境变量不会持久保存），
    也可以作为永久 key 写入配置文件。

    要临时将 API key 设置为环境变量，你可以使用以下命令：

    ```bash
    export OPENAI_API_KEY=sk-test123
    ```

    要在配置文件中永久设置 API key，你可以使用以下命令：

    ```bash
    mini-extra config set OPENAI_API_KEY sk-test123
    ```

    或者，你也可以直接编辑配置目录下的 `.env` 文件
    （运行 `mini --help` 时会打印出该位置）。

!!! question "我该如何设置默认模型？"

    默认模型以 `MSWEA_MODEL_NAME` 的形式存放在配置/环境中。
    要永久修改它：

    ```bash
    mini-extra config set MSWEA_MODEL_NAME anthropic/claude-sonnet-4-5-20250929
    ```

    或者，你也可以直接编辑配置目录下的 `.env` 文件
    （运行 `mini --help` 时会打印出该位置）。

## 细节问题

??? question "为什么“不需要维持一个运行中的 shell 会话”这么重要？"
    <a name="why-no-shell-session"></a>

    到目前为止，大多数 agent 都维持着一个运行中的 shell 会话。agent 的每个动作都在这个会话中执行。
    然而，这远非易事：

    1. 命令何时结束并不明显。本质上你只是把输入粘贴进 shell 会话，然后按下回车——但你什么时候停止读取输出？
       我们尝试过各种启发式方法（监控 PID、等待 shell 回到提示符等等），但全都不稳定。
       `mini` agent 完全不需要这些！
    2. LM 给出的糟糕命令可能会杀死 shell 会话。那又该怎么办？
    3. 中断在 shell 会话中运行的命令也可能把 shell 本身搞乱，尤其会干扰你后续想要提取的所有输出。

    `mini` 则不同：不存在运行中的 shell 会话。每个动作都作为子进程执行，也就是说
    每个动作都独立于之前的动作（它就是一次真正的 `subprocess.run`/`os.system`/`docker exec` 调用）。

    这意味着 agent 甚至不能切换目录或导出环境变量。
    但你并不需要这些！你总可以在每个动作前加上 `cd /path/to/project` 或 `export FOO=bar`
    （事实上，像 Claude 这样的某些 LM 即使你不要求它们也会这么做）。

{% include-markdown "zh/_footer.md" %}
