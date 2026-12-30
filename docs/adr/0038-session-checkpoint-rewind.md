# ADR-0038：会话检查点、工作区快照与回滚

- 状态：已接受（2026-12-30，已实施）
- 日期：2026-12-30
- 决策者：OpenCreative 团队
- 调研：`docs/research/20261230-session-checkpoint-rewind.md`
- 设计：`docs/design/harness/29-会话检查点与回滚.md`

## 背景

OpenCreative 尚无独立会话检查点：`run_snapshots` 只用于崩溃后终止未完成 run，`compactions` 只存摘要，无法回退工作区或对话。主流 Agent 已分别采用 Git 影子快照、文件备份、turn 差异与不可变日志等方案；用户要求完整、可恢复、跨重启安全的检查点体系，并要求配置化与严格分层。

## 备选方案

1. 方案 A：隔离 Git 影子对象库 + 会话时间线头指针 + 压缩血统过滤 + 恢复操作日志 + 选择性恢复。
2. 方案 B：最小 turn 检查点，只支持整体恢复，无预览/选择/操作日志/压缩血统处理。
3. 方案 C：依赖用户 Git commit/worktree，不自动快照；非 Git 工作区不可用且干扰用户历史。

## 决策

1. 采用**方案 A**。新增 `session_checkpoints`、`session_checkpoint_restores`、`session_timelines` 三张表；`compactions` 增 `source_head_message_id`；单一 baseline/种子同步。
2. 活动对话由 `session_timelines.head_message_id` 定义：`list_messages` 返回祖先链，`append_message` 以活动头为父；无行表示未回退（最新消息为头），有行且 NULL 表示空对话；消息不物理删除。
3. 默认在每 turn 开始前捕获工作区快照与待办快照，并与 `TurnStarted`/用户消息/`RunSnapshot` 同 UoW 写入检查点；自动捕获失败不阻塞 turn，记录 `workspace_status=skipped|failed|unsupported`；手动创建要求工作区捕获成功。
4. 工作区快照使用独立于用户项目的 Git 对象库（应用数据目录），通过 `git` plumbing 与 `ignore` 过滤实现；不要求源工作区是 Git 仓库、不触碰用户 `.git`；拒绝根目录、用户 home、包含应用数据的目录；执行文件数/单文件字节/总字节/超时预算。
5. 恢复支持 `restore_conversation`/`restore_workspace`/`restore_todos` 任意非空组合；恢复工作区前必须成功创建 `safety_restore` 检查点并写入恢复操作日志；文件恢复失败不提交时间线/待办；恢复可幂等重试，重启将未完成操作标记为 `interrupted`，不自动重放文件修改。
6. 恢复对话时通过 `GoalManager` 暂停 active Goal；要求无活动 turn 与 controller 有效；`restore_conversation=true` 时要求 pending inbox 为空（避免队列落入被回退时间线）。
7. 压缩摘要只采用 `source_head_message_id` 位于当前活动祖先链上的记录；`ContextCompacted` 事件保留审计。
8. 新增 9 条 `checkpoint.*` 配置进入配置中心；新增 `session.checkpoint.list/create/preview/restore/delete` RPC 与 `CheckpointCreated/Restored/Deleted` 事件；不新增第三方依赖。
9. 与 fork 联动：边界匹配到检查点时 fork 的 `fork_base` 复用其只读工作区快照 ref；否则只创建对话/待办基线。

## 后果

- 对话/文件/待办可安全回退与重做；历史不丢失；压缩血统不会跨回退污染上下文。
- 文件系统不是事务资源：通过安全快照、操作日志与幂等恢复提供崩溃后的可恢复性；极端失败需用户从安全快照恢复。
- 快照忽略规则/预算可能导致部分路径未捕获；UI/事件必须明确 `workspace_status` 与跳过计数，不能伪装为完整快照。
- 当前实现需要回归 `MessageRepository::list_messages`/`append_message` 的所有调用方（上下文、记忆、fork、压缩、摘要投影）。

## 验证

- 测试覆盖 Git 影子后端（非 Git 仓库、忽略/隐藏文件、预算、符号链接/越界、根目录/home 拒绝、超时/取消）、turn 检查点同事务、时间线祖先链与重做、压缩血统、选择性恢复/安全快照/失败与崩溃恢复、Goal 暂停、pending inbox 拒绝、fork 基线联动。
- 运行全量 fmt/clippy/Test/doc/schema 门禁；schema 漂移检查通过。
