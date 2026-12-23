# mini-SWE-agent 纯 Rust 转换设计

- 日期：2026-12-23
- 分支：`blunt/dev-rust`
- Worktree：`/home/fengshuai/orca/workspaces/mini-swe-agent/blunt-dev-rust`
- 状态：待批准

## 1. 意图与背景

将 mini-SWE-agent 从 Python 运行时完整转换为纯 Rust 应用，使其他 Rust 项目能够以库或二进制形式复用，同时保留现有 CLI、配置、trajectory 与 benchmark 行为。

当前仓库是干净的 `main`，基线提交为 `eea7bc9f9c5eed05a176203c4eb8734c95d26e1e`。`rust-anything analyze --whole-app` 的结论：

- 63 个源文件、60 个测试文件、4,624 LOC、9 个迁移单元。
- 13 个入口，形态为 CLI。
- 核心 3,399 LOC 的 agents、contexts、environments、models、run 与 utilities 互相依赖，需作为一个核心波次迁移。
- 动态导入工厂、字符串索引、动态正则、共享状态与 Python 数值语义是主要风险。
- LiteLLM、Portkey、SWE-ReX、Contree、Modal、Textual、datasets、ProgramBench 没有直接 Rust crate 映射。

用户已确认：

1. 目标为完整纯 Rust 替换，最终 Rust 程序不依赖 Python 运行时。
2. 保留全部入口，包括 `mini`、`mini-swe-agent`、`mini-extra`、`mini-e`、hello-world、inspector 与 benchmark 入口。
3. CLI 参数、退出码、错误文本、配置字段、trajectory JSON 结构保持精确兼容；仅时间戳、UUID 等非确定值允许归一化。
4. LLM 代理复用现有 `sextant` 项目。
5. TUI 与 inspector 要求功能等价，不要求 Textual 的像素级外观。
6. CLI 的文本内容、换行、退出码和帮助信息精确兼容；ANSI 颜色、加粗、面板布局可因 Rust 终端库不同而变化。
7. Benchmark 覆盖内置 SWE-bench 数据集、标准 Hugging Face Parquet/JSON/JSONL 与本地文件路径；不保证 Python 自定义 script 数据集。

## 2. 目标、非目标与反目标

### 目标

- 在 `rust/` 下建立 Rust workspace，最终产物包含可复用的 `mini-swe-agent` 库和全部 CLI 二进制。
- Rust 二进制不启动、导入或依赖 Python。
- 保留现有 YAML 配置、环境变量、CLI 参数、退出码、错误文本、trajectory 与 benchmark 输出格式。
- 使用 `sextant` 的本地 HTTP 接口统一模型访问，工具调用循环仍由 Rust agent 实现。
- 使用 `rust-anything` 的 whole-app 流程完成行为记录、前门回退、单元迁移、回放验证与最终 lift。
- 其他 Rust 项目可通过 path dependency 或 workspace member 方式集成。

### 非目标

- 不保留 Python import API 作为 Rust 版的运行时兼容层；Python 源码仅作为差分测试参考。
- 不要求 TUI 与 Textual 像素级一致。
- 不在本轮重写 `sextant`，不把 `sextant` 的 Topcoat handler 嵌入 agent 进程。
- 不主动删除上游文档、许可证与 Python 参考源码。

### 反目标

- 不以“能编译”替代行为兼容。
- 不以静默回退 Python 伪装纯 Rust。
- 不删除或 narrowed 原有测试来让迁移门禁通过。
- 不把无法映射的第三方 SDK 静默替换为功能子集。

## 3. 约束与已确认事实

### 运行时与工具

- Rust：`rustc 1.102.0-nightly`、`cargo 1.102.0-nightly`。
- `rust-anything` 本地源码版本为 6.3.0，当前未安装全局命令；使用本地源码 `cargo run` 执行只读分析，实施时再构建本地 CLI。
- 当前 checkout 是共享主 checkout，不能直接切分支；已通过 Orca 创建独立 worktree，分支为 `blunt/dev-rust`。

### 现有行为边界

- `DefaultAgent` 的线性消息循环、限制条件、格式错误恢复、trajectory 保存是核心契约，见 `src/minisweagent/agents/default.py`。
- `LocalEnvironment` 使用独立子 shell、合并 stdout/stderr、超时杀进程组，并识别 `COMPLETE_TASK_AND_SUBMIT_FINAL_OUTPUT`，见 `src/minisweagent/environments/local.py`。
- 模型层通过 tool call 解析 bash action；context compaction 会追加总结请求并改写后续上下文。
- trajectory 使用 Python `json.dumps(..., indent=2)`，默认 `ensure_ascii=True`，并保留字典插入顺序。
- 现有测试覆盖 agent、context、local/docker/singularity 环境、模型消息格式、CLI、配置、inspector 与 benchmark 行为。

### Sextant 集成边界

`sextant` 是独立的有状态 HTTP 服务，不是适合直接嵌入的 LLM SDK：

- 推荐请求：`POST http://127.0.0.1:24080/v1/chat/completions`。
- 模型元数据：`GET /v1/models`，提供 tier、context window、thinking levels。
- 成本单价：回环管理接口 `GET /admin/api/model-prices`；响应本身只给 token usage，不返回美元成本。
- 认证：回环 listener 默认免 key；非回环必须使用 API key。
- tool call 解析、bash 执行、observation 回填由 Rust agent 负责。
- 不直接依赖 `sextant` crate：其转发函数为 `pub(crate)`，handler 与 Topcoat 强耦合，默认 features 会引入数据库、TUI、Web 等重依赖。

## 4. 方案选择

### 方案 A：rust-anything whole-app 迁移（采用）

先记录 Python 程序的外部行为，建立 Rust 前门并 100% 回退到原程序；随后按依赖波次把单元迁入 Rust，每步通过 record/diff/gate 和 app replay；最后 lift 为纯 Rust 应用。

优点：行为基线来自原程序；每步可回滚；符合用户指定工具；最终可证明零 Python 回退。

缺点：周期较长；第三方 SDK 需要逐个研究；精确错误文本和 JSON 序列化需要额外兼容处理。

### 方案 B：一次性手写 Rust 重写

直接建立 Cargo 项目并按现有测试重写。

优点：初期速度快。

缺点：没有过程行为回放；CLI、trajectory、第三方协议和边界错误容易漂移；不符合用户指定工具的工作方式。

### 方案 C：Rust 核心加 PyO3 兼容层

保留 Python 入口与高级集成，只把热点核心迁入 Rust。

优点：复用 Python 生态最快。

缺点：最终仍依赖 Python 运行时，不满足“完整纯 Rust 替换”。

因此采用方案 A。

## 5. 目标架构

### 5.1 目录与 crate

迁移期间遵循 `rust-anything` 的 whole-app 布局：

```text
rust/
  Cargo.toml                 # workspace
  DECISIONS.md               # ADR，用户决策的事实源
  GLOSSARY.md                # Python 术语到 Rust 术语映射
  MAP.md                     # 单元状态与 claim
  HANDOFF.md                 # 会话交接
  RULES.md                   # 行为修正规则
  research/                  # 第三方协议与语义陷阱
  app-cases/                 # 原程序 CLI/HTTP 行为记录
  app/
    Cargo.toml               # package: mini-swe-agent
    src/
      lib.rs                 # 可复用 Rust API
      main.rs                # mini / mini-swe-agent 入口
      cli/                   # clap 参数与兼容输出
      config/                # YAML、env、key-value、recursive merge
      agent/                 # DefaultAgent、InteractiveAgent
      model/                 # SextantModel 与协议适配
      environment/           # local、docker、singularity、bubblewrap、远程环境
      context/               # full、truncate、compact
      trajectory/            # 消息、序列化、Python 兼容 JSON 输出
      benchmark/             # SWE-bench、ProgramBench、进度与预测输出
      inspector/             # ratatui TUI
  <unit>-rs/                 # 迁移期单元 crate，lift 后并入 app
```

最终 `rust/app` 同时提供库和全部二进制。其他 Rust 项目可使用：

```toml
mini-swe-agent = { path = "../mini-swe-agent/rust/app" }
```

Python 源码与测试保留为参考和差分测试材料，但不出现在 Rust 包依赖、启动路径或发布产物中。

### 5.2 公共 Rust API

提供异步核心 API，以适配 HTTP 模型与远程环境：

```rust
use mini_swe_agent::{AgentConfig, DefaultAgent, LocalEnvironment, SextantModel};

let model = SextantModel::new("prime", Default::default())?;
let env = LocalEnvironment::new(Default::default());
let mut agent = DefaultAgent::new(model, env, AgentConfig::default());
let result = agent.run("Fix the issue").await?;
```

约束：

- `Model` 与 `Environment` 使用 trait，默认实现可通过 `SextantModel`、`LocalEnvironment` 等注入。
- agent 状态、消息、cost、call count、context 状态显式建模，不使用无作用域的全局可变状态。
- `MSWEA_GLOBAL_COST_LIMIT` 与 `MSWEA_GLOBAL_CALL_LIMIT` 通过运行期共享的 `Arc<ModelStats>` 注入所有 model 与 benchmark worker；CLI 在 main 中创建并复用，库调用方可在 constructor 中显式传入。
- CLI 使用 Tokio runtime；库调用方自行提供 runtime。
- 本地命令执行使用阻塞边界，避免占用异步 worker。

### 5.3 模型层

- 唯一默认网络客户端为 `SextantModel`，通过 `reqwest` 调用 sextant。
- 主协议使用 OpenAI Chat Completions，保持现有 `tools=[BASH_TOOL]` 与 tool call 消息结构。
- `query_text` 使用 `tool_choice: "none"`，用于 context compaction。
- `model_name` 原样转发给 sextant，由 sextant 解析 tier 或点名模型；不在 Rust 版重写模型名。若 sextant 未配置对应别名，以 sextant 的未知模型错误为准。
- 保留 `model_class` 的既有可接受值作为兼容别名：`litellm`、`openrouter`、`portkey`、`requesty` 及对应 Python 点分路径映射到 Chat Completions；response 类映射到 `/v1/responses`；textbased 类禁用工具调用；`deterministic` 由 Rust 测试模型实现。
- 启动时从 `/v1/models` 读取 context window；显式 `model.context_window` 优先。
- 成本由 token usage 与 `/admin/api/model-prices` 计算：使用响应头 `x-sextant-provider` 与 `x-sextant-model` 精确匹配 `(provider, model)`，input/cache/output token 分别按对应单价计价。管理接口使用 `SEXTANT_ADMIN_TOKEN`（兼容 `LLM_PROXY_ADMIN_TOKEN`）作为 Bearer token。
- 非 USD 币种、缺失单价或无法唯一匹配时，`cost_tracking: default` 报错；`ignore_errors` 按 0 并保留警告语义。
- provider 路由、failover、协议转换与上游认证交给 sextant，不在 Rust 版重复实现 LiteLLM。

### 5.4 配置与 CLI

- 使用 `clap` 保留全部命令、短选项、长选项、别名、默认值与帮助信息。
- CLI 文本内容、换行、退出码与帮助信息精确兼容；Rich 的 ANSI 颜色、加粗和面板布局不作为逐字节契约。非 TTY 输出必须确定，TTY 可使用 Rust 终端库着色。
- 使用 `serde_yaml_ng` 解析 YAML，使用 `minijinja` 渲染模板。
- 实现与 Python 一致的 recursive merge：后值覆盖前值、嵌套字典递归合并、`UNSET` 被跳过。
- 保留 `MSWEA_*` 环境变量、全局配置目录、`.env` 加载和首次配置流程。
- 动态 Python 导入工厂改为 Rust enum/注册表与 `match`，不模拟动态导入。

### 5.5 Agent、context 与环境

- `DefaultAgent` 逐步复刻消息循环、限制检查、格式错误计数、异常退出、cost/call 统计与 trajectory 保存。
- `InteractiveAgent` 保留 `human`、`confirm`、`yolo`、白名单正则、斜杠命令、中断与新任务行为。
- context 保留 `full`、`truncate`、`compact`，包括 token 估算、压缩请求、总结消息与压缩状态序列化。
- `LocalEnvironment` 使用独立进程组、合并输出、UTF-8 replacement、超时杀进程组，并保留提交标记识别。
- Docker、Singularity、bubblewrap 通过原生命令行客户端实现，保留容器/沙箱生命周期与清理行为。
- SWE-ReX、Contree、Modal 先研究其公开 HTTP/gRPC/CLI 协议，再实现原生 Rust 客户端；若协议不可得，记录为阻塞并向用户报告，不静默退回 Python。

### 5.6 Trajectory 与 JSON 兼容

- 使用 `serde_json` 的 `preserve_order` 保持字段插入顺序。
- 实现 Python 兼容的 pretty JSON 输出：两空格缩进、默认 ASCII 转义、数字与布尔格式、最终换行规则与 `json.dumps(..., indent=2)` 一致。
- 保留 `trajectory_format: mini-swe-agent-1.1`、`info.config.*_type`、`model_stats`、`messages`、`extra` 等既有字段。
- 为保持黄金 trajectory 精确兼容，`agent_type`、`model_type`、`environment_type` 继续输出原有 Python 点分路径作为兼容常量；这些字符串不参与运行时导入。
- 对现有 `tests/test_data/*.traj.json` 建立黄金回放，确保 Rust 输出结构与值一致。
- 时间戳、UUID、临时路径仅通过记录阶段的 normalizer 处理，不在 Rust  serializer 中静默修改业务数据。

### 5.7 Benchmark 与 inspector

- SWE-bench：保留 subset/split/slice/filter/shuffle/workers、Docker image 推导、startup command、`preds.json`、trajectory 与进度 YAML。
- datasets：覆盖内置 SWE-bench 数据集、标准 Hugging Face Parquet/JSON/JSONL 与本地 JSON/JSONL/Parquet 路径；不保证 Python 自定义 script 数据集。
- ProgramBench：研究其数据加载与过滤协议，使用原生 Rust 实现；保留 `submission.tar.gz` 与输出目录布局。
- inspector：使用 `ratatui` + `crossterm` 实现 trajectory 加载、消息浏览、工具输出查看与 ANSI/控制字符清理；功能等价即可。

## 6. 迁移流程

1. **基线**：在新 worktree 运行核心 Python 测试，记录现有行为与失败基线。
2. **规划材料**：生成 `rust/DECISIONS.md`、`GLOSSARY.md`、`MAP.md`，写入本轮全部用户决策。
3. **依赖研究**：对 sextant、datasets、ProgramBench、SWE-ReX、Contree、Modal、Textual 与高风险语义写 `rust/research/*.md`，只采用一手来源。
4. **行为记录**：使用 `rust-anything app record` 记录全部 CLI 入口、帮助/错误、配置、本地环境、trajectory 与 benchmark 案例；真实模型调用使用本地 fake sextant，不消耗外部额度。
5. **前门**：`rust-anything app front-door` 建立 Rust 入口，初始 100% 回退 Python，确认 replay 100%。
6. **单元迁移**：按 wave 0 → 3 迁移；每个单元先 record，再实现，再 diff/gate，再 wire 到前门并 replay。
7. **兼容性加固**：补充非 ASCII、emoji、动态正则、超时、退出码、配置覆盖、JSON 顺序与转义、成本未知等边界案例。
8. **Lift**：fallback 为 0、所有单元 gate 通过、obligations 为空后运行 `rust-anything app lift`，得到纯 Rust `rust/app`。
9. **最终验证**：运行 Rust fmt、clippy、test、app replay、drift 与现有行为黄金用例。

## 7. 验证与完成标准

必须全部满足：

- `cargo fmt --all -- --check` 通过。
- 每个 crate 的 `cargo clippy --all-targets -- -D warnings` 通过。
- `cargo test` 通过，且未删除原有行为覆盖。
- `rust-anything gate` 对所有单元通过。
- `rust-anything app replay` 对纯 Rust 产物 100% 通过。
- `rust-anything obligations --check` 无开放项。
- `rust-anything app lift` 成功，fallback 为 0。
- 全部 13 个入口存在并可执行；`mini`、`mini-swe-agent`、`mini-extra`、`mini-e` 名称兼容。
- Rust 运行时路径中不存在 Python 导入、`python` 子进程或 PyO3。
- trajectory 黄金用例在结构和值上兼容；确定性字段保持精确输出。
- TUI 在 PTY 中可启动、浏览 trajectory、退出，不崩溃。
- 本地、Docker/Singularity 可用环境完成命令执行、超时与提交标记测试；不可用的外部环境以协议 mock 验证并不谎报真实环境通过。

## 8. 主要风险与处理

| 风险 | 处理 |
| --- | --- |
| Python 动态导入被分析器判为阻塞 | 用 Rust 注册表/枚举替代，不保留动态导入 |
| Python 字符串按码点、Rust 按字节 | 所有用户可见索引使用 `chars()`，回放加入 Unicode/emoji 用例 |
| Python 任意精度整数与除法/取模语义 | 核心数值使用明确类型；对超出范围输入记录 known-diff 或实现兼容包装 |
| Python JSON ASCII 转义与插入顺序 | 专用 trajectory writer，黄金文件回放 |
| 第三方 SDK 无 Rust 实现 | 先研究公开协议；无法实现时停止并报告，不静默缩范围 |
| sextant 成本字段不在响应中 | 使用 usage + model-prices；未知价格遵循 `cost_tracking` |
| Textual 功能面较广 | 先覆盖 trajectory 加载、浏览、搜索、工具输出与退出，再补交互细节 |
| 精确错误文本与 Python traceback 差异 | CLI/用户可见错误逐字兼容；内部 traceback 作为实现细节在 ADR 中明确并单独记录 |
| 共享 checkout 影响其他会话 | 所有改动只在 `blunt/dev-rust` worktree 中进行 |

## 9. 留给实施者的决定

- 单元 crate 的拆分细节与内部模块命名。
- 异步 trait 的具体签名与错误类型层次。
- ratatui inspector 的组件拆分。
- 各第三方协议的请求重试、超时与分页细节，但不得改变已确认的外部行为。
- 临时 bridge crate 在 lift 后的合并方式，只要最终 `rust/app` 可独立构建且无 Python 回退。
