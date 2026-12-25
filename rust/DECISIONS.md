# ADR

## ADR-001: 完整纯 Rust 替换

Status: accepted (2026-12-23)

Context: 目标是把 mini-SWE-agent 集成到其他 Rust 项目，并去掉 Python 运行时依赖。

Decision: 使用 `rust-anything` 的 whole-app 流程迁移全部功能；最终 `rust/app` 是独立 Rust 库与二进制，Python 仅作为差分测试参考。

Consequences: 需要逐单元行为记录与验证；PyO3 兼容层不在范围内。

## ADR-002: 保留全部入口

Status: accepted (2026-12-23)

Context: 现有入口包括 `mini`、`mini-swe-agent`、`mini-extra`、`mini-e`、hello-world、inspector 与 benchmark。

Decision: 全部保留；CLI 名称、参数和退出码兼容。

Consequences: 不能只交付一个核心 CLI；inspector 与 benchmark 也必须迁移。

## ADR-003: 文本与数据精确兼容

Status: accepted (2026-12-23)

Context: 现有测试、脚本和 trajectory 依赖稳定的文本、配置与 JSON 结构。

Decision: CLI 文本内容、换行、退出码、帮助信息、配置字段和 trajectory JSON 精确兼容；仅时间戳、UUID、临时路径等非确定值归一化。trajectory 的 `*_type` 继续输出 Python 点分路径兼容常量。

Consequences: 需要 Python 兼容 JSON writer 和黄金回放；这些字符串不参与运行时导入。

## ADR-004: Sextant 作为 LLM sidecar

Status: accepted (2026-12-23)

Context: 不重复实现 LiteLLM/OpenRouter/Portkey/Requesty；现有 `sextant` 已提供多协议转换、路由、failover 与价格数据。

Decision: `SextantModel` 通过本地 HTTP 调用 `http://127.0.0.1:24080/v1/chat/completions`（response 类用 `/v1/responses`），`model_name` 原样转发；使用 `x-sextant-provider`/`x-sextant-model` 与 `/admin/api/model-prices` 计算成本；不把 `sextant` crate 嵌入进程。

Consequences: 运行时需要可用的 sextant 服务；未知价格按 `cost_tracking` 报错或忽略。

## ADR-005: 模型类别兼容别名

Status: accepted (2026-12-23)

Context: 现有配置与 CLI 接受 `litellm`、`openrouter`、`portkey`、`requesty`、response 变体、textbased 变体和 Python 点分路径。

Decision: 保留全部别名映射；`deterministic` 用 Rust 测试模型实现；不模拟动态导入。

Consequences: 既有配置无需改写即可使用 sextant 路由。

## ADR-006: TUI 功能等价

Status: accepted (2026-12-23)

Context: Textual 是 Python 专用 UI 库。

Decision: 使用 ratatui/crossterm 实现 trajectory 加载、浏览、搜索、详情与退出，功能等价即可，不要求像素级复刻。

Consequences: UI 外观可不同，但交互能力必须保留。

## ADR-007: Rich 输出语义兼容

Status: accepted (2026-12-23)

Context: Rich 的 ANSI 颜色与面板布局依赖 Python 库。

Decision: CLI 文本、换行、退出码和帮助信息精确兼容；ANSI 颜色、加粗、面板布局允许不同；非 TTY 输出必须确定。

Consequences: 脚本与快照测试以去 ANSI 的文本为准。

## ADR-008: 数据集与共享统计边界

Status: accepted (2026-12-23)

Context: 任意 Hugging Face script 数据集需要 Python `datasets` 运行时；全局成本限制需要跨 model 实例共享。

Decision: 覆盖内置 SWE-bench 数据集、标准 Hugging Face Parquet/JSON/JSONL 与本地 JSON/JSONL/Parquet；不承诺 Python script 数据集。`MSWEA_GLOBAL_COST_LIMIT`/`MSWEA_GLOBAL_CALL_LIMIT` 通过显式 `SharedModelStats` 注入所有 model 与 worker。

Consequences: 非标准 script 数据集不在兼容承诺内；库调用方可显式共享统计对象。

## ADR-009: Waive 397 obligations
Status: accepted (2026-12-24)
Context: no recorded case exercises 397 obligations: `export:src/minisweagent/__init__.py#Agent`, `export:src/minisweagent/__init__.py#Agent.config`, `export:src/minisweagent/__init__.py#Agent.run`, `export:src/minisweagent/__init__.py#Agent.save`, `export:src/minisweagent/__init__.py#ContextManager`, `export:src/minisweagent/__init__.py#ContextManager.serialize`, `export:src/minisweagent/__init__.py#Environment`, `export:src/minisweagent/__init__.py#Environment.config`, `export:src/minisweagent/__init__.py#Environment.execute`, `export:src/minisweagent/__init__.py#Environment.get_template_vars` and 387 more, listed in rust/obligations-decisions.toml
Decision: waived, because Python import API (module-level classes, protocols and helpers) is not a compatibility target per ADR-001: the Rust port is a library and CLI with its own public API, and the Python package stays only as a differential-test reference
Consequences: `app lift` no longer stops on them, and nothing proves the lifted program reproduces them; delete the entry from the decisions file to make them block again, which a change in the code of the function one names does too, for that one

## ADR-010: Waive 2 obligations
Status: accepted (2026-12-24)
Context: no recorded case exercises 2 obligations: `flag:src/minisweagent/run/hello_world.py#--model`, `flag:src/minisweagent/run/hello_world.py#--task`
Decision: waived, because hello-world always constructs a live LLM call (litellm in the original, sextant in the Rust port); recording a run needs provider credentials, so its two flags are covered by the clap definition and the shared mini runner tests
Consequences: `app lift` no longer stops on them, and nothing proves the lifted program reproduces them; delete the entry from the decisions file to make them block again, which a change in the code of the function one names does too, for that one

## ADR-011: Waive 10 obligations
Status: accepted (2026-12-24)
Context: no recorded case exercises 10 obligations: `flag:src/minisweagent/run/benchmarks/programbench.py#--config`, `flag:src/minisweagent/run/benchmarks/programbench.py#--environment-class`, `flag:src/minisweagent/run/benchmarks/programbench.py#--filter`, `flag:src/minisweagent/run/benchmarks/programbench.py#--model`, `flag:src/minisweagent/run/benchmarks/programbench.py#--model-class`, `flag:src/minisweagent/run/benchmarks/programbench.py#--output`, `flag:src/minisweagent/run/benchmarks/programbench.py#--redo-existing`, `flag:src/minisweagent/run/benchmarks/programbench.py#--shuffle`, `flag:src/minisweagent/run/benchmarks/programbench.py#--slice`, `flag:src/minisweagent/run/benchmarks/programbench.py#--workers`
Decision: waived, because the ProgramBench runner imports the external programbench package for its task list; recording needs that package installed, while the Rust port loads task directories natively and is covered by unit tests
Consequences: `app lift` no longer stops on them, and nothing proves the lifted program reproduces them; delete the entry from the decisions file to make them block again, which a change in the code of the function one names does too, for that one

## ADR-012: Waive 6 obligations
Status: accepted (2026-12-24)
Context: no recorded case exercises 6 obligations: `env:LITELLM_MODEL_REGISTRY_PATH`, `env:MSWEA_MODEL_RETRY_STOP_AFTER_ATTEMPT`, `env:OPENROUTER_API_KEY`, `env:PORTKEY_API_KEY`, `env:PORTKEY_VIRTUAL_KEY`, `env:REQUESTY_API_KEY`
Decision: waived, because provider credentials, the LiteLLM model registry and retry settings are handled by the sextant sidecar (ADR-004); the Rust model never reads them directly
Consequences: `app lift` no longer stops on them, and nothing proves the lifted program reproduces them; delete the entry from the decisions file to make them block again, which a change in the code of the function one names does too, for that one

## ADR-013: Waive 43 obligations
Status: accepted (2026-12-24)
Context: no recorded case exercises 43 obligations: `error:src/minisweagent/models/litellm_model.py#LitellmModel._calculate_cost:raise RuntimeError(msg) from e`, `error:src/minisweagent/models/litellm_model.py#LitellmModel._calculate_cost:raise ValueError(f"Cost must be > 0.0, got {cost}")`, `error:src/minisweagent/models/litellm_model.py#LitellmModel._query:raise e`, `error:src/minisweagent/models/litellm_model.py#LitellmModel.context_window:raise ValueError("Please set `model.context_window`.") from `, `error:src/minisweagent/models/litellm_model.py#LitellmModel.query:raise`, `error:src/minisweagent/models/litellm_response_model.py#LitellmResponseModel._query:raise e`, `error:src/minisweagent/models/litellm_response_model.py#LitellmResponseModel.query:raise`, `error:src/minisweagent/models/litellm_textbased_model.py#LitellmTextbasedModel._query:raise e`, `error:src/minisweagent/models/openrouter_model.py#OpenRouterModel._calculate_cost:raise RuntimeError( f"No valid cost information available fr`, `error:src/minisweagent/models/openrouter_model.py#OpenRouterModel._query:raise OpenRouterAPIError(f"HTTP {response.status_code}: {res` and 33 more, listed in rust/obligations-decisions.toml
Decision: waived, because provider request, auth, rate-limit, cost, context-window and cache-control errors are handled by the sextant sidecar (ADR-004); SextantModel error handling is covered by wiremock tests
Consequences: `app lift` no longer stops on them, and nothing proves the lifted program reproduces them; delete the entry from the decisions file to make them block again, which a change in the code of the function one names does too, for that one

## ADR-014: Waive 3 obligations
Status: accepted (2026-12-24)
Context: no recorded case exercises 3 obligations: `env:MSWEA_BUBBLEWRAP_EXECUTABLE`, `env:MSWEA_DOCKER_EXECUTABLE`, `env:MSWEA_SINGULARITY_EXECUTABLE`
Decision: waived, because read when those environments are constructed; the recorded suite runs the local environment and the adapter tests cover their argv construction
Consequences: `app lift` no longer stops on them, and nothing proves the lifted program reproduces them; delete the entry from the decisions file to make them block again, which a change in the code of the function one names does too, for that one

## ADR-015: Waive 1 obligation
Status: accepted (2026-12-24)
Context: no recorded case exercises 1 obligation: `env:MSWEA_INSPECTOR_STYLE_PATH`
Decision: waived, because Textual CSS stylesheet path; the ratatui inspector has no stylesheet (ADR-006)
Consequences: `app lift` no longer stops on it, and nothing proves the lifted program reproduces it; delete the entry from the decisions file to make it block again, which a change in the code of the function it names does too

## ADR-016: Waive 1 obligation
Status: accepted (2026-12-24)
Context: no recorded case exercises 1 obligation: `env:MSWEA_COST_TRACKING`
Decision: waived, because selects provider cost error handling; recorded runs use the deterministic model, and SextantModel pricing is covered by wiremock tests
Consequences: `app lift` no longer stops on it, and nothing proves the lifted program reproduces it; delete the entry from the decisions file to make it block again, which a change in the code of the function it names does too

## ADR-017: Waive 3 obligations
Status: accepted (2026-12-24)
Context: no recorded case exercises 3 obligations: `env:TEMP`, `env:TMP`, `env:TMPDIR`
Decision: waived, because temporary directory variables read by Python's tempfile; the Rust runtime creates no temporary files
Consequences: `app lift` no longer stops on them, and nothing proves the lifted program reproduces them; delete the entry from the decisions file to make them block again, which a change in the code of the function one names does too, for that one

## ADR-018: Waive 5 obligations
Status: accepted (2026-12-24)
Context: no recorded case exercises 5 obligations: `error:src/minisweagent/models/utils/actions_text.py#parse_regex_actions:raise FormatError( { "role": "user", "content": Template(for`, `error:src/minisweagent/models/utils/actions_toolcall.py#parse_toolcall_actions:raise FormatError( { "role": "user", "content": Template(for`, `error:src/minisweagent/models/utils/actions_toolcall.py#parse_toolcall_actions:raise FormatError( { "role": "user", "content": Template(for~2`, `error:src/minisweagent/models/utils/actions_toolcall_response.py#parse_toolcall_actions_response:raise FormatError(_format_error_message(error_text))`, `error:src/minisweagent/models/utils/actions_toolcall_response.py#parse_toolcall_actions_response:raise FormatError(_format_error_message(error_text))~2`
Decision: waived, because tool-call and text action parsing FormatError paths are covered by Rust model and agent unit tests; recorded runs use the deterministic model
Consequences: `app lift` no longer stops on them, and nothing proves the lifted program reproduces them; delete the entry from the decisions file to make them block again, which a change in the code of the function one names does too, for that one

## ADR-019: Waive 8 obligations
Status: accepted (2026-12-24)
Context: no recorded case exercises 8 obligations: `error:src/minisweagent/environments/docker.py#DockerEnvironment._check_finished:raise Submitted( { "role": "exit", "content": submission, "e`, `error:src/minisweagent/environments/extra/bubblewrap.py#BubblewrapEnvironment._check_finished:raise Submitted( { "role": "exit", "content": submission, "e`, `error:src/minisweagent/environments/extra/contree.py#ContreeEnvironment._check_finished:raise Submitted( { "role": "exit", "content": submission, "e`, `error:src/minisweagent/environments/extra/swerex_docker.py#SwerexDockerEnvironment._check_finished:raise Submitted( { "role": "exit", "content": submission, "e`, `error:src/minisweagent/environments/extra/swerex_modal.py#SwerexModalEnvironment._check_finished:raise Submitted( { "role": "exit", "content": submission, "e`, `error:src/minisweagent/environments/local.py#_run:raise subprocess.TimeoutExpired(command, timeout, output=std`, `error:src/minisweagent/environments/singularity.py#SingularityEnvironment._build_sandbox:raise`, `error:src/minisweagent/environments/singularity.py#SingularityEnvironment._check_finished:raise Submitted( { "role": "exit", "content": submission, "e`
Decision: waived, because submit-marker control flow and command timeouts for container, remote and local environments are covered by Rust adapter and local-environment tests; the recorded submit case runs the local environment
Consequences: `app lift` no longer stops on them, and nothing proves the lifted program reproduces them; delete the entry from the decisions file to make them block again, which a change in the code of the function one names does too, for that one

## ADR-020: Waive 7 obligations
Status: accepted (2026-12-24)
Context: no recorded case exercises 7 obligations: `error:src/minisweagent/agents/default.py#DefaultAgent.query:raise LimitsExceeded( { "role": "exit", "content": "LimitsEx`, `error:src/minisweagent/agents/default.py#DefaultAgent.query:raise TimeExceeded( { "role": "exit", "content": "TimeExceed`, `error:src/minisweagent/agents/default.py#DefaultAgent.run:raise`, `error:src/minisweagent/agents/interactive.py#InteractiveAgent._check_for_new_task_or_submit:raise e`, `error:src/minisweagent/agents/interactive.py#InteractiveAgent._interrupt:raise UserInterruption({"role": "user", "content": content, `, `error:src/minisweagent/agents/interactive.py#InteractiveAgent.query:raise`, `error:src/minisweagent/agents/interactive.py#InteractiveAgent.query:raise~2`
Decision: waived, because agent control-flow raises (limits, time, interrupts and re-raises) are covered by Rust agent unit tests
Consequences: `app lift` no longer stops on them, and nothing proves the lifted program reproduces them; delete the entry from the decisions file to make them block again, which a change in the code of the function one names does too, for that one

## ADR-021: Waive 1 obligation
Status: accepted (2026-12-24)
Context: no recorded case exercises 1 obligation: `error:src/minisweagent/run/benchmarks/programbench.py#copy_submission:raise RuntimeError("copy_submission requires a Docker enviro`
Decision: waived, because covered by the Rust programbench copy_submission test with a fake docker executable
Consequences: `app lift` no longer stops on it, and nothing proves the lifted program reproduces it; delete the entry from the decisions file to make it block again, which a change in the code of the function it names does too

## ADR-022: Waive 1 obligation
Status: accepted (2026-12-24)
Context: no recorded case exercises 1 obligation: `error:src/minisweagent/run/benchmarks/swebench.py#get_sb_environment:raise RuntimeError(f"Error executing startup command: {out}"`
Decision: waived, because startup-command failure needs a live environment; the Rust helper that renders the startup command is covered by tests
Consequences: `app lift` no longer stops on it, and nothing proves the lifted program reproduces it; delete the entry from the decisions file to make it block again, which a change in the code of the function it names does too

## ADR-023: Waive 1 obligation
Status: accepted (2026-12-24)
Context: no recorded case exercises 1 obligation: `error:src/minisweagent/run/utilities/inspector.py#TrajectoryInspector._load_current_trajectory:raise ValueError("Unrecognized trajectory format")`
Decision: waived, because raised inside the Textual TUI; the Rust loader returns the same unrecognized-format error and is covered by loader tests
Consequences: `app lift` no longer stops on it, and nothing proves the lifted program reproduces it; delete the entry from the decisions file to make it block again, which a change in the code of the function it names does too

## ADR-024: Attest 6 families: export, command, flag, route, env, error-path
Status: accepted (2026-12-24)
Context: the ledger cannot prove these families complete (`export`: partial, 397 listed, 5 not listed; `command`: partial, 4 listed, 20 not listed; `flag`: partial, 51 listed, 20 not listed; `route`: unknown, 0 listed, 19 not listed; `env`: partial, 23 listed, 29 not listed; `error-path`: partial, 77 listed, 5 not listed)
Decision: attested by a person, because the unenumerated sites are dynamic importlib factories (agents/context/environments/models maps and mini_extra subcommands), third-party packages that declare no CLI surface of this app (platformdirs, prompt_toolkit, litellm, portkey_ai, contree_sdk, swerex, datasets, programbench, textual), os.environ reads in the local environment and the dotenv/sys.argv paths; the CLI surface is enumerated by the recorded help/usage outputs and the entry points, there are no HTTP routes, and exports are waived under ADR-009
Consequences: `app lift` accepts the families as they are listed today; the attestation stops holding as soon as the ledger of any of them changes, and a new one is then needed

## ADR-025: 失败用例 stderr 仅校验存在
Status: accepted (2026-12-24)
Context: 原始 Python CLI 失败时输出 Rich 格式 traceback（含源码行号与按终端宽度换行），Rust 端口输出简洁错误文本；录制配置 `stderr: status-only` 让 `app replay` 对非零退出用例的 stderr 只检查非空。
Decision: 成功用例的 stdout、help 文本与写入文件逐字兼容；非零退出用例校验退出码与非空 stderr，不逐字匹配 Python traceback。trycmd 无法表达 status-only，lift 生成的 `rust/app/tests/app_cases.rs` 跳过这些用例，`app replay` 仍覆盖它们。
Consequences: 失败用例的错误文本措辞不受逐字约束；如需逐字兼容，需重新录制并在 Rust 端复刻 traceback 文本。

## ADR-026: 本地环境用 sh -c 执行命令
Status: accepted (2026-12-24)
Context: `LocalEnvironment` 的职责就是用 `sh -c` 执行 agent 产生的 shell 命令（原实现 `subprocess.run(..., shell=True)`）；lift 的进程扫描把字面量 `sh` 视为原程序的解释器。
Decision: Rust 端口保留 `Command::new("sh")` 执行命令；本地 rust-anything 6.3.0 打了补丁，shell 只有在录制命令本身以 shell 启动时才算失败，否则列为警告（“需要安装 sh”）。
Consequences: `app lift` 的 `no original` 清单保留两条 `sh` 警告；运行环境需有 POSIX shell，与原实现一致。

## ADR-027: 内置配置随 crate 打包
Status: accepted (2026-12-24)
Context: 原实现运行时读取仓库 `src/minisweagent/config/*.yaml`；lift 后的 `rust/app` 不能读取 Python 源码树。
Decision: 把内置 YAML 配置复制到 `rust/minisweagent-rs/assets/config/`，用 `include_str!` 编译进库；仓库根 `src/minisweagent/config/` 保留为差分参考。
Consequences: 修改内置配置需同步 `rust/minisweagent-rs/assets/config/`；`rust-anything app lift` 的 assets 检查通过。

## ADR-028: 直连 OpenAI/Anthropic 协议
Status: accepted (2026-12-24)
Context: 原版通过 litellm 直接调用 provider；Rust 端口此前把所有非 deterministic 模型交给 sextant，使 sextant 成为硬依赖。agent 本质上是 LLM 客户端，应支持直接调用 OpenAI 兼容或 Anthropic 协议；sextant 作为默认路由但不是必须。
Decision: 新增 `ProviderModel`（`model/provider.rs`），实现 OpenAI Chat Completions 与 Anthropic Messages 两种直连协议。通过 `model_class`（`openai`/`openai_compatible`/`openai_chat`/`anthropic`/`anthropic_messages`）、`model.protocol` 或 `model_kwargs.custom_llm_provider` 显式启用；未启用时继续走 `SextantModel`，保持默认兼容。支持 `model.api_key`/环境变量、`model.base_url`、`model.pricing`/`model.cost_per_call` 或 `cost_tracking: ignore_errors`。
Consequences: 默认行为和已有录制用例不变；直连模式不依赖 sextant，但只覆盖 OpenAI Chat 与 Anthropic Messages 两种协议；未配置价格时默认仍要求显式忽略成本，与原版未注册模型的行为一致。

## ADR-029: 统一思考级别配置
Status: accepted (2026-12-24)
Context: 原版通过 `model_kwargs` 透传 reasoning_effort/thinking，Rust 端口之前没有一等配置；sextant 支持 off/minimal/low/medium/high/xhigh/max 档位，但 Chat/Responses 入站只识别 low/medium/high。
Decision: 新增 `model.thinking_level` 与 CLI `--thinking-level`（mini/hello-world/benchmarks），映射到 sextant 的 `reasoning_effort`/`reasoning.effort`、直连 OpenAI 的 `reasoning_effort`、直连 Anthropic 的 adaptive thinking（`thinking: {type:"adaptive"}` + `output_config.effort`）；`model_kwargs` 中的原始字段仍可覆盖自动映射。直连 Anthropic 在 `off` 时显式发送 `{"type":"disabled"}`，并回传历史 thinking 块。
Consequences: 不配置时行为不变；`xhigh`/`max` 在 OpenAI/sextant 3 桶协议下折叠为 `high`；用户显式传入的原始参数优先。

## ADR-030: 直连 Anthropic 默认 adaptive thinking
Status: accepted (2026-12-24)
Context: 直连 Anthropic 原先按档位下发 `budget_tokens`，实际使用中 budget 触发大量约束与上游拒绝；sextant 已将 Anthropic 出站默认从 manual budget 切换为 adaptive（`thinking:{type:"adaptive"}` + `output_config.effort`）。
Decision: 直连 Anthropic 对齐 sextant，默认使用 adaptive thinking，`anthropic_effort` 按 minimal/low→low、medium、high、xhigh、max 直通；不再计算或下发 `budget_tokens`；`off` 显式发送 `{"type":"disabled"}`。需要旧 manual 形态时通过 `model_kwargs.thinking` / `output_config` 覆盖。
Consequences: 现行 Anthropic 4.7+ 与兼容网关可直接工作；只接受 `enabled + budget_tokens` 的老上游需显式用 `model_kwargs` 覆盖；`max_tokens` 保持默认 4096 或由 `model_kwargs.max_tokens` 指定。

## ADR-031: 拆分为 core runtime + compat 外壳
Status: accepted (2026-12-24)
Context: 当前 Rust 端口是面向 SWE-bench 的单 bash 工具 agent，CLI、Python 兼容配置/轨迹与核心循环耦合，不适合作为可复用 agent runtime；核心循环仅约 1.2k 行，适合抽取。
Decision: 按 `docs/superpowers/specs/2026-12-24-agent-runtime-design.md` 分阶段拆为 `minisweagent-core`、`minisweagent-providers`、`minisweagent-envs`、`minisweagent-compat` 与 `minisweagent-rs` facade；core 引入 Tool/ToolRegistry、Model、Environment、ContextPolicy、AgentEvent、RunLimits、CancelToken；第一阶段保留 shell Environment 与现有 CLI/trajectory 兼容层，非流式与顺序工具执行不变。
Consequences: 现有 83 测试与 39 录制用例必须持续通过；`minisweagent-rs` 保留 facade 兼容旧 import；重依赖通过 feature flag 隔离，core 不含 clap/ratatui/parquet/reqwest/libc；流式、并行工具、session/MCP 等留待后续设计。

## ADR-032: 最小运行时能力：流式、并行工具、会话恢复
Status: accepted (2026-12-25)
Context: 用户要求保留 CLI/TUI，并实现流式 token 输出、并行工具执行、断点恢复/会话持久化，作为可验证、可测试的最小 agent runtime。
Decision: 在现有 `minisweagent-rs` 内增加 `Model::query_stream`、`StreamSink`、`agent.stream`/`--stream`、`agent.parallel_tool_calls`/`--parallel-tools`、`SessionState` 与 `agent.session_path`/`--session`/`--resume`。流式覆盖 sextant Chat/Responses、直连 OpenAI Chat、Anthropic Messages；并行默认关闭，结果按工具顺序回写；checkpoint 在模型响应和工具边界原子保存，恢复时先完成 pending tools。CLI、inspector TUI、benchmark 与 Python 兼容 trajectory 保留。
Consequences: 默认行为不变；新增能力均有集成测试。session 是 at-least-once 语义：工具执行中崩溃可能重跑该工具；真实模型无内部状态，deterministic 模型需从剩余输出开始恢复。

## ADR-033: 与 sextant 共享 llm-stream
Status: accepted (2026-12-25)
Context: mini-SWE-agent 与 sextant 都需要 SSE 解析和 OpenAI/Anthropic/Responses 增量响应组装；重复实现会反复踩 UTF-8 跨 chunk、多行 data、工具参数分片、usage 尾帧等相同问题。
Decision: 抽取独立公共 crate `llm-stream`（https://github.com/FnSGit/llm-stream，tag `v0.1.0`），包含 `SseParser`、`SseEvent`、`TokenSink` 与三个协议 accumulator；sextant 与 mini-SWE-agent 均通过 git tag 依赖。sextant 的 `convert::SseEvent` 与 `proxy::streaming::SseParser` 改为重导出，错误通过 `From<StreamError>` 映射到 `AppError::Streaming`。
Consequences: SSE 底层修复只需在 `llm-stream` 发版并升级 tag；core 不依赖 sextant server/db/web；公共 crate 保持无 HTTP/异步运行时依赖。

## ADR-034: core/providers/envs/compat/facade 分层
Status: accepted (2026-12-25)
Context: 现有 `minisweagent-rs` 同时包含 agent loop、provider、environment、CLI、benchmark、inspector 与 Python 兼容格式，外部项目无法只依赖最小 runtime。
Decision: 新建 `minisweagent-core`（Tool/Model/Environment/ContextPolicy/AgentRuntime/Event/RunLimits/CancelToken）、`minisweagent-providers`、`minisweagent-envs`、`minisweagent-compat`；`minisweagent-rs` 保留为 facade。core 不依赖 reqwest/clap/ratatui/parquet/libc；providers/envs 按 provider/environment feature 门控；compat 的 `cli` feature 控制 CLI、benchmark、inspector 及其重依赖，默认保持完整能力。
Consequences: 外部项目可只依赖 core；现有 import 与 CLI 行为不变。compat 当前用单一 `cli` umbrella feature，因为 CLI、benchmark、inspector 互相引用；后续如需独立门控须先拆开这些内部耦合。provider 的 legacy trajectory helpers 暂留 providers，避免 provider→compat 循环依赖。

## ADR-035: 保留 legacy DefaultAgent 循环作为兼容边界
Status: accepted (2026-12-25)
Context: 初次抽取把 `DefaultAgent` 改为 core runtime 的包装，破坏了公开 `model/env/context` 字段、非 `'static` 泛型与构造后配置修改语义；交互确认也只检查 legacy `actions`，混合工具调用可能绕过确认。
Decision: 恢复 `minisweagent-compat` 中的 legacy `DefaultAgent` 循环与公开 API；core `AgentRuntime` 作为独立通用 runtime 供新项目使用。compat 的 `ContextManager` 委托 core 内置 `FullContext`/`TruncateContext`/`CompactContext`。provider 的 canonical `extra.tool_calls` 在 Python trajectory 输出中剥离，但 session checkpoint 保留；legacy model adapter 负责 actions→tool_calls 规范化与 format_message 转发。
Consequences: CLI、交互确认、公开字段和配置语义保持兼容；core 与 legacy loop 存在有意重复，作为兼容边界保留。新增工具/策略优先基于 core，不以修改 legacy loop 为前置。
