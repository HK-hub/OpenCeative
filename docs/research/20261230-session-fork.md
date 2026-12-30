# 调研与决策：会话分叉（Session Fork）

> 更新提示（2026-12-30）：本记录为基线调研，其中对 OpenClaude 的判断、边界能力与工作区处理的结论已被 `docs/research/20261230-session-fork-completion.md` 纠正/扩展；后续实施以新调研记录、设计 31 与 ADR-0040 为准，本文件仅保留为 ADR-0032 的历史依据。

- 日期：2026-12-30
- 关联设计：`docs/design/harness/23-会话分叉（Session Fork）.md`
- 关联 ADR：`docs/adr/0032-session-fork.md`
- 关联规则：`AGENTS.md` 第 9、10 节、`docs/rules/reference-research.md`
- 用户要求：持续评估 OpenCreative Harness 与主流 Agent 的差距并补齐功能，循环迭代至调研细节对齐。

## 1. 问题与约束

- 问题：OpenCreative 已支持子代理 fork 上下文（`fork_context`），但顶层会话没有分叉能力；主流 Agent（Claude Code `--fork-session`/SDK `forkSession()`、Codex `thread/fork`、OpenCode `session.fork`/`fork_session_id`、Qwen Code `forkSession`）均支持“基于现有会话创建新分支并继承历史消息”，用于对比不同方案、试验高风险改动而不污染原会话。
- 目标：新增 `session.fork` RPC，事务内创建新会话并复制会话元数据/全部消息/待办/worktree 绑定；通过 `SessionCreated` 事件记录 `forked_from_session_id` 血缘；要求源会话 controller 租赁；子代理会话禁止分叉；不复制 Goal/任务板/Cron/后台任务/团队/压缩记录/事件历史（与原会话解耦）。
- 约束：不新增依赖/配置种子/数据库表列；`PROTOCOL_VERSION` 保持 `0.1.0`，协议 schema 重新生成；多语句写必须在同一事务；生产文件 ≤400 行、一文件一职责；测试集中 `tests/`；中文注释/文档。

## 2. 本地参考 Agent 全量调研

快照日期：2026-12-30。

| 项目 | 提交号 | 相关性 | 证据路径 | 设计模式/行为 | 采用与否 |
|---|---|---|---|---|---|
| claude-code | `ff48a07` | 高 | `CHANGELOG.md:459`（VS Code/Agent SDK `forkSession()` 长消息后丢消息修复）、`:473`（`--fork-session` 复制时 goal 留在原会话，副本可重新设置）、`:608`（`/fork`/`--fork-session`）、`:8997`（compaction 后保留 fork 血缘）、`:13033`（自定义 session id） | fork 复制历史但运行态（goal）留在原会话；保留 lineage；支持自定义标题/ID；SDK 与 CLI 同语义 | **采用**：复制消息但不复制 goal/运行态；记录血缘；支持自定义标题 |
| codex | `c38deaa` | 高 | `codex-rs/app-server/src/request_processors/thread_processor.rs:713,5645`（`thread_fork`/`thread_fork_inner`、`ThreadForkParams`、`excludeTurns` 等）；`thread_fork_goal.rs`（`inherit_thread_goal_snapshot`） | app-server 提供 thread/fork 请求，参数控制分页/排除轮次；goal 有独立继承逻辑 | **采用**：独立 fork 请求参数与 controller 校验。**不采用**：分页排除轮次与 goal 继承（本项目 fork 副本不继承 goal，参照 Claude Code 行为） |
| opencode | `b12e47f1` | 高 | `packages/core/src/session/projector.ts:189`（`fork_session_id = event.data.parentID`）、`session/transfer.ts:173`、`session/info.ts:20-22`（fork metadata：`sessionID`/boundary）、`session/message-updater.ts:495`（`session.forked` 事件）、`session/sql.ts:41` | 会话表保存 `fork_session_id`/`fork_boundary`，投影层维护 fork 元数据，事件 `session.forked` | **采用**：血缘写入事件（本项目用 `SessionCreated` payload `forked_from_session_id`，避免新增表列）；**不采用**：`fork_boundary` 部分边界截断（后续可扩展 `up_to_message_id`） |
| qwen-code | `b41dd701` | 高 | `packages/core/src/managed-runtime/managed-session-metadata.test.ts:952`（`sessionService.forkSession(sessionId, forkedId)`）、`config/config-automatic-memory.test.ts:210` | 会话服务提供 `forkSession(source, target)`，复制会话并产生新 ID | **采用**：服务层/RPC 统一 fork 入口；**不采用**：外部指定 session ID（本项目由服务端生成 UUID） |
| deepseek-harness | `e018ed8b` | 中 | `packages/goal`、`packages/sdk/server` 检索 | 未发现顶层会话 fork 专用实现；goal/fork 仅影响 goal 激活 | 已检查排除（无顶层会话 fork 实现） |
| grok-build | `2bdd1d6` | 中 | `xai-grok-shell/src/session` 检索 | 未发现对应会话分叉实现 | 已检查排除 |
| minimax-code | `83d6ef8` | 低 | `packages/agent-modules` 检索 | 未发现会话分叉实现 | 已检查排除 |
| openclaude | `02223d9` | 低 | `src/` 检索 | 未发现独立会话分叉服务（继承 Claude Code CLI 语义） | 已检查排除 |
| rig | `96958b7` | 低 | `corpus/base/src` 检索 | 未发现会话分叉插件 | 已检查排除 |
| pi / crush / cline / gemini-cli / aider / goose / openhands / system-prompts-leaks | 见快照 | 低 | 各仓检索 `fork`/`session fork` | 无与本批直接对应的一等实现或仅提示词语料 | 已检查排除 |

## 3. 网络检索记录

检索日期 2026-12-30；`web_search` 不可用，使用 `Invoke-WebRequest` 抓取。

| 日期 | 查询/目的 | 来源 | 结论 |
|---|---|---|---|
| 2026-12-30 | 会话分叉行为对照（外部框架） | `https://raw.githubusercontent.com/agentscope-ai/agentscope/main/README.md`、`https://raw.githubusercontent.com/langchain-ai/langgraph/main/README.md`、`https://raw.githubusercontent.com/openai/openai-agents-python/main/README.md`、`https://raw.githubusercontent.com/pydantic/pydantic-ai/main/README.md`（均 HTTP 200） | 主流框架普遍强调 checkpoint/持久执行与可恢复状态；fork 是会话状态分支的工程补充；无统一跨框架协议 |
| 2026-12-30 | ReAct / CoALA 理论基础 | `https://arxiv.org/abs/2210.03629`、`https://arxiv.org/abs/2309.02427`（HTTP 200） | 轨迹（观察历史）是后续决策输入；fork 继承轨迹以复用历史上下文，同时保持新会话独立 |
| 2026-12-30 | AI Agents That Matter | `https://arxiv.org/abs/2407.01502`（HTTP 200） | 可复现/可对比实验需要“同一起点分支”；fork 支持并行实验而不污染原始轨迹 |
| 2026-12-30 | Claude Code / Codex 官方文档抓取 | `https://code.claude.com/docs/en/*`、`https://developers.openai.com/codex/*` | 本次 TLS 抓取失败（EOF/0 bytes）；改用本地 `references/claude-code/CHANGELOG.md` 与 `references/codex` 源码证据 |

## 4. 外部 Agent 框架对比

| 框架 | 机制 | 结论 |
|---|---|---|
| rig-core | Session 资源/插件化事件，无内建 fork RPC | 本项目在协议/RPC 层补 `session.fork`，与 rig 的会话资源思路兼容 |
| AgentScope | Session/状态服务、SOP | 无直接 fork 语义；本项目 fork 仅复制消息与待办，不复制长流程运行态 |
| LangGraph | checkpoint/thread 分支 | 图状态可分支；本项目以会话行 + 消息复制实现等价“分支起点” |
| OpenAI Agents SDK / PydanticAI / 其他 | Runner/durable execution | 无 fork 协议；作为“不引入额外框架”旁证 |

## 5. 理论基础与标准映射

| 来源 | 核心结论 | 落地映射 |
|---|---|---|
| ReAct（arXiv:2210.03629） | 轨迹观察驱动下一步决策 | fork 复制历史消息/工具调用，作为副本的初始观察轨迹 |
| CoALA（arXiv:2309.02427） | 工作记忆/情节记忆分层 | 情节记忆（消息、待办）复制；运行态（goal/任务板/cron/team）不复制，保持新会话干净起点 |
| AI Agents That Matter（arXiv:2407.01502） | 可复现、可对比实验 | 同一源会话分叉多个副本做方案对比，互不影响 |
| JSON-RPC 2.0 / 本仓协议规范 | 稳定 method + 类型化参数 + 可关联 id | `session.fork` 采用 `SessionForkParams` → `SessionCreateResult`，controller 校验 |

## 6. 候选开源组件成熟度矩阵

无新增依赖：复用 `sea-orm` 事务/实体、`uuid`、`serde_json`、现有 `SessionRepository`/`SqliteConn`/`append_event_in_connection`。不引入图数据库/会话分支库（本项目 SQLite 单写者 + 事务即可满足）。

## 7. 方案对比与推荐

1. **方案 A（推荐）：事务内复制消息/待办/worktree + 血缘事件 + controller 校验**
   - 新增 `session.fork` RPC 与 `SessionRepository::fork_session`；新会话继承 project/mode/agent_profile/cwd/worktree；消息新 ID 重建 parent 链并保留 role/content/attachments/reasoning/tool_calls/tool_call_id/时间戳；支持可选 `up_to_message_id` 分叉边界（含该消息，对齐 OpenCode `fork_boundary`）；待办按位置复制；`SessionCreated` payload 记录 `forked_from_session_id`；不复制 goal/tasks/cron/background/team/compaction/events；子代理会话禁止分叉。
   - 收益：完整、事务原子、无新表/列/依赖/配置；与 Claude/Codex/OpenCode 行为对齐。
   - 代价：暂不支持分页/排除轮次；可选 `up_to_message_id` 已覆盖常见截断分叉场景。
2. **方案 B：复制全部运行态（goal/任务板/cron/团队）**
   - 收益：副本与源几乎一致。
   - 代价：运行态引用（后台进程、cron 调度、团队邮箱）跨会话共享导致状态撕裂/双写；Claude Code 明确 goal 留在原会话，与本方案冲突；不推荐。
3. **方案 C：仅客户端本地复制消息（无后端 RPC）**
   - 收益：无后端改动。
   - 代价：无法保证事务一致、工具调用/待办/血缘不完整，TUI/SDK/桌面端各自实现重复逻辑，不满足产品定位。

**推荐方案 A**。自研边界仅消息/待办复制编排与标题校验（复用现有 ORM/事件基础设施）。

## 8. 用户确认

- 当前会话处于 Default 模式，选项式 `request_user_input` 不可用（历史已记录）；用户明确要求“评估差距、补齐功能、循环迭代”，按规则记录原因并采用推荐方案 A。

## 9. 实现边界与风险

- 目标：协议 `SessionForkParams`/`methods::SESSION_FORK`、DDD `SessionRepository::fork_session`、`SqliteSessionRepository` + `repositories/session_fork.rs`（事务/消息/待办/worktree/事件）、RPC `handle_session_fork`（controller 校验、标题校验、错误映射）、schema 重新生成、测试 `tests/session_fork.rs`。
- 非目标：分页/排除轮次分叉；复制 goal/任务板/cron/后台/团队/压缩记录/事件历史；分叉子代理会话；新数据库列。
- 风险：消息 parent 链需按旧→新映射重建（已按 rowid 顺序映射，缺失父节点回退上一新消息）；标题长度上限 200；子代理会话拒绝分叉；分叉后两会话独立（消息/待办互不影响）；无新依赖与协议版本变更（保持 `0.1.0`）。

## 10. 验收与回归

- `tests/session_fork.rs`：controller 过期拒绝；默认标题 `源标题 (fork)`；消息数量/角色/内容/tool_calls/tool_call_id 一致且 ID 全新；待办一致；`SessionCreated` 血缘事件 payload；空标题拒绝、自定义标题生效；子代理会话分叉返回 INVALID_PARAMS；fork 保留 worktree 绑定；副本继续对话不影响源会话；`up_to_message_id` 边界截断与非法边界回滚。
- 全量门禁：`cargo fmt --all -- --check`、`cargo xtask schema` + `--check`、`cargo clippy --workspace --all-targets --offline -- -D warnings`、`cargo doc --workspace --no-deps --offline`、`cargo test --workspace --offline --exclude oc-sandbox-native`。
