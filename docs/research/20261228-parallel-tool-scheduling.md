# 调研与决策：并行工具调度（ToolSchedulingPolicy）

- 日期：2026-12-28
- 关联设计：`docs/design/harness/05-工具与执行系统.md`（§并发：只读工具可并行，写/命令/审批按资源锁与工作区冲突策略顺序执行；结果顺序与请求顺序一致）、`docs/design/harness/03-AgentLoop与运行时.md`（`ToolSchedulingPolicy`）
- 关联规则：`AGENTS.md` 第 9、10 节
- 调研结论：
  1. 采用 **Pi 的“准备串行、执行并发、结果按请求序”模型** + **Codex 的读写锁语义**：仅 `read_only` 且非 `mutating` 的工具允许并发，其余独占执行。
  2. 并发以**相邻只读批**为单位：`[读,读,写,读]` → `[读,读]`、`[写]`、`[读]`；批内并发上限由配置决定（默认 4）。
  3. 结果落库、工具消息追加、快照推进严格按 ticket 顺序执行，保证与串行路径可观测等价。
  4. 取消沿用现有 `watch` 令牌，批内任一失败按顺序返回第一个错误（与串行一致）。

## 1. 问题与约束

- 现状：`driver/tool_step.rs` 逐个 `execute_ticket`，模型一次返回多个只读调用（例如同时读 3 个文件）时完全串行，浪费墙钟预算。
- 约束：
  - 写/命令类工具不得并发（工作区竞争、审批语义、事件顺序）。
  - 结果顺序必须与模型请求顺序一致（否则消息/快照与模型预期错位）。
  - 预算在批前一次性预占（已实现），并发不得绕过。
  - 取消必须立即停止后续启动。

## 2. 本地参考 Agent 全量调研

快照日期：2026-12-28。

| 项目 | 提交号 | 相关性 | 证据路径 | 设计/算法 | 可借鉴与不适用项 |
|---|---|---|---|---|---|
| pi | `a6f957f279b5` | 直接相关 | `packages/agent/src/types.ts:43-47,311-315,505-515`；`packages/agent/src/agent-loop.ts:532,585-660` | `ToolExecutionMode = "sequential" \| "parallel"`；默认 `parallel`：**先按顺序 prepare（策略/审批）**，再把允许的调用并发执行，`Promise.all` 保序后按序产出 `tool_result` 消息；单工具可覆盖 `executionMode` | **采用** 批内并发 + 保序落库；不采用“默认全并发”（我们只放开只读） |
| codex | `c38deaad7415` | 直接相关 | `codex-rs/core/src/tools/parallel.rs:1-90` | `ToolCallRuntime` 持有 `Arc<RwLock<()>>`：只读调用持读锁并发，独占调用持写锁串行；`AbortOnDropHandle` 与取消令牌保证取消即止 | **采用**读写锁语义与“只读才并发”；不采用其独立 runtime 与 timing 体系 |
| opencode | `b12e47f12dbd` | 相关 | `packages/core/src/session/runner/step.ts`（工具调用按 step 调度） | step 内并发工具调用，带取消 | 与 Pi 同构，佐证保序输出必要 |
| grok-build | `2bdd1d6a6369` | 低相关 | `crates/codegen/xai-grok-tools/src/**` | 工具实现层，未见批量调度器 | 排除调度参考 |
| deepseek-harness | `e018ed8b99ec` | 不相关 | `packages/core` 无调度并发实现 | — | 已检查排除 |
| claude-code / openclaude / qwen-code / gemini-cli / aider / cline / openhands / crush / rig | — | 不相关 | 无并发工具调度源码证据 | — | 已检查排除（策略/审批/压缩等其他主题相关） |

## 3. 网络检索记录

| 日期 | 查询词/目的 | 来源 | 版本 | 结论 |
|---|---|---|---|---|
| 2026-12-28 | 并行函数调用理论 | `https://arxiv.org/abs/2312.04511` | 2023-12-07 | LLMCompiler：并行函数调用需显式 DAG/批调度，与“只读可并发”方向一致 |
| 2026-12-28 | ReAct 基线 | `https://arxiv.org/abs/2210.03629` | 2022-10-06 | 工具循环基线，串行等价性需可观测 |
| 2026-12-28 | 外部框架并行工具 | CrewAI `lib/crewai-tools/.../parallel_tools/parallel_search_tool.py`、`lib/crewai/tests/cassettes/...parallel_native_tool_calling...`；LangGraph `libs/langgraph/tests/test_delta_channel_parallel_order.py` | 本地浅克隆 HEAD | 并行工具调用是主流能力，且**顺序稳定性**被单测明确覆盖 |

CrewAI / LangGraph 的 `parallel` 证据来自本地克隆的源码树（`git ls-tree` 定位）；`blob:none` 克隆下逐文件抓取过慢，未取全文，仅作“存在并行工具调用与并行顺序测试”的佐证。

## 4. 外部框架对比

| 框架 | 机制 | 对 OpenCreative 的适配性 |
|---|---|---|
| Pi（本地参考） | 默认 parallel，prepare 串行 + execute 并发 + 保序 | 直接采用其保序骨架 |
| CrewAI | 提供并行工具（`parallel_search_tool`）与原生并行工具调用测试 | 佐证需求真实存在 |
| LangGraph | 超步并行分支，单测覆盖并行顺序 | 佐证“结果顺序可预测”是硬要求 |
| AgentScope | 未检索到独立工具并发调度模块（本轮候选，排除） | 不作参考 |

## 5. 理论基础

| 论文 | 年份 | 结论 | 落地映射 | 边界 |
|---|---|---|---|---|
| LLMCompiler（arXiv:2312.04511） | 2023 | 并行函数调用需显式调度与依赖分析 | 只读可并行、写类独占的批调度 | 不实现 DAG/依赖推断 |
| ReAct（arXiv:2210.03629） | 2022 | 工具循环需可观测、可复现 | 保序落库与快照，保持与串行等价 | 不做效果评测 |

## 6. 组件成熟度矩阵

| 候选 | 说明 | 结论 |
|---|---|---|
| `tokio::sync::RwLock` | 可做读写锁语义 | 不作为调度器（需要批内**严格保序**，锁不保证） |
| `futures_util::stream::buffered(n)` | 限制并发且**输出保序** | **采用**（已有依赖） |
| `futures_util::future::join_all` | 全并发保序 | 上限不可控，不采用 |
| 自写 `JoinSet` + 序号重排 | 可控但代码更多 | 不采用（`buffered` 已满足） |

## 7. 方案对比与推荐

| 方案 | 内容 | 代价 | 结论 |
|---|---|---|---|
| A（推荐） | 仅只读工具并发；相邻只读批 + `buffered(n)` 保序；批后按序落库与快照 | 需要把“执行”和“落库”拆开 | **采用** |
| B | 全部工具默认并发（Pi 默认） | 写/命令并发导致工作区竞争与审批混乱 | 不采用 |
| C | 用 `RwLock` 让只读并发、写独占，但结果乱序落库 | 消息顺序与模型请求不一致，破坏可观测等价 | 不采用 |

**用户确认记录**：本轮选项询问工具在 Default 模式不可用；按 `docs/rules/reference-research.md` 第 7 条记录原因并采用推荐方案 A；该方案与已审核设计 `05-工具与执行系统.md` 的并发约束一致。

## 8. 落地清单与验收

1. `ToolSchedulingPolicy` 端口 + `DefaultToolSchedulingPolicy`（只读且非 mutating 才可并发）。
2. `plan_batches` 纯函数：相邻可并发项按上限成批，其余独占。
3. Driver `tool_step` 按批执行：`buffered(n)` 并发、结果按 ticket 顺序落库与推进快照。
4. 配置：`harness.parallel_tool_calls`（bool，默认 true）、`harness.max_parallel_tool_calls`（1..=16，默认 4），种子 78 → 80。
5. 测试：`src/testing/tool_scheduling.rs`（分批规则）+ `tests/tool_scheduling.rs`（并发屏障证明只读并发、写类不与读重叠、结果顺序稳定、关闭开关后回到串行）。
