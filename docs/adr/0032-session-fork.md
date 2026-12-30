# ADR-0032：会话分叉（`session.fork`）

- 状态：已接受（2026-12-30）
- 日期：2026-12-30
- 决策者：OpenCreative 团队
- 调研：`docs/research/20261230-session-fork.md`
- 设计：`docs/design/harness/23-会话分叉（Session Fork）.md`

## 背景

Claude Code（`--fork-session`、SDK `forkSession()`）、Codex（`thread/fork`）、OpenCode（`session.fork`/`fork_session_id`）与 Qwen Code（`forkSession`）均支持基于已有会话创建分支，用于方案对比与高风险试验。OpenCreative 仅有子代理 fork 上下文，顶层会话无法分叉，属于会话/运行时能力差距。

## 决策

1. 新增 `session.fork` JSON-RPC 方法与 `SessionForkParams { source_session_id, client_id, lease_epoch, title?, up_to_message_id? }`，返回 `SessionCreateResult`；`up_to_message_id` 指定可选分叉边界（含该消息，对齐 OpenCode `fork_boundary`）；`PROTOCOL_VERSION` 保持 `0.1.0`，重新生成协议 schema。
2. `SessionRepository` 新增 `fork_session`；SQLite 在单一事务内创建新会话、复制 worktree 绑定、全部消息（新 UUID、按 rowid 顺序重建 parent 链、保留内容/附件/reasoning/tool_calls/tool_call_id/时间戳）与待办清单，并追加 `SessionCreated` 事件（payload 含 `forked_from_session_id`）。
3. 仅允许分叉顶层会话；子代理会话返回 `INVALID_PARAMS`。写操作校验源会话 controller 租约。
4. 默认标题为 `源标题 (fork)`（源标题为空用 `fork`），可选自定义标题 trim 后 1..=200 字符。
5. 不复制 Goal、任务板、Cron、后台任务、Team、压缩记录、运行快照与历史事件；副本会话 controller 为空，事件从新序号开始。
6. 不新增依赖、数据库列或配置种子。

## 不变式与后果

- 分叉在同一事务内原子完成；任一复制步骤失败全部回滚。
- 消息 ID 全部重新生成且 parent 链在副本内自洽；工具调用 ID（`tool_call_id`）保留以维持 transcript 配对。
- 源会话与分叉会话之后互不影响；goal 留在源会话（对齐 Claude Code），副本可按正常流程重新设置 goal。
- 血缘通过 `SessionCreated` 事件 `forked_from_session_id` 审计；`up_to_message_id` 不存在或不属于源会话时返回 `InvalidData` 并整体回滚；若后续需要可查询列/分页，另立 ADR 增加列/参数。
- 已同步 `docs/design/harness/README.md`、`docs/adr/README.md` 与 `docs/standards/agent-verified-components.md`。
