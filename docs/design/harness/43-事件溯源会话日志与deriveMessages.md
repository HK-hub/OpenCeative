# 43 事件溯源会话日志（Session Log）与 deriveMessages

- 状态：已实施并验证（2026-12-31，方案 A；选项工具不可用，按规则记录后采用推荐方案）
- 关联调研：`docs/research/20261231-event-sourced-session-log.md`；关联 ADR：`docs/adr/0052-event-sourced-session-log.md`

## 1. 目标与非目标

1. 新增 append-only `session_logs(session_id, seq, kind, payload_json, created_at_ms)`，`seq` 会话内从 1 连续递增，复合主键 `(session_id, seq)` + 会话外键级联。
2. 日志类型：`message_appended`（载荷为完整 `MessageNode` JSON）与 `head_changed`（载荷 `{head_message_id}`）。消息追加、活动头变更、分叉复制在同一事务内追日志。
3. 领域纯函数 `derive_messages(session_id, entries)`：重放日志并沿 `parent_id` 回溯活动链（root → head）；畸形/重复/缺父/成环返回 `StoreError::InvalidData`。
4. `SessionLogRepository` 端口：`list_entries`、`derive_messages`、`verify_projection`、`rebuild_messages`（单事务重建 `messages` 投影与 `session_timelines` 头）。
5. 不改变现有 `messages` 读取与上层流程；不新增协议 DTO/schema、不新增依赖。

## 2. 结构与数据流

```text
MessageRepository::append_message ─┐ 同一事务
  ├─ insert messages (投影)          │
  ├─ advance session_timelines      ├─▶ append session_logs(message_appended, MessageNode)
  └─────────────────────────────────┘
MessageRepository::set_active_head ─▶ 更新头 + append session_logs(head_changed, {head_message_id})
SessionRepository::fork_session    ─▶ 复制目标 messages + append session_logs(message_appended, 新 MessageNode)

SessionLogRepository::derive_messages ─▶ domain::session_log::derive_messages(entries) ─▶ Vec<MessageNode>
SessionLogRepository::verify_projection ─▶ derive == messages chain
SessionLogRepository::rebuild_messages  ─▶ tx: delete messages(session) → insert derived → 更新头
```

`derive_messages` 算法：
1. 顺序扫描日志：`message_appended` 写入 `by_id` 并把 `head` 设为该消息；`head_changed` 覆盖 `head`（支持 `None`）。
2. 从 `head` 沿 `parent_id` 回溯，逐项检测环与缺失父消息，反转得到 root → head 链。

## 3. 仓储与持久化

- 领域：`domain/session_log.rs`（`SessionLogKind`/`SessionLogEntry`/`derive_messages`）；端口：`domain/repositories/session_log.rs`；`Repositories.session_log` 注入。
- 存储：`entities/session_log.rs`；`mappers/session_log.rs` 负责实体↔领域；`baseline/session_log.rs` 在单一基线建表（`conversation` 之后）。
- 追加辅助：`repositories/session_log.rs::{append_message_log, append_head_log}` 供消息仓储与分叉事务内复用；事务内按 `MAX(seq)+1` 分配序号（SQLite 单连接串行写）。
- 重建：`rebuild_messages` 在单事务内按日志派生结果删除并重插 `messages`（保留原 ID/父链/时间戳/附件/reasoning/tool_calls），同步 `session_timelines.head_message_id`。

## 4. 并发、恢复与安全

- 所有写路径与日志同事务原子提交；单写者连接保证序号连续无竞争。
- 会话删除经外键级联清理日志；fork 目标会话日志独立，不复制源日志。
- `derive_messages` 完全纯函数、可测试；异常日志 fail closed（`InvalidData`），不静默跳过。
- 日志载荷为消息正文，随会话数据库存储；不新增外部暴露、不写日志/错误/遥测。

## 5. 测试与验收

- `tests/session_log.rs`：
  - 追加消息日志序号连续且 `derive_messages == messages.list_messages`，`verify_projection` 为 true；
  - 头回退后派生仅祖先链，回退后追加沿新头派生，`rebuild_messages` 可重建投影与空对话；
  - 分叉复制消息写入目标日志且可派生/校验；
  - 成环/缺失父链日志被 `derive_messages` 拒绝。
- 回归：fork/checkpoint/消息/持久化相关测试与全量门禁。
