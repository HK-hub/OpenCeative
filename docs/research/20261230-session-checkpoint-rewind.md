# 调研与决策：会话检查点、工作区快照与回滚（Checkpoint / Rewind）

- 日期：2026-12-30
- 关联需求/ADR/设计：`docs/adr/0038-session-checkpoint-rewind.md`、`docs/design/harness/29-会话检查点与回滚.md`
- 关联规则：`AGENTS.md` 第 9、10 节、`docs/rules/reference-research.md`
- 调研结论：**采用“Git 影子对象库快照 + 会话时间线头指针 + 压缩血统过滤 + 恢复操作日志”方案**。默认在每次 turn 开始前捕获工作区快照并写一条检查点，检查点同时保存对话锚点与待办快照；恢复支持“仅对话 / 仅文件 / 两者 / 待办”选择，写文件前自动生成安全快照，文件恢复用隔离的 Git 对象库，绝不触碰用户项目 `.git`；未完成恢复通过持久化操作日志在重启后识别，恢复可幂等重试。

## 1. 问题与约束

- 当前系统没有独立 checkpoint 体系：`run_snapshots` 只是 turn 执行恢复快照（用于崩溃后终止未完成 run），`compactions` 只保存上下文摘要，不能恢复工作区或对话历史。
- 用户要求完整会话检查点/恢复机制：既能回退对话，也能回退文件，且异常退出/重启后仍可恢复。现有消息模型是追加式（`messages` 外键、`parent_id` 线性链），不应物理删除历史；`compaction` 记录与消息引用需要正确处理回退后的可见性。
- 约束：SQLite 是真相源，SeaORM 2 + DDD，单基线；所有 SQL 在仓储实现；文件快照属于 Core 基础设施适配器，不允许工具直接调用 `std::fs` 绕过端口；`oc-agent` 保持纯状态机；工作区可能不是 Git 仓库，也不能假设用户允许修改其 `.git`；Windows/macOS/Linux 都要可运行；快照必须有文件数/单文件/总量预算，且不能对根目录、用户 home 或包含应用数据的目录做无界快照。
- 已知现状：`messages` 仅有 `parent_id` 线性链；`append_message` 用行号最大消息作为父节点；`list_messages` 返回全部消息；没有压缩记录与对话分支的关联；没有 checkpoint 表/端口/RPC。

## 2. 本地参考 Agent 全量调研

快照日期：2026-12-30。

| 项目 | 提交号 | 相关性 | 证据路径 | 设计模式/算法/结论 | 采用/不采用 |
|---|---|---|---|---|---|
| opencode | `b12e47f12d` | 高 | `packages/core/src/snapshot.ts:90-251`；`packages/core/src/session/revert.ts:18-125`；`specs/v2/session.md:7-27,96-116` | 隔离 Git 目录存放在全局 data 下（不污染源仓 `.git`）；按 tree 捕获；单文件未跟踪 2MiB 上限；按 assistant 消息的 snapshot.start/files 规划按文件恢复；stage/clear/commit 语义；跳过 home/root/数据目录；快照默认开启但有 `tooBroad` 防护 | **采用**隔离 Git 对象库、按边界规划文件恢复、宽目录防护、stage/clear/commit 可撤销思路；**采用**快照与消息边界绑定；**不采用**“必须源项目是 Git 仓库”的硬限制 |
| cline | `9989d14323` | 高 | `sdk/packages/core/src/hooks/checkpoint-hooks.ts:500-650`；`sdk/packages/core/src/session/checkpoint-restore.ts:1-220,220-420`；`sdk/packages/core/src/session/checkpoint-diff.ts`；`docs/core-workflows/checkpoints.mdx` | 影子 Git 仓；每轮/每次工具后生成 stash 兼容的三父提交（含 untracked）；私有 refs 避免污染用户 `git stash list`；恢复前用临时 stash + 私有 ref 做事务，失败 rollback；分支 HEAD 移动或新增提交时拒绝覆盖；支持 Restore Files/Task/Files & Task；恢复按 user run 截断对话 | **采用**私有 ref 隔离、恢复前安全快照/事务回滚、分支移动保护、文件/对话/两者三模式、按 run 边界截断；**不采用**直接使用用户项目 Git 仓作为快照仓库 |
| grok-build | `2bdd1d6a63` | 高 | `crates/codegen/xai-grok-workspace/src/session/checkpoint.rs:1-220`；`.../checkpoint_store.rs:1-280`；`.../file_state.rs`；`.../git.rs`；`.../handle.rs:2954+` | 以 prompt_index 为键的 rewind checkpoint，组合文件系统 rewind point、hunk delta、可选 git HEAD/index；可选磁盘镜像；保留上限 64；写入 temp+rename 防撕裂；启动/恢复时 rehydrate；只对允许事件做捕获 | **采用**多域恢复（文件/差异/仓库状态）的分层思想、保留上限、临时文件原子写、重启 rehydrate；**不采用**把 checkpoint 放在用户工作区 `.grok` 下（应放应用数据目录，避免被快照/提交） |
| openclaude | `02223d95c6` | 高 | `src/utils/fileHistory.ts:1-360,360-660`；`src/entrypoints/sdk/query.ts:940-1015`；`entrypoints/sdk/sessions.ts:507-540` | 按消息 UUID 维护 `FileHistorySnapshot`；每次编辑前备份旧内容；`null` 表示当时文件不存在；`MAX_SNAPSHOTS=100`；按 stat/内容判断是否需要恢复；`fileHistoryRewind` 仅操作受影响文件；SDK `rewindFiles`；fork 不带 undo history | **采用**按消息 UUID 绑定快照、`null` 标记文件不存在、内容/元数据比较、恢复前预检差异、上限控制；**不采用**仅记录被编辑文件（无法恢复工具/命令造成的工作区变化） |
| qwen-code | `b41dd7011d` | 高 | `packages/core/src/services/file-rewind.ts`、`file-rewind.test.ts`；`packages/core/src/services/sessionService.ts:6450-6800`；`chatRecordingService.ts` branch checkpoint | 文件回滚服务支持跨 checkpoint 前后跳转、跳过不一致文件、保留外部修改；fork 时重建活动分支、remap 文件历史快照和备份；`branch_checkpoint` 持久化 | **采用**跳转幂等、失败文件显式报告、外部修改保护；**不采用**仅依赖 JSONL 旁路快照（应以 SQLite + 隔离对象库为主） |
| minimax-code | `83d6ef829e` | 高 | `packages/local-runtime-v2/src/application/session/conversation-mutation-workflow.ts:181-282`；`conversation-rewind-edit-service.ts:190-600`；`packages/local-runtime/src/turns/diff-rewind.ts`、`diff-rewind-files.ts`；`local-runtime/src/persistence/db.ts:812-830` | 支持按 `userMessageId` 预览和回滚；可选 `rewindTurnDiff` 恢复 turn 文件差异；turn diff 操作表持久化 `operation_id` 与 receipt；失败可恢复/重试；回滚后清理被丢弃 turn 的 todo/时长；重做/编辑历史 | **采用**持久化恢复操作日志、预检/确认、turn 边界、todo 清理；**不采用**其复杂的 display/history revision 双轨（本项目管理追加式消息） |
| claude-code | `ff48a07d37` | 高 | `CHANGELOG.md:153-200,556-557,665,737,988,1993-1994,2419,2549,2984,3436,3707,4142,7192`；`mods/types/claude-code.d.ts:19303` | `/rewind` 可恢复对话/代码、保留 permission mode、处理 compaction/子代理/后台任务/队列交互；文件备份权限保护；失败时不能删除文件或整批静默成功；明确保留“无源码证据”限制（只有 types/changelog） | **采用**恢复不得删除安全备份、失败要显式报告、恢复与权限/队列/子代理交互的防护测试；**不采用**仅凭 changelog 推断内部实现 |
| gemini-cli | `65067659da` | 中 | `packages/core/src/utils/checkpointUtils.ts:1-210`；`packages/cli/src/acp/commands/restore.ts:24-170` | 在 tool call 前写 JSON checkpoint，保存历史/工具参数/commit hash；`/restore` 按 checkpoint 重置对话与文件历史；checkpoint 文件损坏有明确拒绝 | **采用**记录工具调用上下文和 checkpoint 损坏拒绝；**不采用**把完整历史复制进单个 JSON 文件（与 SQLite 真相源重复） |
| aider | `5dc9490bb3` | 中 | `aider/commands.py:553-655` | `/undo` 仅撤销最后一次 Git commit：要求工作树干净、非 merge commit、未 push，按变更文件 checkout 再 soft reset；有不可恢复文件显式报错 | **采用**“不覆盖用户脏改动/已推送历史”的保护思想；**不采用**把 Git commit 当作会话检查点 |
| codex | `c38deaad74` | 中 | `codex-rs/thread-store/src/local/revert_thread.rs:1-180`；`rollout/src/{recorder.rs,metadata.rs}`；`app-server/tests/suite/v2/thread_fork.rs`、`thread_revert.rs` | revert 创建新的不可变 rollout 文件保留前缀，SQLite 做 rollout-path CAS 切换；旧 rollout 不删除；`forked_from_ordinal_exclusive` 记录截断；不提供工作区文件快照 | **采用**不可变历史 + 指针 CAS 的思想；工作区文件快照需由本项目补齐，**不采用**其 rollout 文件格式 |
| rig | `96958b725c` | 高 | `crates/rig-ecs/src/session_log.rs:1-250,379-470`；`restore.rs:1-150,279-460`；`rig-memory` session log | 追加式 session log、`SessionLog::checkpoint` 刷新写入；启动恢复严格读，损坏尾行隔离；未完成 tool call 以 `Interrupted::{Started,Settled}` 标记，恢复时让插件决定 `CarryOn` 或停止；记录恢复修复结果 | **采用**追加式日志 + 恢复时显式标记未完成工具调用 + 启动修复报告；**不采用**其 Bevy ECS 组件系统 |
| deepseek-harness | `e018ed8b99` | 中 | `packages/core/session/src/{fork.ts,repair.ts,session.ts}`；`packages/session/session-persistence-jsonl/src/{index.ts,format.ts}`；`packages/session/session-format-v3-to-v4/tests/interrupted-turn.spec.ts` | Session 事件日志可作为 fork/rewind 的前缀来源；open turn 以 `forked` repair 关闭；恢复按事件重放、带继承前缀计数；无工作区文件快照 | **采用**事件日志只追加与恢复标记；**不采用**事件重放作为工作区快照唯一机制（文件系统不在事件日志内） |
| pi | `a6f957f279` | 中 | `packages/coding-agent/src/core/messages.ts:19-115`；`packages/coding-agent/src/core/session-manager.ts`；`packages/coding-agent/src/core/compaction/` | 会话树与 branch summary 支持树内导航/分支；compaction 是摘要节点；不捕获工作区文件 | **采用**分支摘要与树形导航概念（供 fork/对话回退参考）；**不采用**无文件快照的方案 |
| crush | `815e0190c7` | 低 | `internal/agent/agent.go:201-203`；`internal/agent/coordinator.go:2114-2149`；`internal/agent/restore_summarize_test.go` | 这里的 checkpoint 是“压缩摘要检查点”，支持 preview/confirm/discard/restore summarize，不是工作区回滚 | 已检查，排除为工作区检查点依据 |
| openhands | `d013c64a6b` | 低 | `src/` 检索 `checkpoint`/`rewind`；`src/hooks/use-git-sync.ts` | 有工作区/快照术语与 Git 同步，但未发现与本项目等价的会话文件历史 checkpoint 体系 | 已检查，排除 |
| goose | `bdaead1654` | 低 | `references/goose` 为历史残留目录；`docs/references/agent-projects.md` 已移出参考集 | 不参与本次权重 | 已排除 |
| system-prompts-leaks | `b805324127` | 无 | 提示词语料目录 | 无检查点实现 | 已排除 |

## 3. 网络检索记录

检索日期：2026-12-30。内置 `web_search` 不可用，采用实际 HTTP；GitHub API 403 rate limit，改用 `git ls-remote` 与官方文档页；Claude Code 官方 checkpointing 文档两次 HTTPS 抓取失败（SSL），因此以本地类型声明/CHANGELOG 为证据并标注局限。

| 日期 | 查询词/目的 | 来源 URL/文献 | 版本/提交/年份 | 关键结论 | 用于决策 |
|---|---|---|---|---|---|
| 2026-12-30 | 持久化、检查点、时间旅行与分支语义 | `https://docs.langchain.com/oss/python/langgraph/persistence`、`.../persistence.md`（HTTP 200，282,693 / 5,699 bytes）；`.../use-time-travel.md`（HTTP 200，13,245 bytes） | LangGraph 1.3.6；文档日期 2026-09-23 | `Checkpointer` 持久化 thread 状态，`Store` 跨线程；Replay 从检查点重执行后续节点（LLM/API 会再次触发）；Fork 通过 `update_state` 在旧检查点上创建新分支，**不回滚原线程**；检查点增长需保留策略 | **采用**不可变检查点 + 分支式回退、保留上限、回退需明确执行边界；**不采用**回退后自动重放外部副作用 |
| 2026-12-30 | 会话状态与中断序列化 | `https://openai.github.io/openai-agents-python/human_in_the_loop/`（HTTP 200，130,409 bytes）；`.../sessions/`（HTTP 200，217,679 bytes） | openai-agents 0.30.0 | `RunState` 序列化暂停执行、审批决定与 pending tool calls；恢复前需版本校验；**审批/恢复不保证 exactly-once**，外部副作用需幂等键/对账；session 存对话历史；AdvancedSQLiteSession 支持 branch ID | **采用**操作日志/版本校验/恢复不重放未确认外部副作用/分支思想；**不采用**把运行态直接塞进对话快照 |
| 2026-12-30 | 状态自动注册与会话存取 | `https://doc.agentscope.io/tutorial/task_state.html`（HTTP 200，58,602 bytes） | AgentScope 2.0.13 文档线 | `StateModule` 自动/手动注册状态，`state_dict`/`load_state_dict`；`JSONSession` 按 session ID 存取整份状态 | **采用**“状态可序列化契约”思想；**不采用**整份 JSON 覆盖式恢复（本项目管理追加式消息与文件对象库） |
| 2026-12-30 | 事件溯源与追加式日志 | `https://martinfowler.com/eaaDev/EventSourcing.html`（HTTP 200，57,127 bytes） | Martin Fowler，Event Sourcing | 以事件序列为状态重建依据，派生视图可重建 | 理论映射：消息/事件不物理删除，回退通过时间线头/补偿操作表达 |
| 2026-12-30 | ReAct / CoALA / AI Agents That Matter 摘要 | `https://arxiv.org/abs/2210.03629`、`.../2309.02427`、`.../2407.01502`（HTTP 200） | 2022 / 2023 / 2024 | 轨迹与观察驱动后续决策；工作记忆/情节记忆分层；可复现实验需要同起点分支 | 理论映射：按 turn 边界回退轨迹；工作区与对话分别持久化；检查点支持并行试验 |
| 2026-12-30 | Rust Git/对象存储/过滤候选成熟度 | `https://crates.io/api/v1/crates/gix`、`.../git2`、`.../blake3`、`.../ignore`、`.../tokio`、`.../sea-orm` | gix 0.91.0；git2 0.22.0；blake3 1.8.9；ignore 0.4.35；tokio 1.55.1；sea-orm 2.0.4 | gix：MIT/Apache-2.0，65.6M 下载；git2：MIT/Apache-2.0，137.4M 下载；blake3：CC0/Apache-2.0，279.0M 下载；ignore：Unlicense/MIT，252.5M 下载 | 组件矩阵与复用决策 |
| 2026-12-30 | OpenCode 官方文档抓取 | `https://opencode.ai/docs/`（HTTP 200，52,817 bytes） | 2026-12-30 文档 | OpenCode 具备会话/snapshot 概念；源码证据见本地 `packages/core/src/snapshot.ts` | 外部对照 |
| 2026-12-30 | Claude Code 官方检查点文档 | `https://code.claude.com/docs/en/checkpointing`、`https://docs.claude.com/en/docs/claude-code/checkpointing` | — | 两次抓取均 SSL 失败；记录失败并按本地 `CHANGELOG.md`/`mods/types` 受限证据执行 | 证据局限记录 |

## 4. 外部 Agent 框架对比

| 框架/项目 | 版本/提交 | 架构与机制 | 依赖/组件 | 优势 | 代价/风险 | 对 OpenCreative 的适配性 |
|---|---|---|---|---|---|---|
| LangGraph | 1.3.6；`8f0eb9294b` | thread 级 checkpointer；Replay/Fork 从旧检查点继续，原历史保留；子图独立 checkpoint namespace；检查点需保留策略 | Python/TS；MIT | 明确区分持久状态与长时记忆；Fork 通过新建检查点实现 | 重放会再次触发 LLM/API/中断；不捕获工作区文件 | 高（检查点/分支语义参考）；不引入运行时 |
| OpenAI Agents SDK | 0.30.0；`528f409c85` | `RunState` 序列化暂停运行与审批；session 保存对话；SQLite/AdvancedSQLiteSession 支持分支；崩溃恢复需幂等键 | Python；MIT | 明确承认恢复不保证 exactly-once；版本化快照；分支隔离 | 不提供工作区文件快照；运行状态与会话历史分离 | 高（安全恢复与分支参考） |
| AgentScope | 2.0.13；`818e574b50` | `StateModule` 自动注册；`JSONSession` 整份保存/加载 agent 状态 | Python；Apache-2.0 | 状态契约清晰，序列化/反序列化可定制 | 整份覆盖式状态，不适合追加式消息与大型工作区；无文件快照 | 中（状态序列化参考） |
| rig-core | 本地 `96958b725c`；上游 `55796a73bc` | 追加式 session log；启动 restore 修复中断工具调用；`SessionLog::checkpoint` 刷写；`ForkAgent::checkpoint` 从精确 checkpoint 分支 | Rust；MIT | 追加式日志、启动修复、显式 `Interrupted` 状态适合借鉴 | 无工作区文件快照；ECS 设计不复制 | 高（恢复/追加式日志参考） |
| PydanticAI | 2.85.0；`ef5b3405d6` | 本轮仅核对元数据；未纳入源码级 checkpoint 对比（公开核心以类型化 Agent/Run 为主） | Python；MIT | — | 不直接对应本地工作区 checkpoint | 低（候选与排除记录） |

## 5. 理论基础、论文与标准映射

| 论文/标准/报告 | 作者/机构/年份 | 核心结论 | 落地映射 | 不适用边界 |
|---|---|---|---|---|
| ReAct（arXiv:2210.03629） | Yao 等，2022 | 轨迹中的观察驱动下一步行动，行动与观察需要成对 | 回退边界必须是完整 turn/工具结果闭合处；截断对话时不得留下未配对 tool_call | 不提供文件系统快照格式 |
| CoALA（arXiv:2309.02427） | Sumers 等，2023 | 工作记忆与情节记忆分层，动作空间与记忆写入解耦 | 对话/待办（情节/工作记忆）与工作区文件分开存储、分别恢复；检查点绑定两者但不混入同一表 | 不规定事务或 SQLite 架构 |
| AI Agents That Matter（arXiv:2407.01502） | Kapoor 等，2024 | 结果比较需可复现、成本与条件明确 | 检查点支持同起点分支；恢复前生成安全快照；记录操作结果/影响文件数 | 不提供具体存储实现 |
| Event Sourcing（Fowler） | Martin Fowler，2005 | 状态由追加事件推导，可重建派生视图 | 消息/事件不物理删除；回退通过时间线头指针与补偿恢复事件表达；`SessionSummary` 仍可重放 | 文件系统副作用不能仅靠事件重放恢复，需要独立快照后端 |

## 6. 候选开源组件成熟度矩阵

快照与文件过滤优先复用现有依赖与参考 Agent 已验证的 Git 对象机制；不引入新的原生依赖。

| 候选 | 版本 | 许可证 | stars/下载量/生产采用 | 最近 release/commit | 维护与安全 | 功能/协议覆盖 | 测试/文档 | 适配性 | 参考 Agent 采用 | 结论 |
|---|---|---|---|---|---|---|---|---|---|---|
| 隔离 Git 对象库（系统 `git` CLI plumbing，`GIT_DIR` 指向应用数据） | 系统 `git`（外部二进制） | GPL-2.0（作为外部工具调用，不链接） | 极高；OpenCode/Cline/Claude Code 均在用 Git 对象/快照 | 持续维护 | Git 成熟；需固定 argv、禁交互、超时 | tree/blob 内容寻址、diff、restore、GC；不要求源仓是 Git | 成熟；需自写隔离与预算适配层 | 高；项目已有 Git CLI worktree 依赖 | 是（OpenCode/Cline） | **采用（默认）** |
| `gix` | 0.91.0 | MIT OR Apache-2.0 | 65.6M 下载，gitoxide 生态 | 2026-11-22 | 纯 Rust、维护活跃；API 变动快 | Git 对象库/tree 读写能力强，但 checkout/diff 需较多适配 | 文档/测试完善，学习成本高 | 中；需新增依赖与 ADR | 本地参考 Agent 未见直接使用 | **不采用（本轮）** |
| `git2`（libgit2） | 0.22.0 | MIT OR Apache-2.0 | 137.4M 下载 | 2026-12-20 | 成熟；引入 C 编译链/平台二进制 | 完整 Git API | 成熟 | 中；增加原生构建复杂度 | Grok Build 用于结构读取，写操作仍走 git CLI | **不采用（本轮）** |
| 自研 `blake3` 对象库 | blake3 1.8.9 | CC0-1.0 OR Apache-2.0 | 279.0M 下载 | 2026-12-01 | 哈希库成熟，但需自建 tree/diff/restore/manifest | 只能提供内容哈希，不提供 Git tree/diff/checkout | 需大量自研测试 | 低；违反“不重造基础能力”规则 | OpenCode 使用 Git 对象而非自研 | **拒绝** |
| 文件系统 CoW/卷影副本 | OS 特性（APFS/Btrfs/VSS） | 平台相关 | 平台原生 | — | 跨平台差异大，权限/挂载点复杂 | 非常快，但无法统一 Linux/Windows/macOS | 平台绑定 | 低；无法作为唯一跨平台实现 | 未见本地参考 Agent 统一采用 | **不采用（后续可做加速后端）** |
| SQLite BLOB 存整份文件快照 | sea-orm 2.0.4 | MIT OR Apache-2.0 | 33.1M 下载 | 2026-09-27 | SQLite 单写者，大 BLOB 会放大数据库/WAL/备份 | 元数据事务简单，但文件对象膨胀、diff/恢复需自研 | 现成 ORM，不代表快照能力 | 低；不适合大工作区 | 未见参考 Agent 这样实现 | **拒绝** |

自研边界：领域编排（检查点生命周期、时间线头指针、压缩血统过滤、恢复操作日志、安全快照/选择性恢复）与 Git CLI 适配器；tree/blob/diff/checkout 语义完全复用 Git，文件遍历与忽略规则复用现有 `ignore` + `tokio::process`。实施前如需改用 `gix`/`git2`，另立 ADR 并补成熟度证据。

## 7. 方案对比与推荐

### 7.1 备选方案

1. **方案 A（推荐）：完整检查点体系**
   - 默认 turn 开始前自动捕获工作区快照（隔离 Git 对象库 + `ignore` 过滤 + 预算），与 `TurnStarted` 同事务写入 `session_checkpoints`。
   - 新增 `session_timelines` 当前头指针；`list_messages` 返回头指针的祖先链；`append_message` 以头指针为父；不物理删除消息。
   - `compactions` 增加 `source_head_message_id`，上下文只采用位于当前活动血统上的压缩摘要。
   - 恢复支持选择性（对话/文件/待办），先创建安全快照与 `session_checkpoint_restores` 操作记录，再恢复工作区，最后事务提交时间线/待办/恢复事件；恢复可幂等重试，重启后未完成操作可识别。
   - 提供 `session.checkpoint.list/create/preview/restore/delete` RPC；恢复会话时暂停 active Goal，避免自动续跑。
   - 与 fork 联动：fork 在边界匹配到 checkpoint 时复用其工作区快照作为 `fork_base`。
   - 收益：满足对话/文件/待办恢复、崩溃幂等、非 Git 工作区可用、可预览；与参考 Agent 对齐且更安全。
   - 代价：新增表/端口/RPC/配置与恢复状态机；需要处理 compaction 血统和消息头指针的全局影响。
2. **方案 B：最小 turn 检查点**
   - 每个 turn 开始保存工作区和当前消息下标，恢复只能“全部恢复”，无预览、无选择性、无操作日志、无压缩血统处理。
   - 收益：实现量小。
   - 代价：恢复可能破坏压缩上下文/待办，不支持仅恢复对话或仅恢复文件，崩溃中途恢复不可诊断；不满足“完整检查点”要求。
3. **方案 C：依赖用户 Git commit / worktree**
   - 仅用仓库 Git 提交或现有 worktree 做回滚，不建立自动快照。
   - 收益：零存储/零新概念。
   - 代价：非 Git 项目不可用；untracked/ignored 变化无法恢复；会干扰用户 Git 历史；无法自动在 turn 边界捕获；不推荐。

### 7.2 推荐方案

- 推荐：**方案 A**。
- 默认选择：自动 turn 前检查点开启；保留最近 100 个；快照存应用数据目录的隔离 Git 对象库；文件恢复默认执行但必须先生成安全快照；`restore_conversation=true` 时自动暂停 active Goal。
- 放弃其他方案的原因：B 缺少恢复安全性与选择性，C 依赖用户仓库且不完整。
- 自研边界：领域状态/编排/适配层；不重写 Git 对象算法，不自己实现 diff/tree。

## 8. 用户确认

- 确认方式：用户已在后续对话中明确确认“全部按推荐方案 A 执行”。
- 确认结果：已确认方案 A（Git 影子快照 + 时间线头指针 + 压缩血统过滤 + 恢复操作日志 + 选择性恢复）。
- 关联 ADR：`docs/adr/0038-session-checkpoint-rewind.md`（已接受）。

## 9. 实现边界、风险与不采纳项

- 目标数据模型（单一 baseline 新增/扩展）：
  - `session_checkpoints(id, session_id, ordinal, kind, label, run_id, turn_id, anchor_message_id, workspace_backend, workspace_ref, workspace_status, file_count, total_bytes, todos_json, origin_checkpoint_id, created_at_ms)`；`(session_id, ordinal)` 唯一；`kind ∈ auto_turn/manual/safety_restore/fork_base`。
  - `session_checkpoint_restores(id, session_id, checkpoint_id, safety_checkpoint_id, restore_conversation, restore_workspace, restore_todos, previous_head_message_id, status, error_code, created_at_ms, updated_at_ms)`；`status ∈ prepared/workspace_restored/committed/failed/interrupted`。
  - `session_timelines(session_id PK, head_message_id NULL, updated_at_ms)`；无行 = 未回退，默认最近消息；有行且 `head_message_id=NULL` = 空对话；恢复指针切换使用事务。
  - `compactions.source_head_message_id NULL`：记录创建压缩时的活动头，用于血统过滤。
  - 新表均需实体、Mapper、仓储接口/实现、注册到 `Repositories`/`Database`、baseline 与种子（配置项见设计 29）。
- 工作区快照后端：`WorkspaceSnapshotBackend` 端口；默认 `GitShadowWorkspaceSnapshotBackend`（`harness/checkpoint/workspace/git_shadow.rs` 或同层基础设施适配器）。快照目录在应用数据目录（不写工作区）；排除 `.git`、应用数据目录、配置排除 glob；支持隐藏文件但默认尊重 `.gitignore`/`.ignore`；预算与超时；恢复只操作工作区路径且不跟随越界符号链接。
- 配置：检查点开关/自动捕获/包含忽略文件/最大文件数/单文件字节/总字节/保留数量/排除 glob/操作超时，全部进入配置中心（具体键在设计 29 列出）。
- 并发/取消：`session.checkpoint.create/restore/delete` 需要 controller 租约并获取会话独占守卫（无活动 turn）；`restore_conversation=true` 还要求 pending inbox 为空（避免队列消息落入被回退时间线），并暂停 active Goal；快照/恢复在 `spawn_blocking` 中执行，接受取消与超时；恢复操作日志在崩溃后由启动恢复识别，不自动重放未确认的文件系统修改。
- 非目标：不实现文件级三方合并/冲突解决；不复制/恢复 Goal、任务板、Cron、Team、后台任务、MCP 会话；不提供远程/云端快照同步；不改变 `RunSnapshot` 的崩溃终止语义。
- 风险与缓解：
  - 大仓/忽略规则差异：预算超限时记录 `skipped` 并给出明确事件/UI 提示，不阻塞 turn；恢复时若目标快照缺失/不兼容 fail closed。
  - 符号链接/路径逃逸：恢复前用 canonicalize/边界检查；越界链接跳过并报告。
  - 恢复中断：`session_checkpoint_restores` 持久化、恢复幂等；安全快照保证可回滚当前工作区；启动时标记 `interrupted` 并在 `checkpoint.list`/事件中暴露。
  - 压缩血统：所有上下文读取必须经带活动头的查询；测试覆盖回退跨 compaction 边界。

## 10. 验收与回归计划

- 新增测试（集中 `crates/oc-core/tests/` 与 `src/testing/checkpoint/`，单文件 ≤500 行）：
  1. turn 前自动检查点与 `TurnStarted` 同事务写入；空会话、手动创建、检查点列表/删除/权限。
  2. 工作区捕获取值/恢复：修改、新增、删除、二进制、可执行位、隐藏文件、忽略文件策略、单文件/总量预算超限、根目录/home 拒绝、符号链接越界拒绝。
  3. 对话回退：`session_timelines` 头指针切换后 `list_messages` 仅返回祖先链；新消息父节点为当前头；回退到空对话；回退后 redo 到后续检查点；隐藏历史仍保留。
  4. 压缩血统：在 turn 中产生 compaction，回退到 compaction 之前后上下文不再使用该摘要；回退到 compaction 之后仍使用。
  5. 选择性恢复：仅对话 / 仅文件 / 对话+文件+待办 / 非法组合拒绝；恢复前安全快照存在；恢复失败不提交时间线；中途模拟失败可重复恢复且结果一致。
  6. 重启/崩溃：`session_checkpoint_restores` 未完成状态被识别，安全快照可恢复；WAL 重启后检查点/时间线可读。
  7. 交互不变量：活动 turn 时 create/restore 返回冲突；controller 不匹配拒绝；pending inbox 非空时 restore_conversation 拒绝；active Goal 被暂停；fork 边界匹配时生成 `fork_base`。
  8. 事件与协议：`CheckpointCreated/Restored/Deleted` payload 不含文件内容/凭据；`session.checkpoint.*` schema 生成与 `--check` 通过。
- 回归：`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --offline -- -D warnings`、`cargo test --workspace --offline --exclude oc-sandbox-native`、`cargo doc --workspace --no-deps --offline`、`cargo xtask schema --check`。
