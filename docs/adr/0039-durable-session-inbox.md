# ADR-0039：持久化会话消息队列与 Steer 引导

- 状态：已接受（2026-12-30，已实施）
- 日期：2026-12-30
- 决策者：OpenCreative 团队
- 调研：`docs/research/20261230-durable-message-inbox.md`
- 设计：`docs/design/harness/30-持久化消息队列与引导.md`

## 背景

当前会话只允许一个活动 turn，忙碌时 `turn.submit` 直接返回冲突；没有消息排队、排序、编辑、steer 引导、立即发送与跨重启恢复。主流 Agent（OpenCode/DeepSeek/Rig/MiniMax/Pi/Crush/OpenHands/Codex/Claude Code）普遍区分 steer 与 queue，并把队列持久化/回执/重启恢复作为可靠交互的基础。

## 备选方案

1. 方案 A：SQLite `session_inbox` 表 + `session_inbox_state` + 单会话 dispatcher + 同 UoW 原子投递。
2. 方案 B：内存队列（Pi/Crush/OpenClaude 风格）；简单但崩溃即丢，不满足持久化要求。
3. 方案 C：事件溯源 inbox（DeepSeek 风格）；审计强但编辑/排序/查询需投影重建，首版复杂度高。
4. 方案 D：客户端本地队列（OpenHands 风格）；换端/崩溃即丢，拒绝。

## 决策

1. 采用**方案 A**。新增 `session_inbox` 与 `session_inbox_state` 表；队列项状态仅 `pending/delivered/cancelled`；事件只做审计。
2. 语义：
   - `queue` 默认：活动 turn 时保持 pending；空闲边界一次投递一条队首。
   - `steer`：在安全模型步边界（当前 step 全部工具结果持久化后、下一次模型请求前）按 position 顺序投递全部 pending steer；不插入流式输出/工具调用中；无下一次模型调用则保留到下一 turn。
   - 空闲选择优先级：`Immediate` 项 > pending `Steer` 项 > 队首 `Queue` 项；同优先级按 `(position, seq)`。
   - `send_now`：将目标项设为 `Immediate` 并移到最前；若活动 turn 则发送取消信号，空闲后立即投递；不迁移运行中工具到后台。
3. 投递事务：消息追加 + 标记 delivered + `InboxDelivered` +（空闲启动时）`TurnStarted`/`RunSnapshot` 在同一 UoW 原子提交；投递前项不属于模型可见历史；每项投递后生成用户消息。
4. 崩溃/重启：pending 持久化；启动不自动调用模型；客户端重新 claim controller 后按 `inbox.auto_start_on_controller_claim` 唤醒；未完成 active turn 由 `recover_incomplete` 终止，已投递消息不重复写入。
5. Stop/失败保护：`turn.cancel` 或 turn 以 `Cancelled`/`Failed` 结束且仍有 pending（且无 `Immediate` 项）时，在同一 turn finish UoW 写入 `user_stop`/`turn_failed` 暂停状态并追加 `InboxPaused`；存在 `Immediate` 项时不得暂停，避免 `send_now` 主动取消被反向拦截；`resume`/`send_now` 解除暂停并唤醒；`enqueue` 不自动解除暂停。
6. RPC：`session.inbox.enqueue/list/edit/cancel/steer/reorder/send_now/resume`；写操作校验 controller 租约；`reorder` 必须给出完整 pending 顺序；`client_request_id` 幂等（首次入队获胜，返回既有项）。
7. 配置进入配置中心：`inbox.max_pending_items`、`max_content_chars`、`max_attachments`、`require_controller`、`auto_start_on_controller_claim`、`max_terminal_items`；不引入第三方 job queue/Redis/Postgres。
8. 不复制 pending inbox 到 fork；checkpoint `restore_conversation=true` 时若有 pending 项返回冲突；Team 邮箱、后台通知、Cron/AskUserQuestion 仍走既有系统注入路径，不进入用户 inbox。

## 后果

- 用户输入在崩溃/重启/换端后不丢失；steer/queue/send_now 语义与参考 Agent 对齐；Stop 不会误启动后续排队消息。
- 需要新增表/RPC/dispatcher/Loop 边界投递与大量并发/崩溃测试；所有写入经 SQLite 单写者串行化。
- `send_now` 取消可能受不响应工具影响而延迟，项保持 pending 可重试；运行中工具转后台列为后续增强。
- 不引入兼容别名；`inbox` 与 Team `team_messages` 名称与职责清晰区分。

## 验证

- 测试覆盖入队/编辑/排序/取消/steer/幂等/上限/controller、空闲与边界投递选择、send_now 取消、Stop/Failed 暂停/恢复、崩溃与 WAL 恢复、事务回滚不重复、fork/checkpoint 交互、事件/schema。
- 运行全量 fmt/clippy/Test/doc/schema 门禁。
