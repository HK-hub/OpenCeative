# 调研与决策：持久化消息队列、Steer 引导与崩溃恢复（Message Inbox）

- 日期：2026-12-30
- 关联需求/ADR/设计：`docs/adr/0039-durable-session-inbox.md`、`docs/design/harness/30-持久化消息队列与引导.md`
- 关联规则：`AGENTS.md` 第 9、10 节、`docs/rules/reference-research.md`
- 调研结论：**采用“SQLite 持久会话收件箱 + 单会话串行调度器 + 原子投递”方案**。`session_inbox` 只存未投递工作，`queue` 在空闲边界投递，`steer` 在安全模型步边界投递，`send_now` 将目标提到最前并取消当前 turn 后立即投递；Stop/失败且存在 pending 时暂停自动推进（`send_now` 的 Immediate 项除外）；排序、编辑、取消、重排全部持久化并通过 controller 租约鉴权；启动后不擅自产生模型费用，待客户端重新取得 controller 或显式操作后恢复队列。

## 1. 问题与约束

- 当前 `TurnRegistry::try_start` 只允许每会话一个活动 turn；运行中再次 `turn.submit` 返回 `CONFLICT`，没有排队、编辑、排序、steer、立即发送或崩溃恢复能力。
- 用户要求：排队、排序、编辑、steer 引导、立即发送；应用崩溃、进程 kill、会话意外退出后队列不能丢，恢复重启后仍在。
- `session_inbox` 项在投递前不是模型可见消息；投递时必须在同一 SQLite 事务内写入用户消息并标记 delivered，否则会出现“消息已写入但队列仍 pending 导致重复投递”或“队列已消费但消息丢失”。
- 约束：SQLite 单写者 + SeaORM 2 + DDD；消息/事件只追加；每会话最多一个活动 turn；prompt 必须以不可信用户输入处理；审批/问题/工具结果等系统注入消息不属于用户收件箱；控制器租约决定谁可修改会话；不得在 `oc-agent` 纯状态机中加入 IO；所有限制与超时进入配置中心。

## 2. 本地参考 Agent 全量调研

快照日期：2026-12-30。

| 项目 | 提交号 | 相关性 | 证据路径 | 设计模式/算法/结论 | 采用/不采用 |
|---|---|---|---|---|---|
| opencode | `b12e47f12d` | 高 | `packages/core/src/session/inbox.ts:1-260+`；`specs/v2/session.md:7-27,106-116`；`session.ts:323-436` | `session_inbox` 表；入队即持久事实；`steer` 默认在下一个 Safe Step Boundary 按入队顺序投递，遇 compaction/move 控制项停止；`queue` 在空闲边界投递一个；幂等入队；prompt 准备与执行分离；崩溃恢复依赖写前执行 claim，且承认不保证 exactly-once Provider/工具副作用 | **采用**持久化与原子投递、幂等客户请求 ID、steer/queue 边界、空闲优先级、控制器/崩溃边界；**不采用**把 compaction/move 作为收件箱控制项（本项目管理操作独立 RPC） |
| deepseek-harness | `e018ed8b99` | 高 | `packages/core/agent-loop/src/inbox.ts:1-260`；`packages/core/agent-loop/README.md:48-52,118-124`；`tests/resume.spec.ts:553-631,851-876` | 事件溯源 inbox 投影：`next-step` / `next-turn` 两个队列，`agent/inbox/spliced` 规范事件；claim 在 step/turn 边界；中断 turn 保留 claim 并在恢复时归还；fork 继承父队列但不继承未打开 step 的 claim；取消可保留队列 | **采用** `next-step`/`next-turn` 双语义、claim/return 概念、fork 不复制未决 claim、崩溃后保留 pending；**不采用**完全事件溯源投影作为首版主存储（查询/编辑/排序直接表模型更简单，事件仅做审计） |
| rig | `96958b725c` | 高 | `crates/rig-ecs/src/inbox.rs:1-190,270-640`；`crates/rig-harness/src/run.rs`；`crates/rig-ecs/src/restore.rs` | `DeliveryMode::{Steer,Queue,Inform}`；消息是 effect 实体，空闲立即开始 turn，忙碌时 Steer 在下一次模型调用、Queue 在 turn 结束；inbox 随对话 asides 保存并在重启恢复；未发送消息有 Recalled/Unsent 策略 | **采用**三种投递语义、消息与执行分离、重启恢复与“unsent 回退用户可见”的安全策略；**不采用**消息保存在对话 aside 中（独立表更利于查询/编辑/排序） |
| minimax-code | `83d6ef829e` | 高 | `packages/local-runtime-v2/src/service/session-system/queue/{service.ts,repo/drizzle.ts,repo/contract.ts}`；`local-runtime-v2/src/service/turn-system/queue.dispatcher.ts`；`local-runtime-v2/test/integration/session-system-queue-repository.integration.test.ts` | 持久队列 + claim 租约 + 进程重启恢复；支持 list/update/reorder/cancel/promote/continueQueue/pause；`clientRequestId` 幂等；`immediateSendBatch`；steer 失败可 requeue；队列暂停（用户 stop / turn final failure）；dispatcher 等待 claim 持久确认后才 ack | **采用**持久队列、幂等、重排/编辑/取消、claim 恢复、立即发送批次、队列暂停保护；**不采用**其多 runtime/多渠道来源模型（本产品首版只做用户输入队列） |
| codex | `c38deaad74` | 高 | `codex-rs/cloud-client/src/turns.rs:16-37,142,264-266`；`codex-rs/core/src/codex_thread.rs:732-940`；`cloud-client/src/turns_tests.rs:32-36` | 提交模式含 `StartIfIdle` / `Steer` / `Queue`；`start_or_steer_turn`、`steer_turn` 返回 `SteerSubmission::{Steered,NotSubmitted}`；steer 可加入已有 turn | **采用**明确区分 start/steer/queue 提交语义与幂等回执；**不采用**仅内存/连接级提交状态（本产品要跨重启） |
| claude-code | `ff48a07d37` | 高 | `CHANGELOG.md:1201-1202,1819,3418,3562,4573,6258,6871,7135,7598,8447,8623,13086` | 队列消息在 reload/异常停止后不丢失；支持 Remove/Edit/Send now；`send now` 中断当前 turn 并把运行中工具移到后台；队列消息合并进 turn；`/rewind`、`/clear` 与队列交互有明确修复；重启恢复仍保留未消费队列 | **采用**编辑/删除/立即发送、重启持久、turn 结束推进队首、steer 不丢；**暂不采用**“把运行中工具迁到后台”（需额外进程生命周期能力，列为后续增强） |
| openclaude | `02223d95c6` | 高 | `src/utils/messageQueueManager.ts:1-400+`；`src/types/messageQueueTypes.ts:1-15`；`src/hooks/useQueueProcessor.ts`；`src/query/` | 统一命令队列（优先级 `now > next > later`，同优先级 FIFO）；队列操作记录为 `queue-operation` 会话日志条目；`queued_command` 附件在对话中呈现；支持 Pull back/编辑、Remove、合并进 turn | **采用**优先级与 FIFO、操作审计、拉回编辑语义；**不采用**纯内存队列作为事实来源（只在日志侧记录操作，不能可靠跨重启） |
| openhands | `d013c64a6b` | 中 | `src/utils/conversation-local-storage.ts:70-115`；`src/hooks/chat/use-send-queued-messages.ts:112-220`；`src/components/features/chat/queued-messages.tsx:25-60` | 客户端 localStorage 保存排队消息，支持编辑/Remove/Send now；仅当前浏览器标签持有队列，无标签打开时不发送；发送后等待事件确认，超时需 Send now/Remove；服务端无持久 inbox 契约 | **采用**“发送未确认不得重复发送”的发送态/回执思想、UI Send now 语义；**不采用**仅浏览器本地存储（不满足崩溃/换端恢复） |
| pi | `a6f957f279` | 中 | `packages/agent/src/agent.ts:199-260,294-345,409-519`；`packages/agent/src/agent-loop.ts:184-320`；`agent.test.ts:649-1150`；`agent-loop.test.ts:815-900` | `steeringQueue` 与 `followUpQueue` 分开；`steeringMode`/`followUpMode` 支持 `one-at-a-time` 与 `all`；steering 在工具批次完成后、下一次模型调用前注入，follow-up 在 agent 将停止时注入 | **采用**两条语义通道与工具批次后边界；**不采用**纯内存（无持久化） |
| crush | `815e0190c7` | 中 | `internal/agent/message_queue.go:11-84`；`internal/agent/agent.go:531-620,1066-1100` | 每会话内存队列；用户 prompts 优先于子代理报告；步骤间 `drainQueueForStep` 折叠 follow-up；每一步发布 `QueueChanged` | **采用**用户输入优先于系统报告的排序原则、步骤边界折叠；**不采用**内存队列 |
| gemini-cli | `65067659da` | 中 | `packages/core/src/scheduler/state-manager.ts:49-59`；`packages/cli/src/integration-tests/modelSteering.test.tsx` | 有工具调用调度队列与模型 steering 提示；不是持久化用户消息收件箱 | 借鉴“steering 提示”语义；排除持久队列实现 |
| qwen-code | `b41dd7011d` | 低 | `packages/cli/src/nonInteractive/session.ts:79,801-835`；`acp-integration/session/Session.ts:2057+` | 非交互 CLI 有内存 `userMessageQueue`；ACP 有 `pendingPrompt` 取消/替换；未发现跨重启 SQLite inbox | 已检查，排除 |
| cline | `9989d14323` | 低 | `sdk/packages/core/src/hub/server/handlers/run-queue-handlers.ts` | 有运行队列/准入控制，不是用户消息 inbox | 已检查，排除 |
| aider | `5dc9490bb3` | 低 | `aider/` 检索队列/steer | 无持久消息队列 | 已检查，排除 |
| grok-build | `2bdd1d6a63` | 低 | `xai-grok-workspace/src/session` 检索 | 未发现持久用户 message inbox；有后台任务/上传队列 | 已检查，排除 |
| goose | `bdaead1654` | 低 | 历史残留目录；`docs/references/agent-projects.md` 已移出参考集 | 不作为选型权重 | 已排除 |
| system-prompts-leaks | `b805324127` | 无 | 提示词语料目录 | 无队列实现 | 已排除 |

## 3. 网络检索记录

检索日期：2026-12-30。`web_search` 不可用，使用实际 HTTP；GitHub API 403，提交使用 `git ls-remote`。

| 日期 | 查询词/目的 | 来源 URL/文献 | 版本/提交/年份 | 关键结论 | 用于决策 |
|---|---|---|---|---|---|
| 2026-12-30 | OpenAI Agents SDK 会话与 HITL 恢复语义 | `https://openai.github.io/openai-agents-python/sessions/`（HTTP 200，217,679 bytes）；`.../human_in_the_loop/`（HTTP 200，130,409 bytes） | openai-agents 0.30.0 | 中断 run 暂停时可用 `RunState.add_input()` 排队消息供下一次模型调用；等待中断 run 完成再开启同 session 新 run，否则会产生工具调用与结果之间的消息；恢复不保证 exactly-once | **采用**安全边界投递、同一会话顺序执行、崩溃不重复执行副作用；**不采用**仅依赖 session 历史作为队列 |
| 2026-12-30 | LangGraph 持久化/中断文档 | `https://docs.langchain.com/oss/python/langgraph/persistence`（HTTP 200，282,693 bytes）；`.../interrupts`（HTTP 200，1,064,916 bytes） | LangGraph 1.3.6 文档线 | 通过 checkpoint 与 interrupt/Command 恢复执行；持久化的是图状态而非用户消息队列 | 外部对照：持久边界与恢复；无 inbox API |
| 2026-12-30 | AgentScope 状态/会话文档 | `https://doc.agentscope.io/tutorial/task_state.html`（HTTP 200，58,602 bytes） | AgentScope 2.0.13 文档线 | 官方状态/会话教程聚焦 `StateModule`/`JSONSession` 状态存取，未给出持久消息队列、steer、编辑/排序协议 | 外部对照：不提供等价 inbox 抽象 |
| 2026-12-30 | OpenCode 官方文档 | `https://opencode.ai/docs/`（HTTP 200，52,817 bytes） | 2026-12-30 文档 | 官方文档确认会话/排队语义；具体契约以本地 `specs/v2/session.md` 与源码为准 | 外部对照 |
| 2026-12-30 | ReAct / CoALA / Event Sourcing | `https://arxiv.org/abs/2210.03629`、`.../2309.02427`；`https://martinfowler.com/eaaDev/EventSourcing.html`（HTTP 200） | 2022 / 2023 / 2005 | 工具批次完成后才进入下一次决策；工作记忆按边界更新；追加事件/操作记录可恢复 | 理论映射：safe step boundary、持久化操作日志 |
| 2026-12-30 | Rust 队列/持久化候选版本与许可证 | `https://crates.io/api/v1/crates/apalis`、`.../fang`、`.../sqlx`、`.../sea-orm`、`.../tokio` | apalis 1.5.0；fang 0.11.0；sqlx 0.9.1；sea-orm 2.0.4；tokio 1.55.1 | apalis：MIT/Apache-2.0，1.81M 下载；fang：MIT，119.7k 下载；sqlx/sea-orm/tokio 见矩阵 | 组件成熟度矩阵 |
| 2026-12-30 | 本地 Agent 源码核对 | 本地 `references/{opencode,deepseek-harness,rig,minimax-code,pi,openclaude,openhands,codex,claude-code}` 对应路径 | 见本地表 | 主流实现均在 Agent/会话层实现消息边界与持久化，未发现可直接复用的 Rust 会话 inbox crate；OpenCode/MiniMax/DeepSeek 选择“表 + 事务/事件” | 自研边界与组件选型 |

## 4. 外部 Agent 框架对比

| 框架/项目 | 版本/提交 | 架构与机制 | 依赖/组件 | 优势 | 代价/风险 | 对 OpenCreative 的适配性 |
|---|---|---|---|---|---|---|
| LangGraph | 1.3.6；`8f0eb9294b` | checkpoint 持久化 thread 状态；interrupt/Command 恢复；持久执行边界清楚 | Python/TS；MIT | 持久化与恢复语义成熟；检查点/恢复可验证 | 没有用户消息队列/steer/编辑/排序；重放可能重复调用外部服务 | 中：借鉴持久边界；不采用其运行框架 |
| OpenAI Agents SDK | 0.30.0；`528f409c85` | session 保存对话历史；`RunState` 序列化暂停 run；`add_input()` 可为下一次模型调用排队消息；明确提示并发同 session run 会破坏工具调用/结果配对 | Python；MIT | 明确同会话串行与崩溃恢复边界；不夸大 exactly-once | 队列不持久跨进程；无编辑/排序/steer API | 中：采用“边界投递 + 串行 + 不重复副作用”原则 |
| AgentScope | 2.0.13；`818e574b50` | `StateModule` + `JSONSession` 整份状态保存；消息/中间件能力另设 | Python；Apache-2.0 | 状态可序列化、会话级存储清晰 | 无持久 inbox/steer/排序协议；整份状态不适合编辑单个队列项 | 低：仅作状态持久化参考 |
| PydanticAI | 2.85.0；`ef5b3405d6` | 本轮仅核对元数据；未纳入源码级队列对比（公开核心以类型化 Agent/Run 为主） | Python；MIT | — | 未检索到持久用户 inbox 等价实现 | 低：记录候选与排除 |

## 5. 理论基础、论文与标准映射

| 论文/标准/报告 | 作者/机构/年份 | 核心结论 | 落地映射 | 不适用边界 |
|---|---|---|---|---|
| ReAct（arXiv:2210.03629） | Yao 等，2022 | 观察与行动交替；工具调用/结果需成对进入下一步 | steer 只在工具结果持久化后、下一次模型调用前注入；不在流式输出或工具调用中间插队 | 论文不定义多客户端队列与持久化 |
| CoALA（arXiv:2309.02427） | Sumers 等，2023 | 工作记忆更新是受控动作，输入应按决策边界提交 | 队列项在投递前不属于会话历史；投递与 turn/step 边界原子绑定 | 不提供事务/存储格式 |
| Event Sourcing（Fowler，2005） | Martin Fowler，2005 | 追加事实驱动状态推导，操作可重放/审计 | 入队/编辑/取消/投递均记录事件；投递消息与状态更新同事务 | 文件/命令副作用不能仅靠事件重放，仍需标准幂等与审批 |
| OpenAI Agents SDK HITL 文档（2026） | OpenAI，2026 | 恢复/审批不保证 exactly-once；外部副作用需幂等键与对账 | 队列不自动重放已投递但中断的模型/工具副作用；只把未投递项视为待执行 | 不是学术理论，但作为权威工程约束引用 |

## 6. 候选开源组件成熟度矩阵

核心需求是“本地 SQLite、会话级顺序、可编辑/排序/steer、单写者事务”。现有 ORM 足够；外部 job queue 不匹配语义且增加服务依赖。

| 候选 | 版本 | 许可证 | stars/下载量/生产采用 | 最近 release/commit | 维护与安全 | 功能/协议覆盖 | 测试/文档 | 适配性 | 参考 Agent 采用 | 结论 |
|---|---|---|---|---|---|---|---|---|---|---|
| SQLite + SeaORM 2（现有） | sea-orm 2.0.4 | MIT OR Apache-2.0 | 33.1M 下载；项目已用 | 2026-09-27 | 维护活跃；SQLite 本地单写者 | 事务、索引、查询、CAS/排序完整；不提供队列语义，需领域实现 | ORM 文档成熟；领域需自测 | 高（唯一真相源一致） | OpenCode/MiniMax 自建表语义；本项目以 SeaORM 实现 | **采用（默认）** |
| `apalis` | 1.5.0 | MIT OR Apache-2.0 | 1.81M 下载 | 2026-12-19 | 维护活跃；面向分布式 job worker | 需要 Redis/Postgres 等后端，语义是 job 后台任务，不覆盖单会话 steer/编辑/排序 | 文档完善但超出本地单机边界 | 低（引入外部服务、依赖方向不符） | 本地参考 Agent 未见采用 | **不采用** |
| `fang` | 0.11.0 | MIT | 119.7k 下载 | 2026-07-02 | 轻量 PostgreSQL job queue | 同样依赖 Postgres，不支持 SQLite 本地队列与 UI 编辑/steer | 文档/使用量较小 | 低 | 未见采用 | **不采用** |
| `sqlx` 直接手写队列表 | 0.9.1 | MIT OR Apache-2.0 | 233.4M 下载 | 2026-11-18 | 成熟；但是 ORM/查询层，不提供队列算法 | 需绕过 SeaORM DDD 仓储规范手写 SQL 与映射 | 成熟 | 低（违反 ADR-0003 统一 SeaORM 的分层） | 参考项目多用专用 DB 层；本项目已选 SeaORM | **不采用** |
| Tokio `mpsc` / `watch` 内存队列 | tokio 1.55.1 | MIT | 1.43B 下载 | 2026-12-27 | 成熟 | 无持久化、无跨重启恢复、无编辑/排序查询 | 成熟 | 低（仅可作进程内唤醒通道） | Pi/Crush/OpenClaude 近似做法 | **仅用于进程内唤醒，不作为事实存储** |
| DeepSeek 式事件溯源 inbox | 本地 `e018ed8b99` | 项目/参考许可证 | 参考实现 | 2026-12 | 事件日志可信；但编辑/排序需大量投影与重放 | 适合审计与恢复；首版直接表模型更简单 | 参考测试完善 | 中（可作为后续审计增强） | DeepSeek 采用 | **不采用为主存储；吸收 claim/return 语义** |

自研边界：`SessionInboxRepository`（SQLite/SeaORM）、`SessionInboxService`、投递选择算法、事务边界与 dispatcher；不重写 SQLite/事务/任务运行时。

## 7. 方案对比与推荐

### 7.1 备选方案

1. **方案 A（推荐）：持久化表 + 单会话 dispatcher + 原子投递**
   - `session_inbox` 表 + `SessionInboxRepository` 端口；`InboxDelivery::{Queue,Steer}`、`InboxPriority::{Normal,Immediate}`。
   - `session.inbox.enqueue/list/edit/cancel/steer/reorder/send_now` RPC；所有写操作校验 controller。
   - 空闲调度优先级：`Immediate` > pending `Steer`（按 position）> 队首 `Queue`；一个 turn 可携带一批 steer/immediate；`Queue` 在空闲边界一次一个。
   - 活动 turn 的安全边界（工具结果全部持久化后、下一次模型调用前）领取全部 pending `Steer`，与消息追加/标记 delivered 同事务。
   - `send_now` 设 `priority=Immediate`，请求取消当前 turn，再由 dispatcher 立即投递；不迁移正在运行的工具到后台。
   - 启动不自动调用模型：pending 项持久保留，客户端重新取得 controller 后（默认配置）唤醒 dispatcher；`session.inbox.list` 随时可见。
   - 收益：完整满足持久化/编辑/排序/steer/立即发送/崩溃恢复；与 OpenCode/MiniMax/DeepSeek/Rig 的核心语义对齐；复用 SeaORM 无新增依赖。
   - 代价：需要新增表、RPC、dispatcher、驱动边界集成与较多并发/恢复测试。
2. **方案 B：进程内队列（Pi/Crush/OpenClaude 风格）**
   - 收益：实现简单、延迟低。
   - 代价：崩溃/退出即丢，直接违反用户核心要求；多端无法看到同一队列；拒绝。
3. **方案 C：事件溯源 inbox（DeepSeek 风格）**
   - 将队列操作写成事件，启动时投影出队列状态。
   - 收益：审计完整、天然重启恢复。
   - 代价：编辑/排序/查询需要额外投影与重建，事件日志膨胀；首版复杂度和性能风险高于独立表；不推荐作为唯一存储，但保留操作事件做审计。
4. **方案 D：客户端本地队列（OpenHands 风格）**
   - 收益：服务端无需改造。
   - 代价：只在浏览器标签存在时工作，换端/崩溃即丢，不能作为产品级队列；拒绝。

### 7.2 推荐方案

- 推荐：**方案 A**。
- 默认选择：`delivery` 默认 `queue`（显式选择 `steer` 才在运行中介入）；`send_now` 中断当前 turn；pending 队列在重启后保留，需 controller 重新附着才自动推进。
- 放弃其他方案的原因：B/D 不满足持久化；C 复杂度不划算。
- 自研边界：领域 inbox 服务与 SQLite 仓储；继续使用现有 SQLite/SeaORM/Tokio/事件日志。

## 8. 用户确认

- 确认方式：用户已在后续对话中明确确认“全部按推荐方案 A 执行”。
- 确认结果：已确认方案 A（SQLite 持久 Inbox + `session_inbox_state` + 单会话 dispatcher + 同 UoW 原子投递）。
- 关联 ADR：`docs/adr/0039-durable-session-inbox.md`（已接受）。

## 9. 实现边界、风险与不采纳项

- 数据模型（单一 baseline 新增）：`session_inbox(id TEXT PK, session_id TEXT FK CASCADE, seq INTEGER, delivery TEXT, priority TEXT, status TEXT, position INTEGER, content TEXT, attachments_json TEXT, client_request_id TEXT, created_at_ms, updated_at_ms, delivered_message_id TEXT, delivered_turn_id TEXT, delivered_at_ms, cancelled_at_ms)`；`status ∈ pending/delivered/cancelled`；`delivery ∈ queue/steer`；`priority ∈ normal/immediate`；`UNIQUE(session_id, client_request_id)`；索引 `(session_id, status, position)`；`seq` 会话内单调入队序号。
- 端口：`SessionInboxRepository`（enqueue/list_pending/get/edit/cancel/set_delivery/reorder/set_priority/mark_delivered/mark_cancelled/list_pending_steers/list_pending_session_ids/prune_terminal）；`SessionInboxDispatcher`（wake）；`SessionInboxService`（认证/校验/事件/投递计划）。`StateMachineAgentLoop` 通过端口领取 steer，不在循环中直接访问 ORM。
- 驱动集成：`LoopRequest`/turn 启动支持 `Inbox` 输入（多条用户消息 + item IDs）；turn start 事务内追加消息、标记 delivered、写 `TurnStarted`/`RunSnapshot`；steer 在工具批次完成后领取，与消息追加/事件同 UoW；无下一次模型调用时留在队列，等待空闲 turn。
- 配置（全部进入配置中心）：`inbox.max_pending_items`、`inbox.max_content_chars`、`inbox.max_attachments`、`inbox.require_controller`、`inbox.auto_start_on_controller_claim`、`inbox.max_terminal_items`；具体默认值/校验见设计 30。
- 错误/状态：non-pending 编辑/取消/steer/send_now 返回 `CONFLICT`；不存在返回 `NOT_FOUND`；队列满/内容超限/非法 reorder 返回 `INVALID_PARAMS`；controller 失效 `UNAUTHORIZED`；hook 阻断 / 启动 turn 失败时项目保持 pending，不自动循环重试。
- 崩溃/重启：pending 行不删；已 delivered 的消息与状态同事务，不重复投递；启动不自动调用模型；客户端 `session.controller.claim` 后按配置唤醒；未完成的 active turn 由现有 `recover_incomplete` 终止，已投递消息保留，下一条剩余队列可继续。
- 非目标：不迁移运行中的工具到后台（`send_now` 走统一取消管线）；不做跨会话全局队列；不做定时/延迟发送；不复制 pending inbox 到 fork；不暴露团队/后台通知的内部队列。
- 风险：`send_now` 取消可能因工具不响应而延迟，项目保持 pending 可再次取消；steer 与 compaction 交互必须以工具结果持久化后的安全边界为准；需要防止 dispatcher 递归/重复启动（单会话任务状态 + TurnRegistry 单活）。

## 10. 验收与回归计划

- 新增测试（集中 `crates/oc-core/tests/session_inbox.rs`、`src/testing/inbox/`）：
  1. 入队/列出/排序/编辑/取消/steer/权限校验/幂等 `client_request_id`/队列上限/内容与附件校验。
  2. 空闲自动投递：queue 一次一个，steer/immediate 优先；turn 结束后自动推进下一条；重启后 pending 保留，重新 claim controller 后继续；启动不自动消耗模型。
  3. 运行中 steer：仅在工具批次结果持久化后、下一次模型调用前投递；不在流式增量/工具调用中间插入；多个 steer 按 position 顺序；若 turn 直接结束则不丢，转下一 turn。
  4. send_now：空闲直接投递；运行中发起取消并等待 idle 后优先投递；原队列其他项不丢；取消后重试/重复 send_now 幂等。
  5. 崩溃/事务：模拟消息写入成功但状态更新失败（UoW 回滚）后队列仍 pending；模拟状态已 delivered 但消息未写入不可能发生（同事务）；重启后无重复消息；WAL 恢复。
  6. 并发：同会话并发 enqueue/reorder/send_now 串行化；turn 与 dispatcher 竞争；`ActiveTurnExists` 路径不丢队列。
  7. 与 checkpoint/fork 交互：`restore_conversation=true` 且 pending 非空拒绝；fork 不复制 inbox；`session.controller.claim` 唤醒行为。
  8. 事件与协议：`InboxEnqueued/Updated/Cancelled/Delivered` payload、schema 生成与 `--check`。
- 回归：`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --offline -- -D warnings`、`cargo test --workspace --offline --exclude oc-sandbox-native`、`cargo doc --workspace --no-deps --offline`、`cargo xtask schema --check`。
