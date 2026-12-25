# mini-SWE-agent Rust 版

纯 Rust 实现的 mini-SWE-agent，不依赖 Python 运行时。包含：

- `minisweagent-core`：最小 agent runtime（Tool、Model、Environment、ContextPolicy、AgentRuntime、事件、限制、取消）。
- `minisweagent-providers`：Sextant、OpenAI/Anthropic、deterministic 模型。
- `minisweagent-envs`：local、docker、singularity、bubblewrap、contree、SWE-ReX。
- `minisweagent-compat`：配置、Python 兼容 trajectory、CLI、benchmark、inspector、交互式 agent。
- `minisweagent-rs`：兼容 facade，重导出上述 crate，保留旧 import 路径。
- `mini-swe-agent` / `mini-inspector`：两个二进制（`rust/app`）。

CLI 入口、参数、退出码、成功输出与 trajectory JSON 与原 Python 版兼容；设计决策见 `DECISIONS.md`，迁移状态与验证见 `HANDOFF.md`，模块映射见 `MAP.md`。

## 环境要求

- Rust 1.97+（edition 2024）
- POSIX shell（`local` 环境通过 `sh -c` 执行命令）
- 真实 LLM 调用需要本地 [sextant] 服务（默认 `http://127.0.0.1:24080`；见下文「模型与 sextant」）
- 按所选环境可选依赖：`docker`、`singularity`、`bwrap`、SWE-ReX 服务或 Contree API

## 构建与安装

在 `rust/` 目录下执行：

```bash
cargo build --release          # 产物：target/release/mini-swe-agent、target/release/mini-inspector
cargo install --path app       # 安装到 ~/.cargo/bin（可用 --root 指定前缀）
cargo test --workspace         # 运行全部测试
```

不安装也可以直接跑：

```bash
cargo run --bin mini-swe-agent -- mini -t "Say hello" -y
```

## Crate 架构与嵌入

```text
app → minisweagent-rs（facade）→ minisweagent-compat
                                  ├→ minisweagent-providers → minisweagent-core
                                  └→ minisweagent-envs     → minisweagent-core
```

外部项目只依赖 core 即可获得 agent loop、工具注册表、模型/环境/上下文接口、事件、限制和取消 token：

```toml
[dependencies]
minisweagent-core = { path = "../rust/minisweagent-core" }
```

仓库内含可运行的外部嵌入示例：

```bash
cargo run --manifest-path rust/Cargo.toml -p minisweagent-core-example
```

Feature：

- `minisweagent-providers`：`sextant`、`openai`、`anthropic`、`deterministic`，默认全部启用。
- `minisweagent-envs`：`local`、`docker`、`singularity`、`bubblewrap`、`contree`、`swerex`，默认全部启用。
- `minisweagent-compat` / `minisweagent-rs`：`cli`，默认启用；`--no-default-features` 不编译 provider、environment、CLI、benchmark、inspector 及其重依赖。

## 入口与用法

`mini-swe-agent` 的第一个参数是入口名（对应原 `all_entrypoints.py`）：

```bash
mini-swe-agent <entrypoint> [args...]
```

| 入口 | 作用 |
| --- | --- |
| `mini` / `mini-swe-agent` | 运行 agent |
| `mini-extra` / `mini-e` | 额外子命令：`config`、`inspect`/`i`/`inspector`、`swebench`、`swebench-single`、`programbench` |
| `config` | 管理全局配置（`.env`） |
| `inspector` | 浏览 trajectory |
| `hello-world` | 最小示例（真实模型） |
| `swebench` / `swebench-single` / `programbench` | 基准测试 |

无参数或 `--help` 会打印入口列表；各入口的完整帮助：`mini-swe-agent mini --help`、`mini-swe-agent swebench --help` 等。

> 原 Python 版安装后是独立命令 `mini`、`mini-extra` 等；Rust 版只有 `mini-swe-agent` 与 `mini-inspector`，按入口名分发。需要旧命令名可加别名：`alias mini='mini-swe-agent mini'`。

### 运行 agent（`mini`）

```bash
# 交互式输入任务；模型已配置时无需 -m/-t，按 Enter 提交
mini-swe-agent mini

# 使用真实模型（需 sextant 服务；模型名经 MSWEA_MODEL_NAME 或 -m 指定）
mini-swe-agent mini -m anthropic/claude-sonnet-4-5-20250929 -t "Fix the bug in app.py" -y

# 指定 sextant 地址（也可用 SEXTANT_BASE_URL 或全局配置）
mini-swe-agent mini --base-url http://127.0.0.1:24080 \
  -m anthropic/claude-sonnet-4-5-20250929 -t "Fix the bug in app.py" -y

# 离线试跑：使用仓库根目录的确定性示例配置
mini-swe-agent mini -c reference/deterministic.yaml -t "Say hello" -y --exit-immediately -o out.traj.json

# 多个配置递归合并（-c 覆盖默认配置，需显式带上基础配置）
mini-swe-agent mini -c mini.yaml -c model.model_kwargs.temperature=0.5 -t "..." -y
```

常用选项：

| 选项 | 说明 |
| --- | --- |
| `-m, --model` | 模型名（默认取 `MSWEA_MODEL_NAME`） |
| `--model-class` | `litellm`、`litellm_textbased`、`litellm_response`、`openrouter*`、`portkey*`、`requesty`、`deterministic` 等（保留原别名） |
| `--base-url` | sextant 或直连 provider 的服务地址，覆盖 `model.base_url` |
| `--thinking-level` | 思考级别：`off`/`minimal`/`low`/`medium`/`high`/`xhigh`/`max` |
| `--stream` | 实时打印模型文本 token；不改变最终 trajectory |
| `--parallel-tools` | 同一响应中的多个 bash 工具调用并发执行，结果按原顺序写回 |
| `--session` | 会话 checkpoint 文件路径；每个模型响应/工具边界原子保存 |
| `--resume` | 从 checkpoint 继续；未完成工具调用会先执行，再进入下一轮 |
| `--agent-class` | `default`（默认）或 `interactive` |
| `--environment-class` | `local`、`docker`、`singularity`、`bubblewrap`、`contree`、`swerex_docker`、`swerex_modal` |
| `-t, --task` | 任务描述 |
| `-y, --yolo` | 不询问确认 |
| `-l, --cost-limit` | 成本上限（0 表示禁用） |
| `-c, --config` | 配置文件路径、内置配置名或 `key=value`，可多次指定 |
| `-o, --output` | trajectory 输出路径 |
| `--exit-immediately` | 退出前不询问确认 |

内置配置（编译进二进制，无需 Python 源码树）：`default.yaml`、`mini.yaml`、`mini_textbased.yaml`，以及 `swebench.yaml`、`swebench_backticks.yaml`、`swebench_modal.yaml`、`swebench_xml.yaml`、`programbench.yaml`。

终端交互输入为单行任务，按 Enter 立即提交；多行任务使用 `-t $'line1\nline2'`、YAML `run.task` 或标准输入管道。

### 全局配置（`config`）

```bash
mini-swe-agent config setup
mini-swe-agent config set MSWEA_MODEL_NAME anthropic/claude-sonnet-4-5-20250929
mini-swe-agent config set ANTHROPIC_API_KEY sk-...
mini-swe-agent config unset ANTHROPIC_API_KEY
mini-swe-agent config set SEXTANT_BASE_URL http://127.0.0.1:24080
mini-swe-agent config edit
```

- 全局配置文件：`~/.config/mini-swe-agent/.env`（`MSWEA_GLOBAL_CONFIG_DIR` 可覆盖目录，`XDG_CONFIG_HOME` 生效）。
- 首次运行且未配置时会进入交互式 setup。终端环境下自动连接 sextant（默认 `http://127.0.0.1:24080`），拉取 `/v1/models` 并显示编号菜单；选择后写入 `MSWEA_MODEL_NAME` 与 `SEXTANT_BASE_URL`，sextant 模式不询问 provider API key。sextant 不可用时先询问自定义地址，仍失败则回退到手动输入模型名。管道/非交互场景保持原提示序列。
- 非交互环境可设 `MSWEA_CONFIGURED=true`。
- 常用环境变量：`MSWEA_MODEL_NAME`、`MSWEA_CONFIGURED`、`MSWEA_SILENT_STARTUP`、`MSWEA_COST_TRACKING`、`MSWEA_CONFIG_DIR`、`MSWEA_GLOBAL_COST_LIMIT`、`MSWEA_GLOBAL_CALL_LIMIT`。

### 模型：sextant（默认）与直连 provider

默认情况下，非 `deterministic` 的模型类别（`litellm*`、`openrouter*`、`portkey*`、`requesty`）由 `SextantModel` 通过本地 sextant HTTP 服务调用：

- 默认地址 `http://127.0.0.1:24080`：chat 走 `/v1/chat/completions`，response 类走 `/v1/responses`。
- 覆盖地址（优先级从高到低）：CLI `--base-url`（`mini`、`hello-world`、`swebench`、`swebench-single`、`programbench`）→ 配置 `model.base_url` → 环境变量/全局 `.env` 的 `SEXTANT_BASE_URL`。
- 成本通过 `/admin/api/model-prices` 查询；`SEXTANT_ADMIN_TOKEN` 或 `LLM_PROXY_ADMIN_TOKEN` 用于鉴权；`model.cost_tracking: ignore_errors` 或 `MSWEA_COST_TRACKING=ignore_errors` 可忽略未知价格。
- 上下文窗口可用 `model.context_window` 指定。

**sextant 不是必须的**：可以显式直连 OpenAI 兼容协议（Chat Completions）或 Anthropic Messages 协议，Rust 进程直接向 provider 发 HTTP 请求，不经过 sextant。

```yaml
# OpenAI / OpenAI 兼容（OpenAI、vLLM、Ollama、OpenRouter 等）
model:
  model_class: openai          # 也可写 protocol: openai；openai_compatible/openai_chat 同义
  model_name: gpt-4o           # openai/ 前缀会自动去掉；本地模型按实际名称填
  base_url: https://api.openai.com/v1
  # api_key: sk-...            # 省略时读 OPENAI_API_KEY（OpenRouter 读 OPENROUTER_API_KEY）
  pricing:                     # 每百万 token，用于成本统计
    input: 2.5
    output: 10.0
    cache: 1.25
  context_window: 128000

# Anthropic Messages
model:
  model_class: anthropic       # 也可写 protocol: anthropic；anthropic_messages 同义
  model_name: claude-sonnet-4-5-20250929
  base_url: https://api.anthropic.com
  # api_key: sk-ant-...        # 省略时读 ANTHROPIC_API_KEY
  cost_tracking: ignore_errors # 不配置 pricing 时忽略成本统计
  context_window: 200000

# 复用原版 litellm 本地模型写法（custom_llm_provider 触发直连）
model:
  model_class: litellm
  model_name: my-local-model
  model_kwargs:
    custom_llm_provider: openai
    api_base: http://localhost:8000/v1
  cost_tracking: ignore_errors
```

- 选择规则：`model.protocol` 显式指定协议；或 `model_class` 为 `openai`/`openai_compatible`/`openai_chat`/`anthropic`/`anthropic_messages`；或 `model_kwargs.custom_llm_provider` 为 `openai`/`hosted_vllm`/`vllm`/`ollama`/`anthropic`。以上都没有时仍走 sextant（保持默认兼容）。
- 鉴权：`model.api_key` 优先，其次按协议/模型名读取环境变量（`OPENAI_API_KEY`、`ANTHROPIC_API_KEY`、`OPENROUTER_API_KEY`/`OR_API_KEY`、`DEEPSEEK_API_KEY`、`GEMINI_API_KEY`、`GROQ_API_KEY`、`XAI_API_KEY`），最后回退 `LLM_API_KEY`；本地无鉴权端点可留空。
- 地址：`model.base_url`（或 `--base-url`）优先；其次 `model_kwargs.api_base`；再次 `OPENAI_BASE_URL`/`OPENAI_API_BASE` 或 `ANTHROPIC_BASE_URL`；默认分别是 `https://api.openai.com/v1` 与 `https://api.anthropic.com`。
- 成本：优先使用响应中的 `usage.cost`（部分网关如 OpenRouter 提供）；否则用 `model.pricing`（每百万 token）或 `model.cost_per_call` 按 `usage` 计算；都没有时默认报错，设置 `cost_tracking: ignore_errors`（或 `MSWEA_COST_TRACKING=ignore_errors`）则按 0 继续。
- 直连模式的 `context_window` 默认 `128000`，建议按模型实际值配置。
- `deterministic` 模型离线可用，配置示例见仓库根目录 `reference/deterministic.yaml`。

### 思考级别（thinking level）

用 `model.thinking_level` 或 CLI `--thinking-level`（`mini`、`hello-world`、`swebench`、`swebench-single`、`programbench`）统一配置：

```yaml
model:
  thinking_level: high   # off | minimal | low | medium | high | xhigh | max
```

不同协议自动映射：

| 级别 | sextant Chat/Responses | 直连 OpenAI Chat | 直连 Anthropic Messages |
| --- | --- | --- | --- |
| `off` | 不发字段 | 不发字段 | `thinking: {"type":"disabled"}` |
| `minimal` | `low` | `minimal` | `adaptive` + effort `low` |
| `low` | `low` | `low` | `adaptive` + effort `low` |
| `medium` | `medium` | `medium` | `adaptive` + effort `medium` |
| `high` | `high` | `high` | `adaptive` + effort `high` |
| `xhigh` | `high` | `high` | `adaptive` + effort `xhigh` |
| `max` | `high` | `high` | `adaptive` + effort `max` |

- sextant：Chat 请求发送 `reasoning_effort`，Responses 请求发送 `reasoning: {effort: ...}`；sextant 再按后端协议转换（Anthropic 默认下发 `thinking: {type:"adaptive"}` + `output_config.effort`，OpenAI 用 `reasoning_effort`）。sextant 入站只识别 `low`/`medium`/`high`，所以 `minimal` 归到 `low`，`xhigh`/`max` 归到 `high`。
- 直连 Anthropic：默认使用 adaptive thinking（`thinking: {"type":"adaptive"}` + `output_config: {"effort": ...}`），不再下发 `budget_tokens`；`off` 显式发送 `{"type":"disabled"}`，避免默认开启思考的模型静默思考。历史消息里的 `thinking` / `redacted_thinking` 块会按原顺序回传。
- 原始覆盖：`model_kwargs` 中的 `reasoning_effort`、`reasoning`、`thinking`、`output_config` 仍会原样合并进请求体，并覆盖 `thinking_level` 的自动映射；需要老式 `enabled + budget_tokens` 时可直接用 `model_kwargs.thinking` 覆盖。

### 流式输出、并行工具与会话恢复

```bash
# 实时 token 输出
mini-swe-agent mini --stream -m anthropic/claude-sonnet-4-5-20250929 -t "Fix bug" -y

# 多工具并发执行（默认关闭，保持旧顺序语义）
mini-swe-agent mini --parallel-tools -m ... -t "Inspect and test" -y

# 保存 checkpoint，进程中断后继续
mini-swe-agent mini --session ./run.session.json -m ... -t "Long task" -y
mini-swe-agent mini --resume ./run.session.json -m ... -y
```

也可写入 YAML：

```yaml
agent:
  stream: true
  parallel_tool_calls: true
  session_path: ./run.session.json
```

- 流式支持 sextant Chat/Responses、直连 OpenAI Chat、直连 Anthropic Messages；SSE 解析与增量响应组装复用公共 crate [`llm-stream`](https://github.com/FnSGit/llm-stream)，与 sextant 共用同一份实现。
- `--session` 保存消息、任务、额外变量、成本、调用数、格式错误数、耗时与执行阶段；文件为原子替换写入，inspector 可直接打开查看 `messages`。
- `--resume` 优先执行 checkpoint 中尚未执行的工具调用，再继续 agent loop；已完成的步骤不会重复。真实模型无内部状态；deterministic 模型恢复时需从剩余输出开始配置。
- 并行执行只影响工具调度，observation 仍按模型返回的工具顺序排列；默认关闭，避免改变旧 CLI/benchmark 行为。

### 环境（`--environment-class`）

| 类 | 依赖 |
| --- | --- |
| `local` | POSIX `sh`（默认） |
| `docker` | `docker` CLI（`MSWEA_DOCKER_EXECUTABLE` 可覆盖） |
| `singularity` | `singularity`（`MSWEA_SINGULARITY_EXECUTABLE` 可覆盖） |
| `bubblewrap` | `bwrap`（`MSWEA_BUBBLEWRAP_EXECUTABLE` 可覆盖） |
| `contree` | Contree HTTP API（`CONTREE_BASE_URL`、`CONTREE_TOKEN`/`NEBIUS_API_KEY`、`NEBIUS_PROJECT_ID`） |
| `swerex_docker` | 本地 SWE-ReX 服务（自动启动/连接） |
| `swerex_modal` | 预创建的 SWE-ReX endpoint（配置 `host`、可选 `port`/`auth_token`）；不支持自动创建 Modal sandbox |

### 轨迹检查器（`inspector` / `mini-inspector`）

```bash
mini-swe-agent inspector .                       # 扫描目录下所有 *.traj.json
mini-swe-agent inspector path/to/run.traj.json --no-reasoning
mini-inspector path/to/dir --reasoning
```

按键：`l`/`→` 下一步，`h`/`←` 上一步，`0` 首步，`$` 末步，`L`/`H` 切换轨迹，`j`/`k`（或方向键）滚动，`r` 切换 reasoning 显示，`q`/`Esc` 退出。

### 基准测试

```bash
# SWE-bench 批量
mini-swe-agent swebench --subset verified --split test -m anthropic/claude-sonnet-4-5-20250929 --workers 4 -o results/

# SWE-bench 单实例
mini-swe-agent swebench-single --subset verified --split test -m anthropic/claude-sonnet-4-5-20250929 -i 0

# ProgramBench 批量
mini-swe-agent programbench --workers 4 -o results/
```

- `--subset` 支持内置名称（`full`、`verified`、`lite`、`multimodal`、`multilingual`、`smith`、`rebench`）、本地 JSON/JSONL/Parquet 文件或目录（Hugging Face 风格，`<split>.jsonl` / `<split>-*.parquet`）、以及 Hugging Face datasets-server 可服务的标准数据集。**不支持**需要 Python `datasets` 脚本的数据集。
- 批量选项：`--slice`、`--filter`、`--shuffle`、`--redo-existing`、`--workers`、`--output`；结果包含 `preds.json`（SWE-bench）、`exit_statuses_*.yaml` 与 `minisweagent.log`。
- ProgramBench 任务目录按 `PROGRAMBENCH_TASKS_DIR` → `.venv`/`VIRTUAL_ENV`/`PYTHONPATH` 下的 `programbench/data/tasks` → 系统路径查找；需要 `docker` 环境拷贝 submission。

### hello-world

```bash
mini-swe-agent hello-world -t "Say hello" -m anthropic/claude-sonnet-4-5-20250929
```

需要可用的 sextant 服务与模型名。

## 作为 Rust 库使用

需要现有 CLI/配置/trajectory 兼容 API 时使用 facade；自定义 agent runtime 优先只依赖 `minisweagent-core`（见上文嵌入示例）。

```toml
[dependencies]
minisweagent-rs = { path = "../rust/minisweagent-rs" }
```

最小示例（确定性模型 + 本地环境）：

```rust
use minisweagent_rs::agent::{AgentConfig, DefaultAgent};
use minisweagent_rs::environment::{LocalEnvironment, LocalEnvironmentConfig};
use minisweagent_rs::model::{DeterministicModel, DeterministicModelConfig};
use minisweagent_rs::trajectory::Message;
use serde_json::{Map, json};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let mut extra = Map::new();
    extra.insert(
        "actions".into(),
        json!([{"command": "echo COMPLETE_TASK_AND_SUBMIT_FINAL_OUTPUT"}]),
    );
    extra.insert("cost".into(), json!(1.0));
    let model = DeterministicModel::new(DeterministicModelConfig {
        outputs: vec![Message::new("assistant", json!("Finishing the task.")).with_extra(extra)],
        ..Default::default()
    })?;
    let env = LocalEnvironment::new(LocalEnvironmentConfig::default())?;
    let config = AgentConfig {
        system_template: "You are a helpful assistant.".into(),
        instance_template: "Task: {{task}}".into(),
        step_limit: 5,
        ..Default::default()
    };
    let mut agent = DefaultAgent::new(model, env, config)?;
    agent.run("Say hello", json!({})).await?;
    Ok(())
}
```

Facade 主要模块：`agent`、`model`（`DeterministicModel`、`SextantModel`、`SharedModelStats`）、`environment`、`context`、`config`、`trajectory`、`benchmark`、`inspector`、`cli`、`port`；core 公共类型同时从 crate 根重导出。

## 常见问题

- **`mini-swe-agent config setup` 报 `Got unexpected extra argument(s) (config setup)`**：当前 shell 激活了 Python 虚拟环境（提示符带 `(mini-swe-agent)`）时，`mini-swe-agent` 会命中 `.venv/bin/mini-swe-agent`（Python 原版，只接受 `mini` 参数），不会调用 Rust 二进制。使用 Rust 版请运行 `./mini-swe-agent config setup`、绝对路径，或把 `cargo install --path rust/app` 安装目录放到 `PATH` 前面；Python 原版对应命令是 `mini-extra config setup`。
- **交互式 setup 没有询问 API key**：这是预期行为。sextant 模式由 sextant 持有并路由 provider key；Wizard 只保存模型名和 sextant 地址。直连 OpenAI/Anthropic 时仍通过环境变量或 `model.api_key` 提供 key。

## 已知限制

- **Modal 自动创建 sandbox**：不支持。`SwerexModalEnvironment` 只连接预创建的 SWE-ReX endpoint（`host`）；未提供 `host` 时直接报错，原因见 `research/modal.md`。
- **直连协议范围**：内置直连只实现 OpenAI Chat Completions 与 Anthropic Messages 两种协议（OpenAI Responses API 仍走 sextant）；不内置各 provider 的价格表，成本需通过 `model.pricing` 或 `cost_tracking: ignore_errors` 配置。
- **Python import API**：不提供（ADR-001/009）；库调用方使用 Rust 公共 API。
- **Hugging Face script 数据集**：不支持（ADR-008）。
- **失败用例 stderr 文本**：退出码与成功输出逐字兼容；非零退出的 stderr 只保证非空，不复刻 Python Rich traceback（ADR-025）。
- **Rich 外观**：ANSI 颜色与面板布局与 Python 不同，文本内容、换行与退出码一致（ADR-007）。
- **Inspector**：ratatui 实现，缺少原版的 `e`/`E`（jless）与 `R`（reload）按键（ADR-006）。

## 开发与验证

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace
cargo tree --manifest-path rust/Cargo.toml -p minisweagent-core
cargo check --manifest-path rust/Cargo.toml -p minisweagent-rs --no-default-features
cargo run --manifest-path rust/Cargo.toml -p minisweagent-core-example
```

差分回放（需要仓库根目录的 `reference/` 与 `.venv`）：

```bash
PATH="$PWD/reference:$PATH" rust-anything app replay . --build "cargo run --quiet --manifest-path rust/app/Cargo.toml --bin mini-swe-agent --"
PATH="$PWD/reference:$PATH" rust-anything app drift .
```

详见 `HANDOFF.md`。
