# ADR-0005：子代理子会话模型与后台完成通知投递

- 状态：已接受
- 日期：2026-12-28
- 决策者：OpenCreative 团队 + 用户确认（选择方案 A+）
- 取代：无

## 背景

Harness 清单 s06（Subagent）要求主代理可把自包含子任务委派给独立上下文的子代理，并满足可审计、可控成本、不可提权。调研记录见 `docs/research/20261228-subagent.md`：本地 16 个参考 Agent（Claude Code/Codex/DeepSeek/OpenCode/Grok Build/Qwen/MiniMax/Gemini CLI/Crush/Goose/OpenHands 等）与外部框架（rig-core、AgentScope、PydanticAI、Mastra、OpenAI Agents SDK 等）均采用「子会话/子代理 ID + 独立上下文 + 工具白名单 + 深度/并发限制」的模型，后台子代理需要把完成结果投递给父会话（完成通知或显式等待）。

本项目现有约束：

1. `Session` 无父子关系与委派深度，无法审计子代理归属、无法做持久化递归深度限制。
2. `StateMachineAgentLoop::run_turn` 只能以「追加用户消息」开始一轮 turn，无法承接「后台完成通知」这类已注入消息的输入。
3. `TurnRegistry` 已提供每会话单活 turn 守卫；模型步 `load_model_context` 每步都从 `messages` 仓储重新读取消息。

用户审核调研文档后明确选择 **A+**：方案 A（同步一次性子代理 + 子会话 + 3 类型 + 配置/事件/审批继承）+ 后台异步子代理与完成通知/输入注入 + 查询/等待/终止工具。

## 备选方案

| 方案 | 内容 | 代价 | 结论 |
|---|---|---|---|
| A | 仅同步一次性子代理 | 长耗时委派会阻塞父 turn | 作为 A+ 子集采用 |
| A+（用户选择） | A + 后台委派 + 完成通知注入 + 空闲父会话自动唤醒 + list/wait/kill 工具 | 需要协议/持久化/Driver 扩展与后台状态管理 | **采用** |
| A++ | A+ + fork 上下文 + 续聊/worktree 隔离 | 依赖 s18 worktree 自动化与消息 fork 投影，范围大 | 后续任务 |
| 不落子会话（仅内存调用） | 不新增会话字段 | 无法审计子代理、审批/事件/账单无法归属、无法做持久化深度限制 | 不采用 |

## 决策

### 1. 子会话与协议

1. `Session` 增字段：`parent_session_id: Option<String>`、`delegation_depth: u32`；baseline `sessions` 表增列 `parent_session_id`（可空 + 索引 `idx_sessions_parent`）与 `delegation_depth`（bigint 非空默认 0）。
2. `SessionRepository` 新增 `create_subagent_session(parent_session_id, title)`：事务内校验父会话存在、深度 `+1`（溢出报错）、继承父 `project_id`/`cwd`/controller 归属（`controller_client_id`/`controller_lease_epoch`），写入 `SessionCreated` 事件（载荷含 `parent_session_id`/`delegation_depth`）。
3. 顶层 `create_session` 一律写 `parent_session_id=None`、`delegation_depth=0`；`create_subagent_session` 不接受外部传入深度，深度单调不可降。
4. `EventKind` 新增 `SubagentStarted`（父会话）与 `SubagentCompleted`（父会话）；子会话自身仍记录标准 `SessionCreated`/`TurnStarted`/`ToolCall*`/`TurnCompleted|Failed|Cancelled` 事件。
5. `tools` 新增 `subagent`、`subagent_list`、`subagent_wait`、`subagent_kill`；`PROTOCOL_VERSION` 提升为 `2026-12-28.1`（开发期破坏性变更，不保留旧字段兼容），重生成 `packages/protocol/schema/protocol.schema.json`。

### 2. 子代理运行与权限边界

1. 新增 `harness/subagent/`：`SubagentRegistry`（内置 `general-purpose`/`explore`/`plan`，支持注册自定义 profile）、`SubagentManager` 端口与 `DefaultSubagentManager`。
2. 子循环经 `ReActAgent` + `AgentBuildContext` 构建，工具使用 `ScopedToolRegistry` 白名单：`explore`/`plan` 仅只读 7 工具（`read_file`/`list_dir`/`glob`/`grep`/`web_fetch`/`web_search`/`load_skill`）；`general-purpose` 不限制，但当子深度达到 `subagent.max_depth` 时从白名单移除全部 `subagent*` 工具（运行时仍需通过深度检查）。
3. 子代理每次工具调用仍走子循环的 `DefaultToolExecutor` 管线（Schema → 策略/护栏 → 审批 → `ExecutionEnvironment` → 结果治理），与父代理共享同一 `PolicyEvaluator`/`ApprovalGateway`/`ExecutionEnvironmentResolver` 配置；不允许在子代理内放宽权限。
4. 子代理审批事件写入子会话事件流（`ApprovalRequested/Resolved`）；子会话继承父 controller 归属，使同一客户端可对子会话审批与取消。本批不做子会话审批到父会话的镜像（记录为后续 UI 子代理面板能力，参考 AgentScope `SubagentHitlProjector`）。
5. 配置（5 条，进入配置中心 baseline 种子与 `SubagentSettings` 校验）：`subagent.enabled`（true）、`subagent.max_depth`（1，0..=16）、`subagent.max_concurrent`（4，1..=16）、`subagent.max_model_calls`（16，1..=64，与 `agent.max_model_calls` 取较小值）、`subagent.max_wait_ms`（30000，100..=600000）。
6. 默认策略：`subagent` 风险 Medium，默认规则 Ask；`subagent_list`/`subagent_wait`/`subagent_kill` 风险 Low、默认规则 Allow；`subagent_kill` 仅允许操作当前父会话的后台子代理。

### 3. 后台委派、完成通知与输入注入

1. `subagent` 工具参数 `run_in_background`（默认 `false`）：`false` 同步等待子代理最终结论并作为工具结果返回；`true` 立即返回子会话 `session_id` 并在后台运行。
2. 后台子代理使用独立取消信号（不随父 turn 结束而终止），由 `subagent_kill` 显式取消；前台子代理继承父 `ToolContext.cancel`。
3. 后台登记表为进程内内存状态（含状态、说明、类型、模型调用数、最终结果/错误、取消通道、父会话变更 `watch`），按父会话最多保留 50 条终态（运行中不裁剪）。未完成 run 由现有启动恢复 `recover_turns` 标记终止；本批不持久化后台通知，重启后不重放。
4. 子代理进入终态时：
   - 父会话追加 `SubagentCompleted` 事件（载荷含 `subagent_session_id`/`subagent_type`/`description`/`status`/`model_calls`/`background`）；
   - 向父会话写入一条 `MessageRole::User` 的 harness 注入消息：固定前缀声明“系统注入，不是用户输入，不要复述 `<subagent-result>` 标签”，正文为 `<subagent-result session_id="…" subagent_type="…" status="…" description="…">…</subagent-result>`（内容按 `max_tool_output_chars` 截断）；
   - 调用 `TurnRegistry::try_start(parent_session_id)`：成功则通过 `StateMachineAgentLoop::new(...)` 构建循环并调用新方法 `run_injected_turn(parent_session_id, cancel_rx)` 自动开启新 turn 处理通知（不追加重复用户消息）；若父会话已有活动 turn（`ActiveTurnExists`），仅保留已追加消息，由活动 turn 的下一次模型步从 `messages` 仓储读取（`load_model_context` 每步重新加载）。
5. 新增管理工具：
   - `subagent_list`：列出当前父会话创建的后台子代理快照（session_id/status/type/model_calls/description）；
   - `subagent_wait`：`session_ids?`（缺省为当前父会话全部后台子代理）+ `wait_ms?`（0 或缺省立即快照；上限取配置 `subagent.max_wait_ms`，schema `maximum` 为硬上限），基于父会话 `watch` 版本变化等待终态并返回快照与最终结果；
   - `subagent_kill`：取消运行中的后台子代理，重复终止/已结束/跨会话返回错误提示。
6. Driver 扩展：`StateMachineAgentLoop` 新增 `pub async fn run_injected_turn(session_id, cancel)`，与 `run_turn` 共用内部实现，仅区别是否追加用户输入消息。

## 后果与风险

- 正向：子代理可审计（子会话消息/事件/快照/账单）、可审计归属（父事件含子会话 id）、不可提权（白名单 + 统一管线）、成本可控（深度/并发/模型调用/等待限额）；后台委派具备完成通知与自动唤醒，不要求模型轮询。
- 负向/风险：
  1. 破坏性协议变更（`Session` 字段、`EventKind`、`PROTOCOL_VERSION`），按开发期规则提升版本并重建基线库；
  2. 后台登记表为内存态，进程崩溃/重启后未完成通知不重放，子会话 run 由恢复流程标记终止；
  3. 忙碌父会话的通知在下一模型步被读取；若父 turn 已处于最终步，通知保留在会话中等待下一次 turn（不丢消息，但可能延迟处理）；
  4. 子会话审批需客户端订阅子会话事件流或等待后续 UI 子代理面板/审批镜像；
  5. 后台完成自动唤醒会产生额外模型调用，计入父会话账单；模型调用次数仍受 `agent.*` 预算限制。

## 关联文档

- 调研与方案：`docs/research/20261228-subagent.md`
- 相关设计：`docs/design/harness/05-工具与执行系统.md`、`docs/design/harness/10-多Agent编排与Team.md`、`docs/design/harness/12-重构路线图与验收门槛.md`、`docs/design/harness/14-配置中心与执行环境.md`
