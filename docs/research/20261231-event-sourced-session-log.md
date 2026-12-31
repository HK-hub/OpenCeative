# 事件溯源会话日志（Session Log）与 deriveMessages 调研与选型

- 日期：2026-12-31
- 范围：`session_logs` 只追加日志、`derive_messages` 纯函数投影、活动头变更重放、投影校验/重建、消息/分叉写入联动。
- 关联设计：`docs/design/harness/43-事件溯源会话日志与deriveMessages.md`；关联 ADR：`docs/adr/0052-event-sourced-session-log.md`

## 1. 问题与目标

当前会话消息以 `messages` 表 + `session_timelines` 头指针为真相源，缺少独立、可重放、可审计的会话日志：无法从日志重放历史（`deriveMessages`），也难以在不信任投影时重建消息链。DeepSeek Harness `packages/core/session-store`（`deriveMessages()`）与 Codex `rollout`（`RolloutItem` 事件日志 + 读取/扫描）以日志为事实源、投影为派生视图。目标：新增 append-only `session_logs`（`message_appended` + `head_changed`），与消息/头变更/分叉在同一事务内写入；提供领域纯函数 `derive_messages`（沿父链重放活动链）、仓储 `list_entries/derive_messages/verify_projection/rebuild_messages`；不破坏现有 `messages` 读取与全部上层流程。

## 2. 本地参考项目全量扫描（references/，2026-12-31）

| 项目 | 提交/证据 | 结论 |
|---|---|---|
| deepseek-harness | `e018ed8`；`packages/core/session/src/session.ts`（`deriveMessages()` 接口）、`packages/core/session-store/src/index.ts:583`（日志事件投影）、`packages/session/session-persistence*`（JSONL/SQLite 持久化） | **采用**：日志→`deriveMessages` 投影、事件类型区分、投影与日志分离；不采用其 Cordis/Effect 运行时与多格式迁移链 |
| codex | `c38dea`；`codex-rs/history/src/lib.rs:476`（`RolloutItem`）、`codex-rs/rollout/src/{recorder,search,model_context}.rs`（追加日志、扫描与模型上下文重建） | **采用**：只追加 rollout 条目、读取/扫描重建上下文思路；不采用 JSONL 多文件 rollout 与压缩/索引实现 |
| opencode | `b12e47f`；`packages/core/src/session/*`（消息存储） | 消息表投影为主；无独立 deriveMessages 日志，排除实现复用 |
| openclaude | `02223d9`；`src/query.ts`、消息历史处理 | 内存/消息数组为主；无事件溯源会话日志，排除 |
| claude-code / grok-build / qwen-code / rig | 各自 session/transcript 源码与提示词 | 无独立可重放会话日志或仅转录文件；排除（system-prompts-leaks 仅提示词语义参考） |
| 其他 references（aider/cline/crush/gemini-cli/goose/minimax-code/openhands/pi） | 目录与 `rg deriveMessages/session log` 检查 | 未发现可复用的日志投影架构；排除 |

## 3. 网络检索记录（2026-12-31）

`web_search` 工具不可用（schema 错误），改用 curl：

| 来源 | URL | 状态 | 用途 |
|---|---|---|---|
| OpenAI Agents SDK Sessions | `https://openai.github.io/openai-agents-python/sessions/` | HTTP 200 | 会话历史存储（SQLite/Redis 等），无事件日志重放 |
| LangGraph Persistence | `https://docs.langchain.com/oss/python/langgraph/persistence` | HTTP 200 | checkpointer/线程状态快照，非消息级事件日志 |
| PydanticAI Message History | `https://ai.pydantic.dev/message-history/` | HTTP 200 | 消息历史序列化与传递，无 deriveMessages 日志模型 |
| AgentScope Quickstart | `https://docs.agentscope.io/latest/en/quickstart/` | HTTP 200 | 会话/记忆基础，无事件溯源消息日志 |
| Mastra Streaming Overview | `https://mastra.ai/docs/streaming/overview` | HTTP 200 | 流式输出，无日志重放投影 |

结论：日志→`deriveMessages` 的投影模型仅见 DeepSeek Harness/Codex 类 Agent；外部框架更多使用消息历史快照/checkpointer。本次采用“日志为事实源、messages 为投影、derive_messages 纯函数重放”的增量方案。

## 4. 理论/标准映射

1. **事件溯源（Event Sourcing；Fowler 2005；Vaughn Vernon《Implementing Domain-Driven Design》2013）**：以只追加事件为事实源、状态为投影；映射为 `session_logs` 记录 `message_appended/head_changed`，`messages`/`session_timelines` 为可重建投影。
2. **CQRS（Greg Young 2010；Microsoft Azure Architecture Center CQRS 模式）**：写模型追加日志，读模型查询投影，支持投影校验与重建；映射为 `SessionLogRepository::{derive_messages, verify_projection, rebuild_messages}`。
3. **DeepSeek Harness `deriveMessages()` 与 Codex `RolloutItem`（本地源码 2026-12-31）**：工程实证支持日志重放与上下文重建。

## 5. 方案与确认

| 方案 | 描述 | 结论 |
|---|---|---|
| A（推荐） | 新增 `session_logs(session_id, seq, kind, payload_json, created_at_ms)` 与 `SessionLogRepository`；消息追加/活动头变更/分叉复制在同一事务内追日志；`derive_messages` 纯函数重放父链（含头变更）；`verify_projection`/`rebuild_messages` 校验与重建 `messages` 投影；不改变现有读取与上层流程 | **采用** |
| B | 完全移除 `messages` 表、所有读取改 derive | 影响面极大（fork/checkpoint/compaction/所有查询），本批风险过高；不采用 |
| C | 仅增加审计日志、不提供 derive/rebuild | 无法称为事件溯源，无法验证/恢复；不采用 |

- Default 模式无选项式 ask-user-question 工具；按规则记录后采用推荐方案 A。

## 6. 自我否定批评

1. **“日志会不会与消息投影不一致？”** 所有写路径（`append_message`、`set_active_head`、`fork_session::copy_messages`）在同一 SQLite 事务内同时写投影与日志；`verify_projection` 在仓储层做交叉校验，测试覆盖普通追加、头回退、空对话与分叉。
2. **“回退后日志如何表达活动链？”** 追加 `head_changed` 事件记录新头（含 `None`）；`derive_messages` 重放时按最后头沿 `parent_id` 回溯活动链，与 `MessageRepository::list_messages` 语义一致。
3. **“重建投影是否会破坏外键/引用？”** `messages` 仅被会话外键约束；`tool_calls` 等表按 `session_id` 关联且不引用消息行；重建在单事务内删除并按日志顺序重插，保留原消息 ID/parent/时间戳与内容。
4. **“分叉是否会把源日志带入？”** 分叉只复制目标消息投影与目标 `session_logs` 条目（新消息 ID/父链），不复制源日志历史，符合“新会话自己的活动日志”。
5. **“是否重复造轮子？”** 复用 SeaORM/Sea-query 基线、mapper/repository 分层、现有消息链工具；不新增依赖、不新增协议 DTO/schema。

## 7. 影响矩阵与验收

- 新增：`domain/session_log.rs`、`domain/repositories/session_log.rs`、`entities/session_log.rs`、`mappers/session_log.rs`、`baseline/session_log.rs`、`repositories/session_log.rs`。
- 修改：`domain/repositories/{mod,registry}.rs`、`entities/mod.rs`、`mappers/{mod,message}.rs`、`baseline/mod.rs`、`repositories/{mod,message,session_fork}.rs`、`database.rs`。
- 测试：`tests/session_log.rs`（追加一致、头回退重放、重建、空对话、分叉日志、畸形/成环拒绝）；既有 fork/checkpoint/消息/持久化回归；全量门禁。
