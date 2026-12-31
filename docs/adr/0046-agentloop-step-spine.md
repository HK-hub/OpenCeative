# ADR-0046：AgentLoop 逻辑 Step 执行脊柱与步骤级快照

- 状态：已接受（2026-12-31）
- 关联调研：`docs/research/20261231-agentloop-step-spine.md`
- 关联设计：`docs/design/harness/37-AgentLoop步骤脊柱与执行组织.md`

## 背景

OpenCreative 已具备工具管线、Hook、上下文压缩、恢复、Inbox/Steer、Goal、Subagent、Team、Cron、MCP、Sandbox 等能力，但组织方式仍分散：`AgentRun` 把模型调用与工具批次分成两个状态迁移，driver 以多个独立阶段文件和 impl 块编排；缺少逻辑 Step 边界、每步工具/上下文快照与步骤事件；步骤失败/取消或崩溃会造成 assistant tool_calls 缺少 tool_result，破坏后续 Provider 请求配对。成熟 Agent（DeepSeek Harness/OpenCode/Codex/OpenClaude/rig）均以“模型请求 + 工具批次”为一个 Step，围绕 Step 固定快照、记录生命周期并完成失败结算。

## 决策

1. **逻辑 Step 编排**：`run_loop` 在 `CallModel` 分支内完成模型尝试、assistant 持久化、`AgentRun::CallTools` 票转换与工具批次执行；顶层出现 `CallTools` 视为内部错误。一个逻辑 Step 对应一对 `StepStarted/StepEnded`。
2. **步骤事件**：`EventKind` 新增 `StepStarted`（模型、提示词 SHA-256、消息/工具/token/压缩/记忆/技能统计）与 `StepEnded`（状态、outcome、finish reason、token、工具数、耗时、错误码）。事件顺序由 driver 保证；schema/TS 生成物同步更新；`PROTOCOL_VERSION` 保持 `0.1.0`。
3. **步骤工具快照**：新增 `PinnedTool`/`StepToolCatalog`；`load_visible_tools` 在同一快照中固定允许工具（含 deferred）与工具实例；`ToolExecutionRequest` 增加 `ToolBinding`，driver 只传 `Pinned` 或 `Unavailable`，执行器不再回退实时注册表。
4. **重试上下文复用**：`model_step` 每步先准备一次 `ModelTurnPacket` 并写 `StepStarted`；attempt loop 复用该 packet，仅在 `ContinueOutput`/`EmptyResponse`/`ReactiveCompact`/`SwitchModel` 时重建（新 packet 更新工具快照）。
5. **缺失工具结果结算**：新增 live 与 crash 两条结算路径：对未完成 tool call 合成错误结果（`not_started` 或 `outcome_unknown`），以 `Tool` 消息与 `ToolCallCompleted` 事件原子写入；崩溃恢复在完成终止快照前补齐。
6. **模块拆分**：`turn_lifecycle/start.rs` 拆为 `start/mod.rs` + `start/persist.rs`；`tool_step.rs` 拆为 `tool_step/{mod,apply,persist,hints}.rs`，保持单文件/函数规模约束。

## 备选方案

- 完整重写为 DeepSeek Harness 式事件溯源 Session Log 并支持流式工具：收益最高但迁移面覆盖消息、压缩、分叉、检查点、UI/SDK 全链路，本批风险不可接受；列为下一阶段演进。
- 只加日志/UI 字段：不能修复工具快照漂移与工具结果配对断裂；不采用。
- 引入通用工作流/agent-loop 框架：与现有 `AgentRun`/端口/审批/沙箱/SeaORM 边界不匹配且无经验证的 Rust drop-in；不采用。

## 后果

- 正面：AgentLoop 出现成熟 Agent 共有的 Step 边界与可观测事件；工具执行与模型所见一致；重试稳定；取消/失败/崩溃后历史配对完整；超限文件消除。
- 风险：新增事件 kind 需要 schema/TS 生成物同步；事件顺序与失败路径需测试固定；快照包含 deferred 工具以保留直接调用激活语义，但仍受白名单/配置/策略约束。
- 回退：按提交粒度回退；事件为新增只追加类型，旧事件读取不受影响（同一 baseline 事件表）。
