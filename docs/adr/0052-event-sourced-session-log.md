# ADR-0052：事件溯源会话日志（Session Log）与 deriveMessages

- 状态：已接受（2026-12-31）
- 关联调研：`docs/research/20261231-event-sourced-session-log.md`
- 关联设计：`docs/design/harness/43-事件溯源会话日志与deriveMessages.md`

## 背景

会话消息仅有 `messages` 投影与头指针，缺少可重放/可审计的独立日志，无法从日志 `deriveMessages` 或在投影不一致时重建。DeepSeek Harness `session-store.deriveMessages()` 与 Codex `rollout`/`RolloutItem` 已验证“日志为事实源、消息为投影”的模式。

## 决策

1. 新增 append-only `session_logs(session_id, seq, kind, payload_json, created_at_ms)` 与 `SessionLogRepository`，纳入 `Repositories` 组合根。
2. 日志类型：`message_appended`（完整 `MessageNode` JSON）、`head_changed`（`{head_message_id}`）；消息追加、`set_active_head`、分叉消息复制在同一事务内追日志。
3. 领域纯函数 `derive_messages` 按日志重放并沿父链回溯活动链；畸形/重复/缺父/成环返回 `InvalidData`。
4. 提供 `verify_projection` 与 `rebuild_messages`（单事务重建 `messages` 与 `session_timelines` 头）；不改变现有消息读取与上层流程，不新增协议/依赖。

## 备选方案

- 完全移除 `messages` 表全部改为实时 derive：影响 fork/checkpoint/compaction/查询，风险过高；不采用。
- 只做审计日志不提供 derive/rebuild：无法验证与恢复，不采用。

## 后果

- 正面：会话具备可重放日志与 `deriveMessages`；投影可校验、可从日志恢复；回退/分叉/追加语义完整覆盖。
- 风险：每条消息多一次日志插入（同事务，单写者）；`rebuild_messages` 会重写投影，需仅在诊断/恢复时调用；载荷包含消息内容，需沿用数据库访问边界与脱敏策略。
