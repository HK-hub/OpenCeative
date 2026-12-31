# ADR-0048：AgentLoop Hook 瀑布与步骤/请求生命周期扩展点

- 状态：已接受（2026-12-31）
- 关联调研：`docs/research/20261231-agentloop-hook-waterfall.md`
- 关联设计：`docs/design/harness/39-AgentLoop Hook瀑布与步骤扩展点.md`

## 背景

OpenCreative 的 Hook 总线已覆盖会话、模型请求前后、工具、审批、压缩、任务、worktree 与 Stop，但缺少成熟 Agent 在步骤开始前和模型尝试结算处的两个关键扩展点：DeepSeek Harness `agent/pre-step`（拒绝/注入步骤输入）与 `agent/request-finish`（每次模型尝试后的重试/接纳决策）。持久 `StepStarted/StepEnded` 事件也未暴露为 Hook 观察事件。现有 `Stop` Hook 已具备 turn 终止前的阻断/反馈续跑能力，可等价覆盖 `agent/turn-stopping`。

## 决策

1. 新增 Hook 事件 `PreStep`、`RequestFinish`、`StepStarted`、`StepEnded`（37→41）并全部接入真实 AgentLoop。
2. `PreStep` 在上下文装配前执行：`Block` 终止且不写 Step 事件/不发模型；`additionalContext` 注入本步提示词。**不支持**改写已落盘用户消息。
3. `RequestFinish` 在成功模型响应后、assistant/tool 落盘前执行：`Block` 终止；`retry` 在同一逻辑 Step 内重试（有 context 注入则重建 packet，否则复用）；`updatedOutput` 覆盖响应文本；受配置 `hooks.request_finish_max_retries`（默认 1，0..=5）限制，超限返回 `HookRetryExhausted`。
4. `StepStarted`/`StepEnded` 作为只读观察 Hook 在对应持久事件写入后触发；Hook 返回 Block 仅记日志，不改变核心路径。
5. `HookOutcome` 增加 `retry_reason`；命令 Hook JSON 支持 `decision:"retry"`；聚合顺序固定为 `Block > retry > Allow > Continue`。
6. 不新增 `TurnStopping` 同义事件；`Stop` 保持为 turn-stopping 等价终止检查点。
7. 新增 `hooks.request_finish_max_retries` 配置中心种子与校验；不新增协议事件/Schema/表/依赖。

## 备选方案

- 只加 `PreStep`/`RequestFinish` 不暴露 Step Hook：无法统一步骤生命周期观察，不采用。
- 完整移植 Cordis waterfall + 事件溯源输入 claim：需要重写消息/输入落盘与插件运行时，超出本批；不采用。
- 新增 `TurnStopping` 与 `Stop` 并存：同义双事件导致配置/审计分叉，不采用。

## 后果

- 正面：补齐步骤前阻断/注入、模型响应后重试/改写/阻断、步骤 Hook 观察与命令 Hook retry；与 DeepSeek/Claude Code/PydanticAI 生命周期语义对齐；无监听器时行为不变。
- 风险：新增事件与配置需要同步 HookEvent::ALL、配置种子/解析/计数量测试和文档；RequestFinish 需严格限制重试并保证不重复持久化/计费；PreStep/RequestFinish 必须在阻塞点前结算。
- 回退：整体回退本提交；0.x 开发期可按单一 baseline 刷新，无旧库/旧配置兼容承诺。
