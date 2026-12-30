# 调研与决策：会话分叉完整化（Session Fork）

- 日期：2026-12-30
- 关联需求/ADR/设计：`docs/adr/0040-session-fork-completion.md`、`docs/design/harness/31-会话分叉完整化.md`
- 关联规则：`AGENTS.md` 第 9、10 节、`docs/rules/reference-research.md`
- 调研结论：**采用“分叉规划服务 + 活动血统前缀复制 + 安全消息边界 + 会话配置复制 + 可选工作区隔离 + 血缘列 + fork 基线检查点”方案**。现有 `up_to_message_id` 仅做简单截断且可截断在工具调用中间、会复制被 rewind 弃用的消息、共享 worktree 缺少引用保护、没有复制会话作用域配置/血缘查询列；新方案以活动消息链为准，只允许自洽前缀，默认不复制 Goal/Task/Cron/Team/后台/Inbox/压缩记录/事件历史，并把血缘持久化到 `sessions` 列与 `SessionCreated` 事件。

## 1. 问题与约束

- 现有基线：
  - `SessionForkParams { source_session_id, client_id, lease_epoch, title?, up_to_message_id? }`。
  - `SessionRepository::fork_session` 在事务内复制 session/worktree/messages/todos 与 `SessionCreated`；不做边界安全性校验；不复制 `config_values` 的会话作用域覆盖；没有 `forked_from_*` 列；不要求源会话无活动 turn；worktree 绑定直接共享且清理未检查多会话引用；`up_to_message_id` 可落在任意消息（甚至 assistant tool_call 与其 tool result 之间），生成无法继续的 transcript。
- 旧调研 `docs/research/20261230-session-fork.md` 将 OpenClaude 误判为“无独立 fork 实现”，并把边界能力列为“后续可扩展”；本记录取代该结论：OpenClaude `forkSessionImpl`、OpenHands `/fork`、Pi `createBranchedSession`、MiniMax `conversation-fork-service`、Qwen `SessionService::forkSession` 均提供完整可借鉴的实现。
- 约束：SQLite/SeaORM 2 + DDD 单基线；消息/事件只追加；不复制运行态导致双执行（Goal/Cron/Team/Inbox/后台任务）；fork 必须在单一 DB 事务内完成（工作区创建需补偿）；`oc-protocol` 为协议唯一事实源，0.1.0 开发期允许破坏性替换 `up_to_message_id` 为新 boundary 类型；标题/模型/权限覆盖可审计且不引入兼容别名。

## 2. 本地参考 Agent 全量调研

快照日期：2026-12-30。

| 项目 | 提交号 | 相关性 | 证据路径 | 设计模式/算法/结论 | 采用/不采用 |
|---|---|---|---|---|---|
| opencode | `b12e47f12d` | 高 | `packages/core/src/session.ts:340-440`；`session/projector.ts:145-341`；`session/transfer.ts:173-174,260-266`；`session/info.ts:19-23`；`session/sql.ts:41`；`specs/v2/session.md:96`；`CHANGELOG.md:575,638,644,671` | `Session.fork` 接受 `before` 边界；若父会话有 staged revert，默认在 revert 消息前 fork；projector 在事务中复制 `seq <= boundary` 的已收敛历史（排除 running assistant/shell/compaction），重映射消息 ID/Parts/Blob，保留 compaction metadata 的 `keepID` 重映射，不复制 subagents/background；复制 instruction state/媒体 blob；`fork_session_id`/`fork_boundary` 存列；支持 `SessionForked` 事件与 hook | **采用** `before/through` 边界、仅复制活动/已收敛历史、不复制子代理与后台、指令/配置基线继承、血缘列；**不采用**复制父 compaction metadata（本项目从完整消息重建上下文） |
| codex | `c38deaad74` | 高 | `codex-rs/app-server-protocol/src/protocol/v2/thread.rs:610-725`；`app-server/tests/suite/v2/thread_fork.rs:153-340,341-617,789-1132,1139-1365`；`rollout/src/{recorder.rs,metadata.rs}` | `ThreadForkParams` 支持 `last_turn_id`（含）/`before_turn_id`（不含，互斥）、`exclude_turns`、`model`、`model_provider`、`service_tier`、`cwd`、`runtime_workspace_roots`、`approval_policy`、`approvals_reviewer`、`sandbox`、`permissions`、`config`、instructions；保留 approvals reviewer/permission profile 及覆盖；不能 fork 进行中 turn；fork 时不发出 turn；active goal 继承但延迟到下一个显式 turn；rollout `forked_from_id`/ordinal 记录血缘 | **采用**安全边界（禁止切进行中 turn）、配置/权限覆盖、血缘与 ordinal、复制审批/权限语义、active goal 不自动执行；**不采用**复制 active goal 并延迟（本产品默认 Goal 留原会话，避免双预算） |
| openclaude | `02223d95c6` | 高 | `src/entrypoints/sdk/sessions.ts:485-680`；`tests/sdk/session-functions.test.ts:45-125,343-380`；`tests/sdk/sdk-code-mode-transcript.test.ts:214-235` | `forkSessionImpl` 读取 JSONL，过滤 sidechain/code-mode，按 `upToMessageId` 截断（含该消息）；新 UUID 重映射并重建 `parentUuid`；复制 metadata（title/tag）但改 sessionId；每条消息写 `forkedFrom {sessionId, messageUuid}`；保留 code-mode 标记；**fork 不带 undo/file-history 快照**；`0o600` 权限写文件 | **采用**UUID 重映射/parent 链重建、metadata/标题/标签复制、`forkedFrom` 血缘、fork 无历史文件快照、文件权限；**不采用**JSONL 双文件写（本项目 SQLite 单事务） |
| qwen-code | `b41dd7011d` | 高 | `packages/core/src/services/sessionService.ts:6450-6810`；`session-fork-record-remap.ts`；`session-fork-recovery.test.ts`；`session-attribution-sidecar.test.ts:631-900` | `forkSession(source, newId, {atRecordId,title,source})`：重建当前活动链而非复制弃用分支；`atRecordId` 作为 branch point 并截断原始记录；过滤会伪造来源的 system 元数据；重写 `parentUuid`/promptId/artifactId；显式复制并 remap 文件历史快照与备份；staged 写入 + 原子替换；支持嵌套 fork；title sidecar | **采用**活动血统重建（不回退分支）、branch point 校验、来源元数据过滤、artifact/快照 remap 思想、staged 原子发布、嵌套 fork；**不采用**把文件历史快照直接复制到 fork（本产品 fork base 只引用边界快照） |
| claude-code | `ff48a07d37` | 高 | `CHANGELOG.md:459,473,608,7192,8082,8325,8935,8997,10825`；`mods/types/claude-code.d.ts:14259,19303` | `/fork`/`--fork-session` 复制对话；Goal 留在原会话（副本可另设 goal）；保留 permission mode；`/fork` 使用独立 worktree；保留 fork lineage（含 compaction 后）；不覆盖源 plan 文件；支持从已 fork/后台会话再 fork；有 fork 失败/回滚修复 | **采用**Goal 不复制、权限模式继承、可选独立 worktree、lineage 持久、fork-of-fork；**不采用**依赖闭源实现细节（仅 changelog/types 证据） |
| minimax-code | `83d6ef829e` | 高 | `packages/local-runtime-v2/src/application/session/conversation-fork-service.ts`；`conversation-mutation-workflow.ts:181,734-790`；`packages/protocol/src/local.ts:490-545`；`conversation-mutation-workflow.ts:190-282` | fork 与 rewind/edit 共用 mutation workflow；支持历史边界、`forkOriginMessageId`/`sourceDisplayMessageId`、可选 `createIsolatedWorktree`、`rewindTargetWorkspace`、display/history revision 同步、请求幂等/恢复 | **采用**统一会话 mutation 服务、边界/来源信息、隔离 worktree 选项、请求幂等与失败恢复；**不采用**display revision 双轨（本项目单真相源 + 事件投影） |
| deepseek-harness | `e018ed8b99` | 高 | `packages/core/session/src/fork.ts:1-40`；`session-persistence-jsonl/src/index.ts:473-545`；`session-format-v3-to-v4/tests/interrupted-turn.spec.ts`；`core/agent-loop/tests/resume.spec.ts:590-631` | `buildForkSeed(events, boundary)` 复制包含式事件前缀；对源仍未闭合的 turn 追加 `forked` closer（不伪造工具结果，要求模型判断是否重试）；fork header 记录继承前缀长度；fork 不恢复父级未决 claim；队列可继承但未决 claim 不继承 | **采用**fork 边界只取已提交前缀、对未完成 turn 明确拒绝或标记、fork 不继承未决 claim；**不采用**把 fork 当作可继续未完成 turn 的修复机制（本产品要求源会话空闲/边界自洽） |
| rig | `96958b725c` | 高 | `crates/rig-ecs/src/fork.rs:1-160,186-348`；`crates/rig-ecs/src/session_log.rs:42-120,217-280` | `ForkAgent` 从 `agent` 日志复制到 turn 边界（`through` 消息若为 user 消息则落在其之前）；支持精确 resting checkpoint fork；保存组件按 `Copy/Reset/Never` 规则复制；Fork 继承连接与 prompt cache key、记录 `ForkedFrom`（最近祖先优先）与 `ForkBase`（源 lineage + last_included_seq）；无 parent；fork 不复制未保存改动? 会先保存 | **采用**turn 边界截断、组件复制策略（配置 Copy/Reset/Never）、`ForkBase` 前缀校验、血缘祖先链、连接/缓存标识继承；**不采用**ECS 组件模型 |
| pi | `a6f957f279` | 高 | `packages/coding-agent/src/core/agent-session-runtime.ts:174-380`；`core/session-manager.ts:1682-1735,1863-1910`；`core/messages.ts:19-115`；`modes/rpc/rpc-types.ts:62-64,200-205` | 支持 `/fork`、按用户消息选择 fork；`createBranchedSession(targetLeafId)` 生成活动分支；`session_before_fork` 扩展钩子可 veto/改写；fork 记录 `parentSession`；branch summary 保留；fork 需已保存会话 | **采用**fork 事件 hook/veto、记录 parentSession、仅从已保存/已提交历史 fork、branch summary；**不采用**fork 整个树（本产品线性活动链） |
| openhands | `d013c64a6b` | 高 | `src/api/conversation-service/agent-server-conversation-service.api.ts:1690-1740`；`src/hooks/mutation/use-fork-conversation.ts:96-185`；`src/components/features/chat/queued-messages.tsx` | `forkConversation(source, from_event_id, title?)` 复制到包含 `from_event_id` 的事件历史；`getEventParentId` 用于在该事件之前分叉；仅本地 agent-server 支持；复制 client-side metadata（repo/branch/workspace/profile/plugins）；自动标题带 `(branch)` | **采用**包含/之前边界映射、标题默认值、client metadata/配置继承、fork UI 状态提示；**不采用**仅客户端保存 metadata、云端不支持 |
| cline | `9989d14323` | 中 | `sdk/packages/core/src/session/fork-metadata.ts:1-35`；`session/session-versioning-service.test.ts:166`；`hooks/checkpoint-hooks.test.ts:388-420` | fork metadata 记录 `forkedFromSessionId`/`forkedAt`/`source`/`beforeRunCount`，从 checkpoint 元数据派生；编辑式 session fork 先恢复 workspace；subagent 不创建 checkpoint | **采用** fork 元数据结构与“fork 基线检查点”思想；**不采用**`beforeRunCount` 式弱边界（本产品用消息边界 + 活动链） |
| grok-build | `2bdd1d6a63` | 中 | `crates/codegen/xai-grok-workspace/src/handle.rs:2954-3050` | `fork_session` 需要显式 `parent_session_id`，用于子代理 fork；克隆父 tool config/env，fork 预算 `max_depth` 递减；不是顶层用户会话 fork | **采用**子代理 fork 复制 tool config/env 的边界；**不采用**作为顶层会话 fork 主实现 |
| gemini-cli | `65067659da` | 低 | `packages/core/src` 检索 `fork`/`session fork` | 未发现独立会话分叉 API/服务端契约；有 checkpoint restore | 已检查，排除为 fork 依据 |
| aider | `5dc9490bb3` | 低 | `aider/commands.py`、`aider/coders/` 检索 `fork` | 仅 Git 分支/历史，无会话 fork | 已检查，排除 |
| crush | `815e0190c7` | 低 | `internal/` 检索 `fork` | 未发现会话 fork；有压缩摘要 checkpoint | 已检查，排除 |
| goose | `bdaead1654` | 低 | 历史残留目录；`docs/references/agent-projects.md` 已移出参考集 | 不作为选型权重 | 已排除 |
| system-prompts-leaks | `b805324127` | 无 | 提示词语料目录 | 无会话分叉实现 | 已排除 |

## 3. 网络检索记录

检索日期：2026-12-30。`web_search` 不可用，使用实际 HTTP；GitHub API 403，提交使用 `git ls-remote`。

| 日期 | 查询词/目的 | 来源 URL/文献 | 版本/提交/年份 | 关键结论 | 用于决策 |
|---|---|---|---|---|---|
| 2026-12-30 | LangGraph 时间旅行与 Fork | `https://docs.langchain.com/oss/python/langgraph/use-time-travel.md`（HTTP 200，13,245 bytes）；`.../persistence`（HTTP 200，282,693 bytes） | LangGraph 1.3.6；文档日期 2026-09-23 | Fork 在旧 checkpoint 上 `update_state` 创建新分支，原执行历史保持完整；Replay 会重新执行后续节点（含 LLM/API/interrupt）；子图 checkpoint 可独立分叉；fork 不应改变源 | **采用**不可变源历史 + 新会话/新分支、保留源不变、fork 后旧节点可能再次执行（需谨慎工作区/副作用）；**不采用**用 graph checkpoint 直接替代对话/文件模型 |
| 2026-12-30 | OpenAI Agents SDK sessions 分支与共享 | `https://openai.github.io/openai-agents-python/sessions/`（HTTP 200，217,679 bytes） | openai-agents 0.30.0 | `AdvancedSQLiteSession` 每个新实例从 main branch 开始，可通过 `branch_id` + `switch_to_branch` 进入其他分支；不同 Agent 可共享同一 session 历史；没有完整会话元数据/工作区 fork API | **采用**分支 ID 与显式切换语义、源历史不可变；**不采用**仅靠 session 共享作为 fork（缺少 session 元数据/血缘/待办/工作区） |
| 2026-12-30 | AgentScope 状态/会话 | `https://doc.agentscope.io/tutorial/task_state.html`（HTTP 200，58,602 bytes） | AgentScope 2.0.13 文档线 | `StateModule`/`JSONSession` 可按 session ID 保存/加载整份状态；没有 fork/branch/血缘概念 | 外部对照：整份状态快照可保存，但不提供分支语义；不采用 |
| 2026-12-30 | PydanticAI 元数据 | `https://pypi.org/pypi/pydantic-ai/json` | 2.85.0；MIT | 作为候选池记录；本轮未做源码级分叉对比 | 记录候选与排除 |
| 2026-12-30 | OpenCode 官方文档 | `https://opencode.ai/docs/`（HTTP 200，52,817 bytes） | 2026-12-30 文档 | 会话/fork 行为以本地 `packages/core` 源码与 `specs/v2/session.md` 为准 | 外部对照 |
| 2026-12-30 | 外部框架最新提交 | `git ls-remote`：AgentScope/LangGraph/OpenAI Agents SDK/rig/PydanticAI | 见前文提交表 | 版本审计基线 | 调研记录 |
| 2026-12-30 | ReAct / CoALA / AI Agents That Matter | `https://arxiv.org/abs/2210.03629`、`.../2309.02427`、`.../2407.01502`（HTTP 200） | 2022 / 2023 / 2024 | 轨迹共享/情节记忆复制/可复现同起点分支 | 理论映射 |
| 2026-12-30 | 现有依赖版本 | `https://crates.io/api/v1/crates/sea-orm`、`.../uuid`、`.../serde_json` | sea-orm 2.0.4；uuid 1.30.0；serde_json 1.0.157 | 不新增依赖；事务、ID、JSON 序列化复用现有库 | 组件矩阵 |

## 4. 外部 Agent 框架对比

| 框架/项目 | 版本/提交 | 架构与机制 | 依赖/组件 | 优势 | 代价/风险 | 对 OpenCreative 的适配性 |
|---|---|---|---|---|---|---|
| LangGraph | 1.3.6；`8f0eb9294b` | 从旧 checkpoint `update_state` 创建 fork 分支，原历史不变；子图有独立 checkpoint；replay 重执行后续节点 | Python/TS；MIT | 分支/不可变历史语义清晰；源不被修改 | 无工作区/元数据/审批配置 fork；图节点重执行可能触发外部副作用 | 高（边界/不可变原则）；不引入运行时 |
| OpenAI Agents SDK | 0.30.0；`528f409c85` | `AdvancedSQLiteSession` 支持 branch ID/切换；不同 Agent 共享 session；session 存对话历史 | Python；MIT | 分支隔离、历史共享概念清楚 | 无完整会话 fork（标题/血缘/待办/配置/工作区） | 中：借鉴 branch ID；需要本项目完整领域模型 |
| AgentScope | 2.0.13；`818e574b50` | `StateModule`/`JSONSession` 整份状态存取 | Python；Apache-2.0 | 会话状态可整体保存/恢复 | 无 fork/branch/血缘；整份复制不适合增量消息/大历史 | 低：仅作状态序列化对照 |
| rig-core | 本地 `96958b725c`；上游 `55796a73bc` | `ForkAgent` 在 turn 边界复制日志；组件 Copy/Reset/Never；`ForkBase`/`ForkedFrom`；复制连接/缓存键 | Rust；MIT | 保存组件策略、前缀校验、祖先链、连接继承 | ECS 模型不复制；无工作区/配置表 | 高（组件复制策略与血缘参考） |
| PydanticAI | 2.85.0；`ef5b3405d6` | 仅元数据核对；未纳入源码级 fork 对比 | Python；MIT | — | 未找到直接对应完整会话 fork 的公开机制 | 低（排除记录） |

## 5. 理论基础、论文与标准映射

| 论文/标准/报告 | 作者/机构/年份 | 核心结论 | 落地映射 | 不适用边界 |
|---|---|---|---|---|
| ReAct（arXiv:2210.03629） | Yao 等，2022 | 轨迹由行动/观察组成，截断必须保持配对 | fork 边界校验 tool_call/tool_result 配对；禁止在未闭合工具步骤中间截断 | 不规定会话元数据/工作区 |
| CoALA（arXiv:2309.02427） | Sumers 等，2023 | 工作记忆/情节记忆分层，记忆可按分支复制 | 复制对话情节记忆（消息）、待办；不复制运行态 Goal/队列/后台工作等执行状态 | 不提供 fork 事务/存储 |
| AI Agents That Matter（arXiv:2407.01502） | Kapoor 等，2024 | 同起点对照实验需要可复现、隔离的实验分支 | 支持从同一历史边界创建多个独立 fork；保留 source/boundary 血缘，避免污染源会话 | 不规定具体消息 ID 重映射策略 |
| LangGraph Time Travel 文档（2026） | LangChain，2026 | Fork 从旧 checkpoint 新建分支，原历史保持完整；Replay 会重新执行后续节点 | 源会话保持不可变；fork 新会话仅引用前缀；fork 后工作区隔离可选，避免源/副本互相干扰 | 官方文档面向图状态，不是本地 Agent 会话模型 |

## 6. 候选开源组件成熟度矩阵

本主题不新增第三方依赖；候选为事务/复制实现路径与参考项目模式。

| 候选 | 版本 | 许可证 | stars/下载量/生产采用 | 最近 release/commit | 维护与安全 | 功能/协议覆盖 | 测试/文档 | 适配性 | 参考 Agent 采用 | 结论 |
|---|---|---|---|---|---|---|---|---|---|---|
| SeaORM 2 事务 + 仓储复制（现有） | sea-orm 2.0.4 | MIT OR Apache-2.0 | 33.1M 下载；项目生产使用 | 2026-09-27 | 维护活跃；SQLite 单写者事务可靠 | 完整事务/查询；复制编排需领域实现 | 成熟 | 高（与 DDD/事件同事务） | OpenCode/MiniMax/Qwen 自建事务复制 | **采用（默认）** |
| SQLite `ATTACH`/`INSERT SELECT` 原生复制 | 随 SQLite | Public Domain | 极高 | 随系统 | 需手写 SQL，违反统一 SeaORM/仓储分层；跨 ID 重映射需逐行 | 复制快但 ID/parent/tool 校验难 | — | 低 | 未见参考 Agent 采用 | **拒绝** |
| JSONL 全文件复制（OpenClaude/Qwen 风格） | 参考实现 | 参考项目许可证 | 参考实现 | 2026-12 | 文件原子替换可做，但本项目 SQLite 为唯一真相源 | 复制元数据/文本快，但无法保证与 SQLite/事件同事务 | 参考测试成熟 | 低（双真相源、跨端不一致） | 是 | **不采用** |
| 事件日志 fork seed（DeepSeek/Codex 风格） | 参考实现 | 参考项目许可证 | 参考实现 | 2026-12 | 前缀共享/不可变强，但本项目消息表不是事件溯源投影 | 需重建消息/待办/索引；与现有仓储模型冲突 | 参考测试成熟 | 中 | 是 | **不采用**为主实现；吸收前缀/血缘 |
| 快照 ref 共享 + 新会话（本方案） | 计划 0.1.0 | 项目许可证 | 新领域服务 | — | 源不可变、零消息复制成本？仍需复制消息行以独立演进 | 事务复制消息/配置/待办；基线 checkpoint 可共享工作区快照 ref | 计划含集成测试 | 高 | Rig/ForkBase 借鉴 | **采用（推荐）** |

自研边界：`SessionForkService` 规划/校验、事务复制编排、来源元数据过滤、配置复制与基线 checkpoint 关联；复用 SeaORM/事件/配置仓储、`uuid`、`serde_json` 与现有 WorktreeManager。

## 7. 方案对比与推荐

### 7.1 备选方案

1. **方案 A（推荐）：完整 `SessionForkService`**
   - 新 `SessionForkBoundary::{End, BeforeMessage, ThroughMessage}`，移除 `up_to_message_id`；边界必须位于活动消息链且前缀工具调用配对自洽。
   - 仅复制活动血统前缀；消息新 UUID 重建 parent 链；保留内容/附件/reasoning/tool_calls/tool_call_id/时间戳。
   - 复制会话作用域配置（含历史/Outbox 审计）与待办（优先边界匹配 checkpoint 快照）；支持 `mode/agent_profile/cwd/model/permission_mode` 覆盖。
   - `Session` 增 `forked_from_session_id`/`forked_from_message_id`/`forked_at_ms` 列；`SessionCreated` 事件记录血缘/边界。
   - `workspace` 支持 `Inherit`（共享 worktree，清理前检查引用）与 `NewWorktree`（可选创建隔离 worktree，DB 失败补偿清理）。
   - 源会话必须空闲、controller 租约有效、非子代理；新会话不自动 claim，controller 为 None；Goal/Task/Cron/Team/后台/Inbox/压缩/事件/运行快照不复制。
   - 为 fork 创建 `fork_base` 检查点（对话锚点 + 边界可用的工作区快照 ref + 待办快照）。
   - 收益：解决全部已知缺陷；与 Codex/OpenClaw/Qwen/OpenCode/Pi/OpenHands 对齐；支持历史边界与工作区隔离。
   - 代价：协议 DTO/表列/服务/配置复制/工作区补偿与测试范围大；需要与 checkpoint/inbox 交互约束。
2. **方案 B：最小增强**
   - 保留 `up_to_message_id`，只加工具配对校验、血缘列、配置复制、空闲/租约校验。
   - 收益：改动较小。
   - 代价：不能表达“在某消息之前 fork”；Worktree 共享风险未解除；无基线检查点/工作区隔离；历史待办不一致。
3. **方案 C：复制全部运行态**
   - 复制 Goal/Task/Cron/Team/Inbox/后台任务/Checkpoint/Compaction。
   - 收益：副本看似完整。
   - 代价：Goal/后台/队列会双执行、双计费；worktree/文件锁冲突；事件/压缩引用旧消息 ID；与 Claude Code/OpenAI 约束冲突；拒绝。

### 7.2 推荐方案

- 推荐：**方案 A**。
- 默认选择：`boundary=End`、`workspace=Inherit`、默认标题 `源标题 (fork)`、不复制 Goal/Inbox/运行态；新会话 controller=None。
- 放弃其他方案的原因：B 仍有边界与工作区缺陷；C 导致多执行与状态撕裂。
- 自研边界：领域规划/事务复制/配置与血缘；不重写事件/ORM/Git worktree 管理。

## 8. 用户确认

- 确认方式：用户已在后续对话中明确确认“全部按推荐方案 A 执行”。
- 确认结果：已确认方案 A（完整 `SessionForkService`、边界枚举、活动血统、配置复制、血缘列、worktree 隔离与 `fork_base` 检查点）。
- 关联 ADR：`docs/adr/0040-session-fork-completion.md`（已接受，扩展/部分取代 ADR-0032）。

## 9. 实现边界、风险与不采纳项

- 协议与持久化：
  - `SessionForkBoundary::{End, BeforeMessage{message_id}, ThroughMessage{message_id}}`；`SessionForkWorkspace::{Inherit, NewWorktree{base_branch?}}`；`SessionForkParams { source_session_id, client_id, lease_epoch, title?, boundary, mode?, agent_profile?, cwd?, model?, permission_mode?, workspace? }`；返回 `SessionCreateResult`。
  - `Session` 增 `forked_from_session_id: Option<String>`、`forked_from_message_id: Option<String>`、`forked_at_ms: Option<u64>`；DB `sessions` 增同名可空列；`SessionCreated` payload 增 `forked_from_session_id`/`forked_from_message_id`/`fork_boundary`。
  - 新增/扩展仓储接口：`SessionRepository::fork_session(plan: ForkSessionPlan)`；`ConfigRepository::copy_scope_values`/写入历史与 Outbox；`WorktreeRepository::is_path_referenced`；`SessionCheckpointRepository::create_fork_base`（若 checkpoint 已落地）。
- 复制矩阵：
  - 复制：会话元数据/覆盖、会话作用域配置、活动消息前缀（新 ID/重建 parent）、待办（checkpoint 快照优先）、worktree 绑定（Inherit 共享/NewWorktree 新建）、fork 基线检查点、`SessionCreated` 血缘事件。
  - 不复制：Controller、Goal、Task 任务板、Cron、Team、后台任务、Inbox、Compaction、RunSnapshot、事件历史、源检查点列表、源文件快照历史（仅复用边界快照作为 fork base）。
- 校验与错误：
  - 源非顶层/不存在、边界不在活动链、前缀工具对不闭合、非法模式/画像/权限/模型/标题 → `INVALID_PARAMS`（源不存在或 controller 不匹配沿用现有 `UNAUTHORIZED`/`SessionNotFound` 映射）。
  - 源有活动 turn → `CONFLICT`；新 worktree 创建失败或 DB 提交失败 → 整体回滚 + 工作区补偿清理；共享 worktree 清理被引用时拒绝。
- 并发/安全：fork 期间获取源会话独占守卫（避免中途插入新消息）；controller 租约校验；复制配置不落明文密钥（配置值仅存 `credential:` 引用）；消息/配置复制不触发模型调用/工具执行；fork 不携带源会话事件订阅游标。
- 与 checkpoint/inbox 的交互：恢复对话后的隐藏消息不属于活动链，不能作为 fork 边界/复制对象；pending inbox 不复制且不阻塞 fork（源仍保留）；fork_base 复用边界 checkpoint 的工作区 ref 时只读共享对象；fork 不自动运行/续跑 Goal。
- 风险：工作区共享导致源/副本并发修改冲突（文档/UI 提示，并提供 `NewWorktree`）；Worktree 创建/清理需补偿而非跨 FS 事务；配置复制需在同一事务内写历史/Outbox 保证审计；大数据量会话复制需分批插入但有界。

## 10. 验收与回归计划

- 新增/重写测试（集中 `crates/oc-core/tests/session_fork.rs` 与 `src/testing/fork/`）：
  1. `End`/`ThroughMessage`/`BeforeMessage` 正确截断；目标为隐藏/已 rewind 消息、目标在非活动分支、工具调用未配对、非法边界 → 拒绝并整体回滚。
  2. 消息 ID 全部新建、parent 链自洽、内容/附件/reasoning/tool_calls/tool_call_id/时间戳保留；源会话不被修改；fork-of-fork 血缘链正确。
  3. 血缘列与 `SessionCreated` payload；默认/自定义/空标题；空会话/首条消息前边界；子代理拒绝；controller 校验；活动 turn `CONFLICT`。
  4. 会话作用域配置复制 + `model`/`permission_mode`/`mode`/`agent_profile`/`cwd` 覆盖；非法覆盖拒绝；配置历史/Outbox 同事务；不泄露秘密。
  5. 待办来自边界匹配 checkpoint 快照/当前回退；不复制 Goal/Task/Cron/Team/后台/Inbox/Compaction/事件/RunSnapshot；fork 不自动开始 turn。
  6. Worktree `Inherit` 共享引用与清理保护；`NewWorktree` 创建、绑定、DB 失败后清理；`cwd` 越界/不存在拒绝。
  7. `fork_base` 检查点（有边界快照时共享 ref、无快照时仅对话基线）；与 checkpoint restore 后的活动链/隐藏消息联动。
  8. 协议 schema 重新生成与 `--check`；全量回归与文档索引同步。
