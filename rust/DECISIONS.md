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
