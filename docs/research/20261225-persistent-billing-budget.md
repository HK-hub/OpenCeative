# 调研与决策：持久化模型账单与预算硬限制

- 日期：2026-12-25
- 关联方案：`docs/design/harness/03-AgentLoop与运行时.md`、`docs/design/harness/04-Provider与模型系统.md`、`docs/design/harness/14-配置中心与执行环境.md`
- 关联规则：`AGENTS.md` 第 6、7、9、10、15 节
- 结论：新增 SQLite `model_calls` 账单表及完整 DDD（entity/mapper/repository），`CostLedger` 改为异步端口并新增基于 `ModelCallRepository` 的持久化实现；新增 `BudgetManager` 端口与内存实现，在模型调用前/后、工具批执行前、墙钟等待点执行硬限制，超限显式失败并写入稳定错误码与快照。五类新预算进入配置中心单一 baseline 种子。

## 1. 问题与约束

1. 现有成本只存在进程内 `InMemoryCostLedger`，重启丢失，无法按会话/项目/时间/模型查询。
2. 现有预算只有 `agent.max_model_calls`，缺少工具调用、token、输出 token、成本与墙钟限制；超限必须 fail-closed，不能静默继续。
3. 成本分为 Provider 报告 usage 与目录估算价格；不能把估算值伪装成权威账单，明细与汇总必须保留 `cost_source`。
4. 金额统一使用 `micro-USD` 整数，禁止浮点累计；仓储汇总使用饱和加法。
5. 所有 SQL 访问必须遵守 DDD：领域仓储端口、SeaORM entity/mapper/repository、单一 baseline；禁止仓储外 SQL。
6. 配置化：所有阈值进入 `config_definitions` 种子、`RuntimeConfig`、`AgentSettings`/`HarnessSettings` 校验，并可由 CLI/GUI/SDK 覆盖。
7. 不保留旧 `CostLedger` 同步签名或旧快照格式。落盘快照版本提升，旧版本明确拒绝。

## 2. 全量参考项目调研

调研快照（2026-12-25）：

| 项目 | 提交号 |
|---|---|
| aider | `5dc9490bb3` |
| claude-code | `ff48a07d37` |
| cline | `9989d14323` |
| codex | `c38deaad74` |
| crush | `815e0190c7` |
| deepseek-harness | `e018ed8b99` |
| gemini-cli | `65067659da` |
| goose | `bdaead1654` |
| openclaude | `02223d95c6` |
| opencode | `b12e47f12d` |
| openhands | `d013c64a6b` |
| pi | `a6f957f279` |
| qwen-code | `b41dd7011d` |
| rig | `96958b725c` |

### 2.1 源码级对比

| 项目 | 证据路径 | 账单/成本设计 | 预算/限制设计 | 持久化与测试 | 借鉴与不采用 |
|---|---|---|---|---|---|
| **openclaude** | `references/openclaude/src/services/usage/types.ts`、`services/usage/ledger.ts`、`utils/modelCost.ts`、`QueryEngine.ts`、`services/goal/controller.ts` | 每次计费请求写一条 usage 事件，字段含 session/project/model/route/input/output/cache/webSearch；日文件事件 + 月 rollup；未知模型标记，不借默认价 | `maxBudgetUsd` 在查询循环与 goal evaluator 前检查；超限返回 `error_max_budget_usd`；有 `maxTurns` | TypeScript；ledger 测试、预算与 goal 测试、重启/追加/去重语义 | **采用**按请求明细、session/project/model 维度、未知定价显式标记、超限稳定错误；不采用 JSONL 日文件方案，改用 SQLite + SeaORM |
| **crush** | `references/crush/internal/db/stats.sql.go`、`messages`/`sessions` schema 查询 | sessions 原子累计 `cost`，按天/模型/项目汇总；SQL 聚合 | 未见 per-run 成本硬限制 | Go；SQL 查询与统计测试 | **采用**按天/模型聚合与原子累计语义；不直接复制其 session 表冗余列 |
| **rig** | `references/rig/xtask/src/cassette/spend.rs`、`plugins/rig-basics/src/budget.rs` | cassette 花费预算与超预算检查；cost/token 状态展示 | 预算状态机可展示 spent/limit | Rust；budget/spend 测试 | **采用**预算状态显式可查询与可测试；不照搬其插件 UI 预算模型 |
| **codex** | `references/codex/codex-rs/protocol/src/response_usage.rs`、`codex-rs/protocol/src/models.rs` | 结构化 usage 记录 input/output/reasoning token，随响应携带 | 有 turn/step 控制与超时，未发现统一成本硬限制 | Rust；SSE usage 测试 | **采用**usage 归一化与 reasoning token 概念；成本硬限制为本项目补齐 |
| **opencode** | `references/opencode/specs/v2/session.md`、`packages/core/src/config/plugin/provider.ts` | 成本以整数最小货币单位存储；provider/model pricing 带 tier/cache | step allowance 重置与 retry budget；durable output 后重试不重复消耗 allowance | TypeScript；session/retry 测试 | **采用**整数货币、step allowance 与重试不重复扣预算；不采用其 session 事件重放结构 |
| **pi** | `references/pi/packages/ai/src/models.ts`、`telemetry.ts`、`utils/retry.ts` | `calculateCost` 计算 input/output/cache read/write；usage cost 标明 provider-reported 或 catalog；遥测累计 cost | retry 将 quota/budget 错误视为不可重试 | TypeScript；cost、telemetry 与 retry 测试 | **采用**成本来源标记、预算耗尽不重试、cost counter；不采用浮点累计 |
| **goose** | `references/goose/crates/oi-kit-agent/README.md`、`tests/max_turns.rs`、`oi-kit-provider-types/src/conversation/token_usage.rs` | usage 含成本来源/请求 ID；未知价格可缺失 | `MaxTurnsOperation` 按持久化历史计算自 kickoff 的连续助手块，新用户输入重置 | Rust；max_turns 单测 | **采用**“预算按 run/turn 重置”与持久化历史计算思想；本项目采用显式 `BudgetManager` 计数 |
| **openhands** | `references/openhands/__tests__/utils/automation-run-budget.test.ts`、`conversation-limits-settings.test.tsx` | 前端展示 cost 与 max budget | `max_budget_per_task` / `max_budget_per_run`，输入解析与展示校验 | TypeScript；budget 表单/指标测试 | **采用**预算作为 UI 可见设置与运行上限；不采用前端本地状态作为真相源 |
| **deepseek-harness** | `references/deepseek-harness/packages/llm/token-meter/src/usage-projection.ts`、`packages/boot/remote-config/src/controller.ts` | 按 message/retry 归属 token usage | retry 事件计入 usage；配置驱动 | TypeScript；usage projection 测试 | **采用**重试/调用归属计量与配置驱动；不采用其事件投影实现 |
| **cline** | `references/cline/sdk/packages/llms/src/providers/vendors/types.ts`、`apps/cli/src/utils/usage-cost-display.ts` | usage 含 reasoning token 与 pricing 元数据；成本展示策略解耦 | 未见 per-run 硬限制核心 | TypeScript | 仅作成本展示元数据参考 |
| **claude-code** | `references/claude-code/mods/types/claude-code.d.ts` | 类型声明含 usage/cost/rateLimits，明确估算与权威账单区分 | 无公开实现 | 仅类型声明 | 仅作语义校验，不作实现证据 |
| **aider** | `references/aider/aider` | 无持久化账单/预算核心组件 | 本地 CLI 直接调用模型 | Python | 排除核心实现借鉴 |
| **gemini-cli** | `references/gemini-cli/packages/core/src` | 无独立成本账本或预算管理器 | 工具层重试/超时 | TypeScript | 排除核心实现借鉴 |
| **qwen-code** | `references/qwen-code/packages/core/src` | 无统一持久化账单模型 | 有零散预算/限制常量 | TypeScript | 排除核心实现借鉴 |

### 2.2 横向结论

1. **明细与汇总分离**：OpenClaude 每次请求追加事件、Crush 原子累计、Pi 标成本来源，都表明应保存调用明细，再由仓储聚合；不能只存一个累计数字。
2. **估算不冒充账单**：`cost_source=catalog/unknown_model` 必须随明细落库并在汇总计数；未知模型成本为 0 但必须可观测。
3. **预算硬限制要前置且覆盖不可逆动作**：OpenClaude 在 evaluator/下一轮前检查，Goose 在工具与推理之间检查；本项目在模型调用前检查墙钟/已用上限、返回后立即记账并检查、工具批执行前一次性预占额度。
4. **超限必须显式失败**：OpenClaude 返回稳定 subtype；本项目映射为稳定 `failure_code` 与 `BudgetExceeded` 错误，不静默截断或继续。
5. **持久化需要恢复语义**：快照保存已用预算，崩溃恢复仍以安全终止为准；账单明细已在每次模型调用后落库，重启后仍可查询。

## 3. 候选组件/SDK 对比

| 能力 | 候选 | 维护/许可证 | 覆盖与适配 | 结论 |
|---|---|---|---|---|
| ORM/迁移 | 现有 `sea-orm 2.0.4` + `sqlx-sqlite` | 已采用、满足 DDD | entity/query builder/事务；项目规则禁止仓储外 SQL | **复用**；新增 `model_calls` entity/mapper/repository 与 baseline 表 |
| 金额计算 | 现有 `u64` micro-USD + `CatalogCostCalculator` | 无外部依赖 | 单次四舍五入、累计饱和加法，避免浮点漂移 | **保持**；移到领域模型供仓储聚合复用 |
| 测试数据库 | 现有 `SqliteDatabase::open_in_memory` / tempfile | 已采用 | 可验证建库、重启、汇总与旧版本拒绝 | **复用** |
| 预算调度 | 自研 `BudgetManager` port + 内存实现 | 领域规则 | 现有开源 crate（如 Tower 限流）只做请求速率，不覆盖 token/成本/工具/墙钟组合；预算语义是领域编排 | **领域实现**；只保留计数状态机，不重造限流/重试 |
| 持久化账本 | 基于 `ModelCallRepository` 的 `PersistentCostLedger` | 领域适配 | 复用 DDD 仓储，不直接依赖 SeaORM；`InMemoryCostLedger` 保留给测试 | **采用** |

## 4. 目标设计

### 4.1 数据库与 DDD

新增表 `model_calls`：

| 列 | 类型 | 说明 |
|---|---|---|
| `id` | TEXT PK | 模型调用标识（UUID） |
| `project_id` | TEXT NOT NULL | 所属项目 |
| `session_id` | TEXT NOT NULL FK → sessions | 所属会话 |
| `run_id` | TEXT NULL | Agent run；手动压缩可为空 |
| `turn_id` | TEXT NULL | turn；手动压缩可为空 |
| `kind` | TEXT NOT NULL | `conversation` / `compaction` |
| `provider` | TEXT NOT NULL | 协议/Provider 标识；未知为 `unknown` |
| `model` | TEXT NOT NULL | 模型标识 |
| `input_tokens` | INTEGER NOT NULL | 输入 token |
| `output_tokens` | INTEGER NOT NULL | 输出 token |
| `input_cost_micros` | INTEGER NOT NULL | 输入估算成本（micro-USD） |
| `output_cost_micros` | INTEGER NOT NULL | 输出估算成本（micro-USD） |
| `total_cost_micros` | INTEGER NOT NULL | 总估算成本（micro-USD） |
| `cost_source` | TEXT NOT NULL | `catalog` / `unknown_model` |
| `latency_ms` | INTEGER NOT NULL | 模型调用耗时 |
| `created_at_ms` | INTEGER NOT NULL | UTC Unix 毫秒 |

索引：`(session_id, created_at_ms)`、`(project_id, created_at_ms)`、`created_at_ms`。

DDD 组件：

- 领域：`ModelCallRecord`、`ModelCallKind`、`CostQuery`、`ModelCallRepository`。
- 实体：`entities/model_call.rs`；基线迁移：`migrations/baseline/billing.rs`。
- 映射：`mappers/model_call.rs`；仓储：`repositories/model_call.rs`。
- `Repositories.model_calls` 注入组合根。

### 4.2 成本端口

```rust
pub trait CostLedger: Send + Sync {
    fn record(&self, record: ModelCallRecord) -> CostFuture<'_, Result<(), CostError>>;
    fn summary(&self, query: CostQuery) -> CostFuture<'_, Result<CostSummary, CostError>>;
}
```

- `PersistentCostLedger` 包装 `Arc<dyn ModelCallRepository>`；`InMemoryCostLedger` 用于白盒测试。
- `CostRecorder::record(request: CostRecordRequest)` 计算 `CostEstimate`，组装 `ModelCallRecord`，写入账本并上报 `tokens.cost_micros`；返回估算结果供预算检查。
- `CoreService::cost_summary(query)` 异步查询持久化仓储，可按 session/project/model/time 过滤。
- 新增 `runtime.cost` RPC（可选参数过滤），把持久化汇总暴露给 CLI/GUI/SDK；`CostSummaryDto` 进入协议 schema。

### 4.3 预算端口与配置

```rust
pub trait BudgetManager: Send + Sync {
    fn begin_run(&self, run_id: &str, limits: BudgetLimits, now_ms: u64);
    fn check(&self, run_id: &str, kind: BudgetKind, now_ms: u64) -> Result<(), BudgetExceeded>;
    fn reserve_tool_calls(&self, run_id: &str, count: u32) -> Result<(), BudgetExceeded>;
    fn record_model_usage(&self, run_id: &str, usage: BudgetUsage) -> Result<(), BudgetExceeded>;
    fn snapshot(&self, run_id: &str, now_ms: u64) -> BudgetSnapshot;
    fn clear(&self, run_id: &str);
}
```

配置键（单一 baseline，新增 5 条）：

| key | 类型 | 默认值 | 约束 | 说明 |
|---|---|---|---|---|
| `agent.max_tool_calls` | integer | `64` | `1..=10000` | 单 run 工具调用总上限 |
| `agent.max_total_tokens` | integer | `1000000` | `1..=1000000000` | 单 run 输入+输出 token 总上限 |
| `agent.max_output_tokens` | integer | `200000` | `1..=1000000000`，且 ≤ `max_total_tokens` | 单 run 输出 token 上限 |
| `agent.max_cost_micros` | integer | `10000000` | `1..=1000000000000` | 单 run 估算成本上限（micro-USD，默认 $10） |
| `agent.max_wall_time_ms` | duration_ms | `600000` | `1..=86400000` | 单 run 墙钟时间上限 |

检查点与失败语义：

1. `run_turn` 开始注册预算与起点，结束清理。
2. 每次模型调用前检查墙钟；调用使用剩余墙钟作为 Tokio timeout，到期返回 `budget_wall_time_exhausted`。
3. 自动压缩摘要与普通模型响应完成后写入持久化账单；若 token/输出 token/成本任一超限，立即失败，不再发起工具或下一轮。
4. `tool_step` 在整批执行前 `reserve_tool_calls(tickets.len())`；超限时一批工具都不执行。
5. 每次工具执行后检查墙钟；超限立即终止。
6. `RunSnapshot`（版本 2）保存 `tool_calls/total_tokens/output_tokens/cost_micros`，便于恢复与审计。

### 4.4 稳定性与并发

- `BudgetManager` 以 `run_id` 分桶、单锁保护内部状态，不跨 `.await` 持锁；同 run 串行推进。
- 账单记录在模型响应完成后立即 await 落库；写入失败视为 `HarnessError::Store`，避免“已消费模型但账单丢失”。
- 自动压缩摘要成本也落库并计入当前 run 预算；手动压缩以 `run_id/turn_id=None` 记录。
- 所有合计使用 `saturating_add`，Token/成本/延迟字段以 `u64 -> i64` 安全转换并在 mapper 校验上限。

## 5. 测试与验收

1. 建库测试确认 `model_calls` 表、索引、外键与种子配置；旧多版本库继续拒绝。
2. 仓储契约：插入明细、按 session/project/time/model 汇总、按模型分组、未知模型计数、重启持久化。
3. 成本端口：`CostRecorder` 写持久化账本并上报遥测；未知模型仍写 `unknown_model`；每次模型步与压缩各写一行。
4. 预算单测：各维度边界、预留工具调用、墙钟到期、饱和与并发安全。
5. Driver/RPC 集成：超过工具/token/输出/成本/墙钟预算时 turn 失败并写稳定失败码/快照；超限后不再调用工具/Provider。
6. 配置测试：5 条新种子可查询、可覆盖、非法范围与跨字段约束拒绝。
7. 协议：`runtime.cost` DTO schema 与序列化测试通过；`PROTOCOL_VERSION` 已提升。

## 6. 不采纳项与后续

- 不引入独立 billing SDK 或 SQLite C 扩展；SeaORM 足够支撑本地单用户账单。
- 不保存 Provider 原始账单文本/发票；当前只记录 usage 与估算成本，真实账单对接留后续。
- 不实现跨进程共享预算或分布式配额；本地个人 Agent 以单 Core 进程为准。
- 不保留进程内 `CostSummary` 作为真相源；持久化仓储是唯一账单来源，内存账本仅测试替身。

## 7. 用户确认

用户 2026-12-25 指示继续完成 H2 剩余项并严格遵循研发规范；按上述推荐方案实施。
