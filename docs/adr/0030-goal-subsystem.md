# ADR-0030：会话目标（Goal）子系统与自动续跑

- 状态：已接受（2026-12-30，方案 A）
- 日期：2026-12-30
- 决策者：OpenCreative 团队
- 调研：`docs/research/20261230-goal-subsystem.md`
- 设计：`docs/design/harness/21-目标设定与自动续跑.md`

## 背景

1. 用户要求对齐 Claude Code、Codex、OpenCode 等主流 Agent 的 Goal 能力：目前 OpenCreative 没有会话级目标状态、目标工具、目标控制面 RPC、目标上下文注入与自动续跑，长任务只能由用户逐轮推动。
2. 调研结论：主流实现已收敛为“会话级单目标（objective + 状态机 + 预算）+ `get_goal/create_goal/update_goal` 工具 + turn 结束后自动续跑”；判定是否继续分为“模型报告 + 主机状态机/预算”（Codex/MiniMax Code/DeepSeek Harness/Grok Build）与“独立小模型 evaluator/judge”（Claude Code/OpenCode/OpenClaw）两类。
3. 本项目定位 Claude Code 级产品，且已具备统一 `ToolExecutor`、DDD 仓储、只追加事件、`ContextFragmentProvider`、Turn 生命周期与配置中心；需要在不引入额外模型调用、不破坏既有依赖方向与不变量前提下落地目标子系统。
4. 当前会话处于 Default 模式，`request_user_input` 不可用；按规则记录原因并采用推荐方案 A，保留 `GoalContinuationPolicy` 端口以便后续切换 LLM judge。

## 决策

1. **协议与值对象**：新增 `GoalStatus{active,paused,blocked,complete,budget_limited}`、`SessionGoal{goal_id,objective,status,turn_count,max_turns,token_budget,tokens_used,no_progress_turns,revision,last_reason,created_at_ms,updated_at_ms}`、`GoalGetParams/GoalSetParams/GoalControlParams/GoalResult`；新增 `EventKind::{GoalUpdated,GoalCleared}`、`capabilities::GOAL_MANAGE`、`methods::GOAL_{GET,SET,PAUSE,RESUME,CLEAR}`、`tools::{GET_GOAL,CREATE_GOAL,UPDATE_GOAL}`。`PROTOCOL_VERSION` 保持 `0.1.0`，重新生成协议 schema。
2. **持久化（DDD + SeaORM）**：单一基线新增 `session_goals` 表（`session_id` 主键、外键级联删除），新增实体 `entities/session_goal.rs`、Mapper `mappers/goal.rs`、端口 `GoalRepository` 与实现 `SqliteGoalRepository`；`put/update/clear` 在同一事务内写表并追加 `GoalUpdated`/`GoalCleared` 事件；`update` 以 `expected_revision` CAS 条件更新；配置种子新增 `migrations/seeds/goal.rs`。
3. **领域服务**：新增 `harness/goal/`（`constants/types/settings/error/ports/manager/{mod,commands,accounting}/policy/continuation/render`）。`GoalManager` 端口提供 `get/set_user_goal/create_agent_goal/update_from_agent/pause/resume/clear/record_turn`；`GoalContinuationPolicy` 端口默认实现 `ModelReportedContinuationPolicy`（`status==Active && auto_continue`）。
4. **工具语义**（对齐 Codex/MiniMax/Grok）：`create_goal` 仅无目标或已有 `complete` 目标时允许；`update_goal` 仅允许 `complete|blocked|paused`，`blocked` 需达到 `goal.blocked_after_turns` 轮次门槛并带非空 reason；`paused` 仅用户明确要求时使用；objective 上限 4000 字符（可配），`max_turns` 默认 50（范围 1..=200）。三个工具仅顶层会话可见/可用，子代理会话（`delegation_depth > 0`）隐藏并由工具拒绝；work/design 模式白名单加入；默认策略 Allow；`goal.enabled=false` 不注册。
5. **自动续跑**：Driver 拆分“单轮执行”与“目标续跑编排”：每轮结束用 `BudgetManager` 快照统计 token、按是否执行过非 `get_goal` 工具判定 progress；`record_turn` 递增轮次/token/无进展并自动迁移（取消/失败 → `paused`；token 耗尽 → `budget_limited`；轮次或无进展达阈值 → `paused`）；策略允许时在同一 `TurnGuard` 内以 `<goal_continuation>` 作为下一轮用户输入继续（独立 run/turn id 与事件），直到终止条件满足。续跑提示与 `<session_goal>` 上下文把 objective 作为不可信任务数据转义并声明不得覆盖更高优先级指令。
6. **RPC**：`goal.get`（读）；`goal.set/pause/resume/clear` 需 controller 校验并解析会话作用域 `GoalSettings`；`goal.set` 替换任意旧目标；`goal.resume` 开启新窗口（`turn_count=0`、`no_progress_turns=0`，从 `budget_limited` 恢复时重置 `tokens_used=0`）；RPC 不隐式启动 turn（客户端 `turn.start` 后由 driver 自动续跑）。
7. **配置**：新增 `goal.enabled=true`、`goal.auto_continue=true`、`goal.max_turns=50`、`goal.max_objective_chars=4000`、`goal.blocked_after_turns=3`、`goal.no_progress_turns=3`（种子 171 → 177），进入 RuntimeConfig/HarnessSettings/作用域 overlay/校验。
8. **复用与自研边界**：不新增任何第三方依赖；持久化/事件/配置/上下文/工具管线/预算全部复用现有端口与适配器；仅领域状态机、续跑策略与工具适配为自研业务编排（不复制任何参考项目源码）。

## 不变式与后果

- `PROTOCOL_VERSION` 保持 `0.1.0`；不保留旧目标字段/旧表/兼容别名；开发期单一基线，旧库不支持。
- 目标写操作与事件同事务；revision 每次变更递增；并发冲突显式失败，不静默覆盖。
- 取消或失败的 turn 会把 active 目标置为 `paused`，避免自动续跑在故障上自旋；`record_turn` 失败只告警并停止续跑，不破坏 turn 结果。
- 子代理/团队成员会话默认没有目标且不能调用目标工具；`GoalFragment` 对无目标会话不输出内容，不影响普通会话上下文与既有行为。
- 启动后既有的 `active` 目标保留（不自动在无用户 turn 时续跑）；下一次用户 turn 结束或显式 `goal.resume` 后继续。
- 配置种子 171 → 177；静态内置工具 52 → 55（`Tool` 实现 57 → 60，MCP 动态 5 不变）；`ToolContext`/`ToolExecutionRequest` 新增 `delegation_depth`。
- 已同步 `docs/design/harness/README.md`、`docs/adr/README.md`、调研记录、设计文档 21 与 `docs/standards/agent-verified-components.md`。
