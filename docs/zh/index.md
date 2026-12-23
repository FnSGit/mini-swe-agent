<div align="center">
<img src="../assets/mini-swe-agent-banner.svg" alt="mini-swe-agent banner" style="height: 7em"/>

<h1 style="margin-bottom: 1ex;">真正好用的 100 行 AI agent</h1>

</div>

<div align="center">

<a href="https://join.slack.com/t/swe-bench/shared_invite/zt-36pj9bu5s-o3_yXPZbaH2wVnxnss1EkQ">
    <img src="https://img.shields.io/badge/Slack-4A154B?style=for-the-badge&logo=slack&logoColor=white" alt="Slack">
</a>
<a href="https://github.com/SWE-agent/mini-swe-agent">
    <img alt="GitHub Release" src="https://img.shields.io/github/v/release/swe-agent/mini-swe-agent?style=for-the-badge&logo=github&label=GitHub&labelColor=black&color=green" alt="GitHub Release">
</a>
<a href="https://pypi.org/project/mini-swe-agent/">
    <img src="https://img.shields.io/pypi/v/mini-swe-agent?style=for-the-badge&logo=python&logoColor=white&labelColor=black&color=deeppink" alt="PyPI - Version">
</a>

</div>

!!! warning "这是 mini-swe-agent v2"

    请阅读[迁移指南](https://mini-swe-agent.com/latest/advanced/v2_migration/)。若想查看上一个版本，请访问 [v1 文档](https://mini-swe-agent.com/v1/)或 [v1 分支](https://github.com/SWE-agent/mini-swe-agent/tree/v1)。

2024 年，[SWE-bench](https://swebench.com) 与 [SWE-agent](https://swe-agent.com) 帮助开启了 coding agent 的革命。

我们现在要问：**如果我们的 agent 简单 100 倍，效果却仍然差不多，会怎样？**

`mini` 是

- **被广泛采用**：Meta、NVIDIA、Essential AI、IBM、Nebius、Anyscale、普林斯顿大学、斯坦福大学等众多机构都在使用。
- **极简**：只有 [100 行 python](https://github.com/SWE-agent/mini-swe-agent/blob/main/src/minisweagent/agents/default.py)（加上 [env](https://github.com/SWE-agent/mini-swe-agent/blob/main/src/minisweagent/environments/local.py)、
[model](https://github.com/SWE-agent/mini-swe-agent/blob/main/src/minisweagent/models/litellm_model.py)、[script](https://github.com/SWE-agent/mini-swe-agent/blob/main/src/minisweagent/run/hello_world.py) 一共 100 行）——没有任何花哨的依赖！
- **高性能：** 在 [SWE-bench verified benchmark](https://www.swebench.com/) 上得分 >74%；启动速度远快于 Claude Code
- **可部署：** 支持**本地环境**、**docker/podman**、**singularity/apptainer**、**bublewrap**、**contree** 等等
- **兼容性强：** 通过 **litellm**、**openrouter**、**portkey** 等支持所有模型。支持 `/completion` 与 `/response` 端点、交错思考等特性
- 由打造 [SWE-bench](https://swebench.com)、[SWE-agent](https://swe-agent.com) 等项目的普林斯顿与斯坦福团队开发
- **经过测试：** [![Codecov](https://img.shields.io/codecov/c/github/swe-agent/mini-swe-agent?style=flat-square)](https://codecov.io/gh/SWE-agent/mini-swe-agent)

??? note "为什么用 mini-SWE-agent 做研究？"

    [SWE-agent](https://swe-agent.com/latest/) 在 2024 年推动了 AI agent 的发展。当时我们非常强调为 agent 配备各种工具和专门的接口。然而一年之后，要构建一个有用的 agent，其中很多部分根本就不需要了！

    事实上，`mini` agent：

    - **除 bash 外没有任何工具**——它甚至不使用 LM 的 tool-calling 接口。
      这意味着你可以用几乎任何模型来运行它。
      在沙箱环境中运行时，你也不需要操心安装任何软件包——它只需要 bash。
    - **历史完全线性**——agent 的每一步只是往消息里追加内容，仅此而已。
      因此 trajectory 与你传给 LM 的消息之间没有任何差别。
      非常便于调试与微调。
    - **用 `subprocess.run` 执行动作**——每个动作都完全独立（而不是维持一个有状态的 shell 会话）。这使得在沙箱中执行动作变得极其简单（字面上就是把 `subprocess.run` 换成 `docker exec`），也能轻松扩展规模。
      说真的，这[非常重要](faq.md#why-no-shell-session)，相信我。

    这使得它非常适合作为基线系统，也适合用于把语言模型（而非 agent 脚手架）置于关注中心的研究。
    你可以在 [SWE-bench（仅 bash）](https://www.swebench.com/) 排行榜上看到结果，该榜单用 `mini` 评估不同 LM 的性能。

??? note "为什么把 mini-SWE-agent 当作工具来用？"

    有些 agent 是过度拟合的研究产物，另一些则是前端臃肿的界面怪物。

    `mini` agent 想成为一个可自由改造的工具，而不是一个黑盒。

    - 足够**简单**，一眼就能看懂
    - 足够**方便**，能融入日常工作流
    - 足够**灵活**，易于扩展

    与其他 agent（包括我们自己的 [swe-agent](https://swe-agent.com/latest/)）不同，它要简单得多，因为它：

    - **除 bash 外没有任何工具**——它甚至不使用 LM 的 tool-calling 接口。
      它不为 agent 可能想做的每件事都实现定制工具，而是完全专注于让 LM 充分发挥 shell 的能力。
      想让它做某件具体的事，比如开一个 PR？
      直接告诉 LM 让它自己想办法，而不是花时间在 agent 里实现它。
    - **用 `subprocess.run` 执行动作**——每个动作都完全独立（而不是维持一个有状态的 shell 会话）。
      这对 agent 的稳定性[非常重要](https://mini-swe-agent.com/latest/faq/#why-no-shell-session)，相信我。
    - **历史完全线性**——agent 的每一步只是往下一步传给 LM 的消息里追加内容，仅此而已。
      这非常便于调试，也便于理解 LM 到底被喂了什么 prompt。

??? note "我该用 mini-SWE-agent 还是 swe-agent？"

    你应该把 `mini-swe-agent` 当作默认选择。
    尤其是，在以下情况下你应该使用 `mini-swe-agent`：

    - 你想要一个能在本地运行的轻量命令行工具
    - 你想要一个控制流非常简单的 agent
    - 你想要更快、更简单、更稳定的沙箱与 benchmark 评测
    - 你在做 FT 或 RL，不想过拟合到某个特定的 agent 脚手架

    在以下情况下你应该使用 `swe-agent`：

    - 你想尝试不同的工具组合，每套工具都有自己的接口
    - 你想尝试不同的 history processor

    两者都能给你：

    - 在 SWE-Bench 上的出色表现
    - 一个 trajectory browser

<table>
<tr>
<td width="50%">
<a href="usage/mini"><strong>CLI</strong></a>（<code>mini</code>）
</td>
<td>
<a href="usage/swebench/"><strong>批量推理</strong></a>
</td>
</tr>
<tr>
<td width="50%">
  <div class="gif-container" data-glightbox-disabled>
    <img src="https://github.com/SWE-agent/swe-agent-media/blob/main/media/mini/png/mini.png?raw=true"
         data-gif="https://github.com/SWE-agent/swe-agent-media/blob/main/media/mini/gif/mini.gif?raw=true"
         alt="mini" data-glightbox="false" />
  </div>
</td>
<td>
<div class="gif-container" data-glightbox-disabled>
  <img src="https://github.com/SWE-agent/swe-agent-media/blob/main/media/mini/png/swebench.png?raw=true"
       data-gif="https://github.com/SWE-agent/swe-agent-media/blob/main/media/mini/gif/swebench.gif?raw=true"
       alt="swebench" data-glightbox="false" />
</div>
</td>
</tr>
<tr>
<td>
<a href="usage/inspector/"><strong>Trajectory browser</strong></a>
</td>
<td>
<a href="advanced/cookbook/"><strong>Python 绑定</strong></a>
</td>
</tr>
<tr>
<td>
<div class="gif-container" data-glightbox-disabled>
  <img src="https://github.com/SWE-agent/swe-agent-media/blob/main/media/mini/png/inspector.png?raw=true"
       data-gif="https://github.com/SWE-agent/swe-agent-media/blob/main/media/mini/gif/inspector.gif?raw=true"
       alt="inspector" data-glightbox="false" />
</div>
</td>
<td>
<pre><code class="language-python">agent = DefaultAgent(
    LitellmModel(model_name=...),
    LocalEnvironment(),
)
agent.run("Write a sudoku game")</code></pre>
</td>
</tr>
</table>


!!! info "要升级到 v2 吗？"

    请查看我们的 [v2 迁移指南](advanced/v2_migration.md)，了解所有变更以及如何更新你的代码。

## 继续阅读：

<div class="grid cards">
  <a href="quickstart/" class="nav-card-link">
    <div class="nav-card">
      <div class="nav-card-header">
        <span class="material-icons nav-card-icon">launch</span>
        <span class="nav-card-title">安装与快速开始</span>
      </div>
      <p class="nav-card-description">上手 mini-SWE-agent</p>
    </div>
  </a>

  <a href="usage/mini/" class="nav-card-link">
    <div class="nav-card">
      <div class="nav-card-header">
        <span class="material-icons nav-card-icon">flash_on</span>
        <span class="nav-card-title">用法：简易 UI</span>
      </div>
      <p class="nav-card-description">学习使用 <code>mini</code> 命令</p>
    </div>
  </a>

  <a href="faq/" class="nav-card-link">
    <div class="nav-card">
      <div class="nav-card-header">
        <span class="material-icons nav-card-icon">help</span>
        <span class="nav-card-title">FAQ</span>
      </div>
      <p class="nav-card-description">常见问题与解答</p>
    </div>
  </a>

  <a href="advanced/yaml_configuration/" class="nav-card-link">
    <div class="nav-card">
      <div class="nav-card-header">
        <span class="material-icons nav-card-icon">settings</span>
        <span class="nav-card-title">配置</span>
      </div>
      <p class="nav-card-description">设置并定制你的 agent</p>
    </div>
  </a>

  <a href="advanced/cookbook/" class="nav-card-link">
    <div class="nav-card">
      <div class="nav-card-header">
        <span class="material-icons nav-card-icon">fitness_center</span>
        <span class="nav-card-title">进阶强化</span>
      </div>
      <p class="nav-card-description">开始动手改造这个 agent！</p>
    </div>
  </a>
</div>

## 📣 新闻

* [mini-swe-agent 现已为 Ramp SWE-Bench 提供动力](https://labs.ramp.com/swebench)
* [mini-swe-agent 在 DeepSWE 上超越 Claude Code 与 Codex](https://deepswe.datacurve.ai/blog#evaluation-harness)
* [在我们全新且极具挑战性的 benchmark ProgramBench 上运行 mini-swe-agent](usage/programbench.md)
* [构建极简 AI agent 的新教程](https://minimal-agent.com/)
* 11 月 19 日：[Gemini 3 Pro 搭配 mini-swe-agent 在 SWE-bench verified 上达到 74%！](https://x.com/KLieret/status/1991164693839270372)
* 8 月 19 日：[新博客：在 GPT-5 与 Sonnet 4 之间随机切换可提升性能](https://www.swebench.com/post-250820-mini-roulette.html)

## 📣 新特性

请查看 [github release notes](https://github.com/SWE-agent/mini-swe-agent/releases) 获取最新更新。

## 📣 文档更新

* 7 月 27 日：关于[本地模型](models/local_models.md)的更多说明

{% include-markdown "zh/_footer.md" %}
