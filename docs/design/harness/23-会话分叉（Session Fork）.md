# 23 会话分叉（Session Fork）

- 状态：已实施（2026-12-30）
- 关联调研：`docs/research/20261230-session-fork.md`
- 关联 ADR：`docs/adr/0032-session-fork.md`
- 范围：`oc-protocol`（`SessionForkParams`、`session.fork`）；`oc-core`（`SessionRepository::fork_session`、`repositories/session_fork.rs`、`rpc/handlers/session.rs`、`rpc/dispatch.rs`）；`packages/protocol/schema/protocol.schema.json`；测试与文档。

## 1. 目标与非目标

- 目标：
  1. 提供 `session.fork` RPC：以现有顶层会话为源，在同一 SQLite 事务内创建新会话并复制会话元数据（project/mode/agent_profile/cwd/worktree）、全部消息（新 ID、重建 parent 链）与当前待办清单。
  2. 在 `SessionCreated` 事件 payload 写入 `forked_from_session_id` 血缘标识；新会话历史事件不复制（事件从 `seq=1` 开始）。支持可选 `up_to_message_id` 分叉边界（含该消息），仅复制截至该消息的历史。
  3. 写操作要求调用方持有源会话 controller 租约；默认标题为 `源标题 (fork)`，支持可选自定义标题（trim 后 1..=200 字符）；子代理会话禁止分叉。
  4. 分叉后两个会话完全独立：消息/待办/后续 turn 互不影响。
- 非目标：按轮次分页/排除轮次分叉；复制 Goal、任务板、Cron、后台任务、团队/成员、压缩记录、事件历史、运行快照；分叉子代理会话；新增数据库列/表/配置种子/依赖。

## 2. 数据流

```text
session.fork(SessionForkParams { source_session_id, client_id, lease_epoch, title?, up_to_message_id? })
  → require_controller(source_session_id, client_id, lease_epoch)
  → SessionRepository::fork_session(source_session_id, title)
      → SQLite 事务:
          load source session (不存在 → SessionNotFound；parent_session_id 非空 → InvalidData)
          resolve title（默认 / 自定义校验）
          insert 新 session 行（controller=None，delegation_depth=0）
          copy worktree 行（存在时）
          copy messages（按 rowid 升序，可选截断至 up_to_message_id，新 UUID，parent_id 经 旧→新 映射，保留 JSON 与 created_at_ms）
          copy session_todos（按 position）
          append SessionCreated 事件（payload 含 forked_from_session_id）
      → commit
  → SessionCreateResult { session }
```

## 3. 复制矩阵

| 数据 | 是否复制 | 说明 |
|---|---|---|
| 会话元数据（project/mode/agent_profile/cwd） | 是 | 保持同一项目、模式、画像与工作目录 |
| worktree 绑定（`worktrees` 表） | 是 | 副本共享同一 worktree 路径/分支引用 |
| 消息（`messages`） | 是 | 新 ID、重建 parent 链；保留 role/content/attachments/reasoning/tool_calls/tool_call_id/created_at_ms |
| 待办（`session_todos`） | 是 | 按 position 复制 |
| Controller 租约 | 否 | 新会话 `controller=None`，由客户端按正常流程 claim |
| 事件历史 | 否 | 仅写入新的 `SessionCreated`（含 `forked_from_session_id`） |
| Goal | 否 | 与 Claude Code `--fork-session` 一致：goal 留在原会话，副本可重新设置 |
| 任务板/Task、Cron、后台任务、Team、压缩记录、Run Snapshot | 否 | 运行态不跨会话共享，避免双写与状态撕裂 |

## 4. 接口与错误

- 协议：`methods::SESSION_FORK = "session.fork"`；`SessionForkParams { source_session_id, client_id, lease_epoch, title?, up_to_message_id? }`；返回 `SessionCreateResult`。
- 仓储：`SessionRepository::fork_session(source_session_id: &str, title: Option<String>, up_to_message_id: Option<String>) -> RepoFuture<Result<Session, StoreError>>`；边界消息不存在返回 `InvalidData`（事务回滚）。
- 错误映射：controller 不匹配 → `UNAUTHORIZED`；源会话/子代理错误 → 事务内 `SessionNotFound`/`InvalidData`（RPC 对 `InvalidData` 返回 `INVALID_PARAMS`，缺失源先被 controller 校验拦截为 `UNAUTHORIZED`）；标题为空或超 200 字符 → `INVALID_PARAMS`。

## 5. 测试与验收

- `tests/session_fork.rs`：RPC 全流程、controller 过期拒绝、默认/自定义/空标题、消息与待办复制一致性与新 ID、血缘事件、子代理分叉拒绝、worktree 保留、分叉后独立对话不影响源会话。
- 回归：schema 重新生成与 `--check`、fmt、clippy、doc、全量测试（排除既有 `oc-sandbox-native` Windows 用例）。
