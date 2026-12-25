# mini-SWE-agent Rust agent runtime 设计

- 日期：2026-12-24
- 分支：`blunt/dev-rust`
- Worktree：`/home/fengshuai/orca/workspaces/mini-swe-agent/blunt-dev-rust`
- 基线：`e7426dc`（Rust 端口已 lift，纯 Rust，无 Python fallback）
- 状态：Phase 1-5 已实现（2026-12-25）；core/providers/envs/compat/facade 拆分、feature gates、外部 core 嵌入示例与回归验证均完成
- 关联文档：`docs/superpowers/specs/2026-12-23-rust-port-design.md`、`rust/README.md`、`rust/DECISIONS.md`

## 1. 背景与意图

当前 `rust/` 是 mini-SWE-agent 的忠实 Rust 移植：保留原 CLI、YAML 配置、Python 兼容 trajectory、benchmark、inspector 与 SWE-bench 行为。它已经是一个可独立运行的纯 Rust 应用，但本质仍是**面向单任务 SWE-bench 的 bash agent**，不是可组合的通用 agent runtime。

用户希望把它改造成基础的 agent 运行时模块，类似最简 pi 衍生出多个 agent 项目的路线：

- 一个足够小、稳定、可嵌入的 Rust 核心循环；
- 工具、模型、环境、上下文、限制条件通过接口扩展；
- 现有 `mini`、`mini-extra`、`swebench`、`swebench-single`、`programbench`、`inspector` 等 CLI 与兼容行为继续作为外层保留；
- 其他 Rust 项目可以只依赖核心运行时，按需选择 provider、environment 与工具。

本设计只定义目标架构、接口边界、迁移步骤和验收标准；不包含实现代码。

## 2. 目标、非目标与反目标

### 目标

1. 拆出 `minisweagent-core`：最小 agent runtime，无 CLI、TUI、benchmark、HTTP provider 重依赖。
2. 引入通用 `Tool` 抽象与 `ToolRegistry`，支持多工具调用；现有 bash 工具成为内置 `BashTool`。
3. 将 agent loop 事件化，支持事件观察、限制条件策略、上下文策略与取消 token。
4. 保持现有 `minisweagent-rs` 对外 API 与 `rust/app` CLI 兼容，现有 83 个测试与 39 个录制用例持续通过。
5. 保持 Python 兼容配置、trajectory 格式、benchmark 与 inspector 作为兼容层，不污染核心 API。
6. 通过 feature flag 控制重依赖，核心 crate 不引入 `clap`、`ratatui`、`parquet`、`reqwest` 等外围依赖。
7. 为后续 agent 项目提供稳定扩展点：自定义工具、自定义模型协议、自定义环境、自定义上下文策略、事件监听。

### 非目标

- 不实现完整 MCP、浏览器自动化、多 agent 协作、长期记忆/RAG、规划器等上层框架能力；这些由下游项目基于 core 扩展。
- 原第一阶段未计划流式 token、并行工具与 session；2026-12-25 用户将其追加为最小可用 runtime 的必需能力并已实现（ADR-032），后续 crate 拆分继续保留这些能力。
- 不重写 sextant；现有 `SextantModel`、直连 OpenAI/Anthropic `ProviderModel` 保留并移动到 provider crate。
- 不改变现有 CLI 名称、参数、退出码、成功路径文本、帮助文本与 trajectory 结构。
- 不把 Python 兼容字段（`mini-swe-agent-1.1`、`info.config.*_type`、Python 点分 `model_type`）带入 core 的必选模型；由 compat 层负责映射。
- 不主动删除现有 Python 参考源码、文档和录制用例。

### 反目标

- 不做一次性大重构后才发现行为漂移；按阶段小步迁移，每阶段跑现有回归。
- 不在 core 里继续硬编码 `bash`、`mini-swe-agent` 版本号或 Python 点分类型名。
- 不为了通用性把现有 CLI 行为改掉，也不通过删除/收窄测试让重构通过。
- 不在 core 中引入全局可变状态或隐式环境变量读取；依赖通过构造参数显式注入。

## 3. 现状约束与可复用资产

### 3.1 规模与边界

按当前代码 `wc -l` 统计：

| 模块 | 约行数 | 说明 |
| --- | ---: | --- |
| `agent + context + trajectory` | 1,225 | 核心循环、上下文管理、消息/轨迹 |
| `model` | 1,744 | Model trait、actions、sextant/provider/deterministic、stats |
| `environment` | 1,760 | local、docker、singularity、bubblewrap、contree、swerex |
| 其他（config、cli、benchmark、inspector、port） | 约 5,000 | 兼容、入口与外围功能 |
| 核心库合计 | 约 4,729 | `minisweagent-rs/src` 非外围部分 |

核心循环本身很小，适合抽取；主要风险在现有接口把 bash 和兼容格式写死。

### 3.2 当前可复用资产

- `DefaultAgent<M: Model, E: Environment>`：step/cost/wall-time 限制、格式错误计数、`save`、退出状态。
- `Model` trait：`query`、`query_text`、`context_window`、`format_observation_messages`、`get_template_vars`、`serialize`。
- `Environment` trait：执行命令、模板变量、序列化；已有 local/docker/singularity/bubblewrap/contree/SWE-ReX 实现。
- `ContextManager`：`full`、`truncate`、`compact` 三种策略。
- `SextantModel`、直连 `ProviderModel`（OpenAI Chat / Anthropic Messages）、`DeterministicModel`。
- Python 兼容 trajectory writer、配置加载、benchmark、inspector、39 个录制用例与 83 个测试。
- `rust-anything app replay` / `drift` 行为基线。

### 3.3 当前耦合点（需要在设计中解决）

1. **bash 工具写死**
   - `model/actions.rs`：`bash_tool()` 固定 schema；`parse_toolcall_actions` 强制 `name == "bash"` 且必须带 `command`。
   - `model/actions.rs` 的 `Action` 只有 `command` / `tool_call_id`；`environment/mod.rs` 的 `Action` 只有 `command`。
   - `Environment::execute(&Action)` 只能执行 shell 命令，无法表达任意工具调用。

2. **Agent loop 固定**
   - `DefaultAgent::run/step/query/execute_actions` 固定顺序执行；无事件、hook、取消、流式或策略注入。
   - `InteractiveAgent` 是独立实现，不是 runtime 的交互扩展。

3. **Context 策略为枚举**
   - `context/mod.rs` 的 `ContextKind::{Full, Truncate, Compact}` 和 `ContextManager::prepare` 直接 match；`compact` 依赖 `Model`。
   - 自定义 memory/RAG/摘要策略需要改 core 枚举。

4. **Model 与 observation 格式耦合**
   - `Model` trait 包含 `format_observation_messages`，每个模型实现都要理解 bash observation 模板。
   - 通用 runtime 中，模型应只返回 assistant 消息与工具调用；observation 格式化属于工具/runtime 层。

5. **Python 兼容层与核心同 crate**
   - `lib.rs` 同时导出 `agent`、`model`、`environment`、`config`、`cli`、`benchmark`、`inspector`、`port`。
   - `AgentConfig` 含 `agent_type`、`context_value`、`extra_config`；`DefaultAgent::serialize` 固定输出 `mini-swe-agent-1.1` 和 Python 点分 `model_type`。
   - CLI/YAML/benchmark/inspector 与核心共享依赖，库使用者会连带 `clap`、`ratatui`、`parquet` 等。

6. **运行时能力缺口**
   - 模型 HTTP 非流式；`SharedModelStats` 使用 `Mutex`；错误统一 `anyhow`，无结构化错误分类。
   - 无 session/checkpoint/resume 抽象；`DefaultAgent::run` 只能跑一个内存中的任务。
   - 无取消 token；工具执行顺序固定。

### 3.4 兼容基线

重构期间以下必须保持：

- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test --workspace`（当前 83 passed）
- `rust-anything app replay`（当前 39/39，fallback 0.0%）
- 现有 CLI 的 `--help`、成功路径输出、退出码与 trajectory 字段保持兼容
- `minisweagent-rs` 现有公开类型和 `rust/app` 调用路径可用（通过 facade 过渡）

## 4. 目标架构

### 4.1 Crate 划分

```text
rust/
  Cargo.toml
  minisweagent-core/        # 新：最小运行时，无 CLI/HTTP/TUI/benchmark 重依赖
  minisweagent-providers/   # 新：SextantModel、ProviderModel、DeterministicModel
  minisweagent-envs/        # 新：local/docker/singularity/bubblewrap/contree/swerex
  minisweagent-compat/      # 新：Python 兼容配置/trajectory/CLI/benchmark/inspector/BashTool 装配
  minisweagent-rs/          # 保留：对外 facade，重导出 core/providers/envs/compat，保持现有 import
  app/                      # 保留：mini-swe-agent / mini-inspector 薄入口
```

依赖方向：

```text
app -> minisweagent-rs (facade) -> minisweagent-compat -> minisweagent-core
                                             \-> minisweagent-providers -> minisweagent-core
                                             \-> minisweagent-envs      -> minisweagent-core

外部嵌入方 -> minisweagent-core (+ 可选 providers/envs)
```

约束：

- `minisweagent-core` 不得依赖 `clap`、`ratatui`、`crossterm`、`parquet`、`reqwest`、`libc`、benchmark/inspector 代码。
- `minisweagent-core` 不读取环境变量、不加载 YAML、不写固定 trajectory 文件；这些由 compat 层完成。
- `minisweagent-rs` 作为兼容 facade 保留，避免现有 `rust/app`、测试和外部调用方同时改 import；稳定后再决定是否缩减为纯重导出 crate。
- 重依赖通过 feature flag 控制，至少区分：
  - `minisweagent-providers`: `sextant`、`openai`、`anthropic`、`deterministic`
  - `minisweagent-envs`: `local`（默认）、`docker`、`singularity`、`bubblewrap`、`contree`、`swerex`
  - `minisweagent-compat`: `cli`、`benchmark`、`inspector`（默认保持当前全部能力）
  - `app`: 默认启用现有完整能力

### 4.2 Core 数据模型

为降低迁移风险，core 初期保留现有 JSON-backed `Message` 作为轨迹消息载体，新增类型化边界对象；不一次性重写消息结构。

```rust
pub struct ToolCall {
    pub id: Option<String>,
    pub name: String,
    pub arguments: Value,
}

pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
}

pub struct ToolResult {
    pub output: String,
    pub returncode: i32,
    pub exception_info: String,
    pub submitted: Option<String>,
    pub metadata: Value,
}

pub struct ModelRequest<'a> {
    pub messages: &'a [Message],
    pub tools: &'a [ToolSpec],
    pub kwargs: &'a Value,
}

pub struct ModelResponse {
    pub message: Message,
    pub tool_calls: Vec<ToolCall>,
    pub usage: Option<Value>,
    pub raw: Value,
}
```

`Message` 保留 `role`、`content`、`fields`、`extra`，以兼容现有 trajectory 与 Python 字段；core 提供 `Message::tool_calls()` 等类型化访问器，compat 负责 Python 兼容 JSON 输出。

### 4.3 Tool 抽象

```rust
#[async_trait]
pub trait Tool: Send + Sync {
    fn spec(&self) -> ToolSpec;
    async fn execute(&self, call: &ToolCall, ctx: &ToolContext) -> ToolResult;
}

pub struct ToolContext {
    pub cwd: Option<PathBuf>,
    pub env: BTreeMap<String, String>,
    pub timeout: Option<Duration>,
    pub cancel: CancelToken,
}

pub struct ToolRegistry {
    tools: HashMap<String, Arc<dyn Tool>>,
}
```

- `ToolRegistry::specs()` 提供给模型；`ToolRegistry::execute(call, ctx)` 按名字分发。
- 未知工具、参数错误、解析失败由 runtime 转成可配置的格式错误；bash-only 兼容模式保留现有错误文本。
- `BashTool` 是内置工具：实现现有 `bash` schema、`command` 参数校验，并把 `ToolCall` 转成当前 `Environment` 的命令执行。
- `Environment` 在第一阶段保持“shell 执行后端”职责；`BashTool` 依赖 `Arc<dyn Environment>`。后续非 bash 工具可通过扩展 `Environment` 或独立服务实现，不在第一阶段强行抽象文件/网络 API。
- 删除 `parse_toolcall_actions` 对 `"bash"` 的硬编码；兼容层可配置仅注册 `BashTool`，从而保持旧错误文本。

### 4.4 Model 抽象

core 的 `Model` 只负责模型协议，不再负责 bash observation 格式化：

```rust
#[async_trait]
pub trait Model: Send + Sync {
    async fn query(&self, request: ModelRequest<'_>) -> Result<ModelResponse>;
    async fn query_text(&self, messages: &[Message]) -> Result<ModelResponse>;
    fn context_window(&self) -> usize;
    fn get_template_vars(&self) -> Value;
    fn serialize(&self) -> Value;
}
```

- `format_observation_messages` 移到 `ObservationFormatter` / `BashTool` / compat 层；模型实现不再知道 bash 模板。
- 现有 provider/sextant/deterministic 实现迁移到 `minisweagent-providers`，保留请求体、鉴权、thinking、成本计算行为。
- `query_text` 保留用于 context compaction；新协议可按 `ModelRequest` 扩展。
- 第一阶段不引入流式 trait；后续可增加 `query_stream` 或 `ModelStream`，不破坏 `query`。

### 4.5 Context 策略

```rust
pub trait ContextPolicy: Send {
    async fn prepare(
        &mut self,
        input: ContextInput<'_>,
        model: &dyn Model,
    ) -> Result<ContextResult>;

    fn serialize(&self) -> Value;
}
```

- 内置实现：`FullContext`、`TruncateContext`、`CompactContext`，迁移现有 `ContextManager` 逻辑。
- 自定义策略通过 `AgentRuntime::builder().context(...)` 注入，不再改 core 枚举。
- 兼容层默认选择与现有配置一致：`context_class` 映射到三个内置实现；`compact` 的 prompt/summary 模板仍由 compat 配置提供。

### 4.6 Agent loop 与事件

```rust
pub struct AgentRuntime {
    model: Arc<dyn Model>,
    tools: ToolRegistry,
    context: Box<dyn ContextPolicy>,
    limits: Arc<dyn RunLimits>,
    events: Arc<dyn EventSink>,
    config: RunConfig,
    messages: Vec<Message>,
    state: RunState,
}

impl AgentRuntime {
    pub async fn run(&mut self, task: &str, extra_vars: Value) -> Result<RunOutcome>;
    pub async fn step(&mut self) -> Result<StepOutcome>;
    pub fn messages(&self) -> &[Message];
    pub fn state(&self) -> &RunState;
}
```

事件：

```rust
pub enum AgentEvent {
    RunStarted { task: String },
    ModelRequest { message_count: usize },
    ModelResponse { message: Message },
    ToolCallStarted { call: ToolCall },
    ToolResult { call: ToolCall, result: ToolResult },
    MessageAdded { message: Message },
    RunFinished { status: ExitStatus },
}
```

- `EventSink` 同步非阻塞发送；异步消费者可用 channel 适配，避免在 agent loop 内 await 事件处理。
- `RunLimits` 抽象 step/cost/wall-time/token 等停止条件；默认实现复刻当前 `step_limit`、`cost_limit`、`wall_time_limit_seconds` 与退出消息文本。
- `CancelToken` 在模型调用前、工具调用前和工具执行边界检查；取消时产生明确退出状态，不静默丢消息。
- `RunConfig` 包含 system/instance 模板、输出路径、格式错误上限、初始变量等；不包含 YAML/环境变量。
- `DefaultAgent` 作为兼容包装保留：内部持有 `AgentRuntime`，装配 `BashTool`、`LegacyObservationFormatter`、`LegacyLimits`，维持现有 `new/run/step/serialize/save` 签名与输出。

### 4.7 兼容层（`minisweagent-compat`）

保留现有行为，不把兼容负担放进 core：

- `config`：YAML、key=value、`MSWEA_*`、全局 `.env`、builtin assets。
- `trajectory`：Python 兼容 JSON writer/reader、`mini-swe-agent-1.1`、`info.config.*_type`、Python 点分类型名。
- `cli`：现有 `mini`、`mini-extra`、`config`、`hello-world`、`swebench`、`swebench-single`、`programbench` 入口与帮助文本。
- `benchmark` / `inspector`：原样迁移，feature gate 保留。
- `BashTool` 装配与 legacy observation/format-error 文本。
- `InteractiveAgent` 保留为兼容层实现，基于 `AgentRuntime::step` 或内部复用同一循环；不强迫 core 处理交互 UI。

### 4.8 Trajectory 与配置边界

- core 的 `Trajectory`/`RunState` 是 canonical 数据；compat 的 `mini-swe-agent-1.1` 是适配器。
- 第一阶段不改变磁盘 JSON 结构；core 序列化结果由 compat 转换为 Python 兼容格式。
- 新工具/新事件的扩展字段只进入 canonical trajectory；compat 写出时按兼容规则保留或忽略，避免破坏旧消费者。
- 现有 `reference/`、`rust/app-cases/` 继续作为差分基线，不在重构中重新录制除非明确行为变更。

## 5. 迁移步骤

### Phase 0：基线冻结（设计完成后）

- 记录当前 HEAD、83 个测试、39/39 replay、39/39 drift。
- 本设计文档与 ADR 提交。
- 不改代码。

### Phase 1：Core + Tool 抽象（最小可运行切片）

1. 新建 `rust/minisweagent-core`，放入 `Message`/`Trajectory` 基础类型、`ToolCall`/`ToolSpec`/`ToolResult`/`Tool`/`ToolRegistry`、`Model` trait、`Environment` trait、`AgentEvent`、`RunConfig`、`CancelToken`。
2. 实现 `BashTool`：包装现有 shell 执行逻辑，保持 bash schema 和命令执行行为。
3. 把 `DefaultAgent` 的循环抽到 core `AgentRuntime`；兼容层保留 `DefaultAgent` 原 API，内部委托 runtime。
4. `parse_toolcall_actions` 改为通用 `ToolRegistry` 解析；兼容层注册 `BashTool` 并保持旧错误文本。
5. 保留 `ContextManager` 作为初始 `ContextPolicy` 实现，先不拆 provider/env crate。
6. 验收：现有 83 测试、39 replay 通过；新增一个非 bash `Tool` 单元测试（不注册到 CLI，仅证明扩展点）。

### Phase 2：Provider / Environment 拆分

1. 新建 `rust/minisweagent-providers`，迁移 `SextantModel`、`ProviderModel`、`DeterministicModel`、`ThinkingLevel`、stats；依赖 core。
2. 新建 `rust/minisweagent-envs`，迁移 local/docker/singularity/bubblewrap/contree/swerex；依赖 core。
3. `minisweagent-rs` 保留 facade 重导出；`rust/app` 不改变 import。
4. 验收：`cargo test --workspace`、replay、drift 通过；`cargo tree -p minisweagent-core` 不含 `reqwest`/`clap`/`ratatui`/`parquet`/`libc`。

### Phase 3：Compat 拆分与薄入口

1. 新建 `rust/minisweagent-compat`，迁移 config、trajectory 兼容 writer、CLI、benchmark、inspector、builtin assets、`InteractiveAgent`、legacy 装配。
2. `rust/app` 变成薄入口，仅依赖 compat/facade。
3. 引入 feature flags；默认 feature 保持现有全部能力。
4. 验收：CLI 帮助/成功输出/退出码/trajectory 与基线一致；`cargo test --workspace` 与 replay 通过。

### Phase 4：运行时策略与事件完善

1. 将 `ContextManager` 正式拆成 `ContextPolicy` trait 与三个实现。
2. 补齐 `RunLimits`、`EventSink`、`CancelToken` 的测试；验证事件顺序、取消、限制退出文本。
3. 增加外部嵌入示例（不依赖 compat）编译测试。
4. 可选：流式 model、并行工具、session/checkpoint 另开设计；不阻塞 Phase 1-3。

### Phase 5：清理与稳定

- 移除重复代码与过渡 shim；确认 `minisweagent-rs` facade 的公开 API 文档。
- 更新 `rust/README.md`、`rust/MAP.md`、`rust/HANDOFF.md` 与 `DECISIONS.md`。
- 评估 core 是否发布（`publish` 仍可保持 false，直到 API 稳定）。

## 6. 验证与完成标准

每个阶段都必须满足：

1. `cargo fmt --manifest-path rust/Cargo.toml --all -- --check` 通过。
2. `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings` 通过。
3. `cargo test --manifest-path rust/Cargo.toml --workspace` 通过，且不删除现有行为覆盖。
4. `PATH="$PWD/reference:$PATH" rust-anything app replay . --build "cargo run --quiet --manifest-path rust/app/Cargo.toml --bin mini-swe-agent --"` 39/39 通过，fallback 0.0%。
5. `PATH="$PWD/reference:$PATH" rust-anything app drift .` 原始/构建用例匹配；未录制文档示例不因重构新增。
6. `cargo tree -p minisweagent-core` 不含 CLI/TUI/benchmark/HTTP 重依赖（Phase 2 后）。
7. 至少一个外部 crate/path dependency 示例能只依赖 `minisweagent-core` 编译并通过自定义 `Tool` 调用。

最终完成标准：

- `minisweagent-core` 可作为独立库使用，包含通用 `Tool`、`Model`、`Environment`、`ContextPolicy`、`AgentRuntime`、事件与限制策略。
- 现有 CLI、benchmark、inspector、配置与 Python 兼容 trajectory 全部由 compat 层提供，行为不回退。
- 新增工具不需要修改 core agent loop；新增上下文策略不需要修改 core enum；新增模型协议不需要修改 agent loop。
- 现有 83 个测试与 39 个录制用例持续通过。
- 当前 workspace 117 个测试、39/39 replay、39/39 drift 用例匹配；外部 core 嵌入示例可编译运行。

## 7. 风险与处理

| 风险 | 处理 |
| --- | --- |
| `Model` trait 拆分影响 provider/tests | 先保留兼容 adapter，Phase 1 同步修改全部实现并跑编译/测试；不在 core 保留 bash 专用方法 |
| 轨迹 JSON 字段漂移 | 保持 JSON-backed `Message`，compat writer 不变；每阶段跑 replay/drift 与黄金用例 |
| bash 错误文本/observation 模板变化 | `BashTool` + `LegacyObservationFormatter` 保持旧字符串；新增通用路径只用于新工具 |
| `async_trait` 与 trait object 生命周期 | 请求/响应使用 owned 数据，runtime 持有 `Arc<dyn ...>`；补对象安全与并发测试 |
| 重依赖泄漏到 core | feature flags + `cargo tree` 检查；CI/验收显式断言 |
| 一次改动过大导致回归难定位 | Phase 1 先 core+tool，Phase 2 再拆 provider/env，Phase 3 才拆 compat；每阶段单独提交 |
| 外部用户依赖 `minisweagent-rs` 旧路径 | 保留 facade 重导出，Phase 3 前不改 `rust/app` import |
| 范围膨胀到 MCP/多 agent/流式 | 明确列入非目标；Phase 4 以后再单独设计 |

## 8. 已定决策与待确认项

已定（按本设计执行）：

- 采用 `core + providers + envs + compat + facade` 分层，不把所有代码继续堆在 `minisweagent-rs`。
- `minisweagent-core` 使用 trait 注入模型、工具、环境、上下文、限制与事件；不读取 YAML/环境变量。
- 第一阶段 `Environment` 仍作为 shell 执行后端，`BashTool` 包装它；不强行在第一阶段抽象文件/浏览器/MCP 能力。
- 第一阶段保持非流式、顺序工具执行；事件和取消先实现，流式/并行另议。
- 现有 CLI 与 Python 兼容 trajectory 由 compat 层保持；core 不输出 Python 点分类型名。

待实施时确认：

1. `minisweagent-rs` facade 是否长期保留，还是在 API 稳定后缩减为 re-export；当前设计保留。
2. `AgentRuntime` 对外采用 `Arc<dyn Model>` + `ToolRegistry`，是否同时提供泛型 builder 便利 API；优先 trait object，避免泛型爆炸。
3. `ContextPolicy` 的 `prepare` 是否允许返回额外事件/费用；当前返回 `ContextResult`，后续按需要扩展。
4. core 是否发布 crates.io；在 API 稳定前保持 `publish = false`。

## 9. 实施起点与当前进度

2026-12-25：流式 token、并行工具、session checkpoint/resume 已实现并接入 CLI；SSE 公共模块为 `llm-stream`，sextant 与 mini-SWE-agent 共用。Phase 1-5 的 crate 拆分、feature gates、运行时策略测试和外部 core 嵌入示例已完成。

从 Phase 1 开始，不先动 provider/env/CLI：

1. 新建 `rust/minisweagent-core`，先放 `Message`/`ToolCall`/`ToolSpec`/`ToolResult`/`Tool`/`ToolRegistry`/`Model`/`Environment`/`AgentEvent`/`RunConfig`/`CancelToken`。
2. 实现 `BashTool` 适配现有 `Environment`，保持 bash schema 与命令执行结果。
3. 把 `DefaultAgent` 循环迁移到 core `AgentRuntime`；`DefaultAgent` 在 compat 层保留原 API，内部委托。
4. 跑 `cargo fmt`、`cargo clippy`、`cargo test --workspace`、`rust-anything app replay`，确认 83 tests / 39/39 不变。
5. 通过后再进入 Phase 2 拆 `minisweagent-providers` 与 `minisweagent-envs`。
