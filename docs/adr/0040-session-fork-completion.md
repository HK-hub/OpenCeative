# ADR-0040：会话分叉完整化

- 状态：已接受（2026-12-30，已实施）
- 日期：2026-12-30
- 决策者：OpenCreative 团队
- 调研：`docs/research/20261230-session-fork-completion.md`
- 设计：`docs/design/harness/31-会话分叉完整化.md`
- 取代：扩展并部分取代 ADR-0032 中关于 `up_to_message_id`、不新增列、无条件复制 worktree 与不做安全边界的约束；其余原则保留

## 背景

ADR-0032 的基线实现只支持 `up_to_message_id` 任意截断、仅事件记录血缘、不复制会话作用域配置、共享 worktree 无引用保护，也未校验源会话空闲与工具调用配对。旧调研将 OpenClaude 误判为无 fork 实现；实际上 OpenCode/Codex/OpenClaude/Qwen/MiniMax/Pi/OpenHands 均提供了可对比的边界、血缘、活动链与工作区处理方案。用户要求 Claude Code 级别的完整会话分叉能力。

## 备选方案

1. 方案 A：完整 `SessionForkService`，消息边界枚举、活动血统前缀、配置/待办/血缘列、共享/新建 worktree、fork 基线检查点、严格校验与补偿。
2. 方案 B：保留 `up_to_message_id`，仅补工具配对/血缘列/配置复制/空闲校验；不能表达之前边界，worktree 仍有共享风险。
3. 方案 C：复制全部运行态（Goal/Task/Cron/Team/Inbox/后台/Compaction）；导致双执行/双计费与引用撕裂，拒绝。

## 决策

1. 采用**方案 A**。删除 `up_to_message_id`，引入 `SessionForkBoundary::{End, BeforeMessage, ThroughMessage}` 与 `SessionForkWorkspace::{Inherit, NewWorktree}`；`SessionForkParams` 支持 `title/mode/agent_profile/cwd/model/permission_mode/workspace` 覆盖（0.1.0 开发期直接替换，不保留兼容字段）。
2. 源会话必须为顶层会话、controller 租约有效且无活动 turn（获取会话独占守卫）；新会话 `controller=None`、`delegation_depth=0`，客户端按正常流程 claim。
3. 只复制**当前活动消息链**（受 `session_timelines`/checkpoint 回退影响），边界必须位于活动链且前缀内 assistant `tool_calls` 与 tool 结果一一配对；消息使用新 UUID 并重建 parent 链，保留内容/附件/reasoning/tool_calls/tool_call_id/时间戳。
4. `sessions` 增 `forked_from_session_id`、`forked_from_message_id`、`forked_at_ms` 列；`Session` DTO 增同名可选字段；`SessionCreated` payload 记录血缘、边界与 workspace 模式；支持 fork-of-fork。
5. 复制会话作用域配置值到目标会话（UoW 内写 `config_history` 与 `config.changed` Outbox），随后应用 `model`→`harness.default_model`、`permission_mode`→`permission.mode` 的显式覆盖；待办优先取边界匹配检查点快照，否则复制当前待办。
6. 工作区默认 `Inherit`：复制 cwd 与共享 worktree 绑定；worktree 清理必须检查多会话引用并拒绝破坏其他会话。`NewWorktree` 通过 `ForkWorkspaceProvisioner` 创建隔离 worktree，DB 事务失败时补偿清理；与显式 `cwd` 互斥。
7. 创建 `fork_base` 检查点：匹配到边界工作区快照时复用只读 ref 与统计；否则仅记录对话锚点/待办（`workspace_status=unsupported`）。不复制源检查点列表/恢复操作日志。
8. 不复制 Goal、Task 任务板、Cron、Team、后台任务、Pending Inbox、Compaction、RunSnapshot 与事件历史；fork 不自动启动 turn、不继承 Goal 自动续跑。
9. 所有 DB 复制在单一事务完成；错误映射保持 controller→`UNAUTHORIZED`、活动 turn→`CONFLICT`、边界/覆盖非法→`INVALID_PARAMS`、存储/工作区失败→`INTERNAL_ERROR`。

## 后果

- 会话分叉具备安全边界、活动血统隔离、可查询血缘、配置继承/覆盖、工作区隔离选项与基线恢复点；覆盖 OpenCode/Codex/OpenClaude/Qwen/OpenHands/Pi 的核心语义。
- 协议/数据库 schema 发生破坏性变更（0.1.0），需重新生成 schema 并更新所有调用方与测试。
- 共享 worktree 仍可能让源/副本文件互相影响（由用户显式选择 Inherit）；需要清理引用保护与 UI 提示，推荐并行试验使用 `NewWorktree`。
- `NewWorktree` 涉及文件系统与 DB 跨资源补偿；需测试失败清理与残留检查。

## 验证

- 测试覆盖边界枚举/非法边界/工具配对/活动链/隐藏消息、消息复制与 parent 重建、血缘列与事件、配置/待办/覆盖、worktree 共享引用保护与 NewWorktree 补偿、fork_base 检查点、并发与事务回滚、fork-of-fork、schema `--check`。
- 运行全量 fmt/clippy/Test/doc/schema 门禁。
