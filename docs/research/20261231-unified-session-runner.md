# 调研与决策：统一 SessionRunner、持久化 Doorbell 与单会话执行循环

- 日期：2026-12-31
- 关联设计：`docs/design/harness/38-统一SessionRunner与持久化唤醒.md`
- 关联 ADR：`docs/adr/0047-unified-session-runner.md`
- 关联规则：`AGENTS.md` 第 1、2、3、5、6、7、9、10、16 节；项目 Skill `technical-selection-research`
- 调研结论：当前“散装”核心不在 Agent Step 内部，而在**外层唤醒与 turn 编排存在两套调度器**：`DefaultInboxDispatcher` 维护每会话任务循环，`OuterPolicyBus::request_wake` 每次唤醒创建一次性任务；Cron/Team 又各自通过 permit 直接调度。成熟 Agent（OpenCode、DeepSeek Harness、Codex、MiniMax Code）均把“同一会话的多次唤醒、边界检查与续跑”收敛到单一会话 driver/coordinator，并用 durable doorbell 或 wake latch 保证忙碌期与崩溃后的工作不丢失。本轮采用方案 A：引入 `SessionRunner` 作为唯一会话调度与 turn 许可入口，新增 `session_wakeups` 持久化 doorbell，合并 Inbox/Background/Subagent/Team/QuestionResume 唤醒，移除 `DefaultInboxDispatcher` 与 `OuterPolicyBus`。

## 1. 问题与约束

### 1.1 当前实现差距

1. **双调度器**：`harness/inbox/dispatcher.rs::DefaultInboxDispatcher` 维护每会话 `Notify` 任务与批次循环；`harness/driver/outer_policy/bus.rs::OuterPolicyBus::request_wake` 每次唤醒新建一个 `tokio::spawn` 任务。两者都调用 `TurnRegistry::try_start`，但拥有不同的唤醒、重试和任务生命周期语义。
2. **忙碌唤醒被丢弃**：`request_wake` 在会话忙碌时返回 `Ok(None)` 即丢弃本次唤醒；若消息在活动 turn 的下一次模型请求前未被读取，则只能等用户下一次输入。
3. **无持久化唤醒状态**：唤醒只存在内存任务/`Notify` 中；进程在“消息已写入但 turn 未启动”窗口崩溃后，除 Inbox/后台启动补投外没有统一恢复入口。
4. **任务生命周期不统一**：Inbox 每会话一个长期循环任务；外部唤醒每次一个短任务；Team 又有独立 `deliver_lead_messages` 循环。缺少唯一的“会话何时应 drain”的事实源。
5. **许可与遥测碎片化**：Inbox、Team、Cron 各自获取 `SessionTurnPermit`，唤醒指标 `wake.*` 的来源与队列语义分散。
6. **最终目标**：所有会话级执行只通过一个 `SessionRunner` 端口进入；任何来源只能“提交唤醒 + kick”，不能自行启动第二套 turn 循环。

### 1.2 必须保持的不变量

- `TurnRegistry` 仍是每会话至多一个活动 turn 的唯一互斥事实源；`SessionRunner` 不得绕过它。
- 现有语义保持：Inbox/Team 在忙碌时等待空闲后 drain；Background/Subagent/QuestionResume 在忙碌时沿用“消息已注入，由活动 turn 下一次模型步或后续 turn 读取”的语义，不额外强制开启并发/重复 turn；Cron 继续使用一次许可的 `SkippedBusy` 语义。
- Inbox 的用户输入优先级高于自治续跑；Goal 续跑遇到 pending Inbox 仍让出。
- `oc-agent` 纯状态机、`oc-core` 组合根、`oc-protocol` 0.x 固定 `0.1.0` 不因本批改变；不新增网络协议或 UI 契约。
- 正式稳定前只维护单一 baseline；新增表直接纳入 baseline，不写 v2 迁移。
- 生产文件 ≤400 行（目标 ≤300）、函数体 ≤50 行、嵌套 ≤4、参数 ≤5；测试文件 ≤500 行。
- 不新增不必要的通用依赖；优先复用 `tokio`、`SeaORM`、现有 `Repositories`/`UnitOfWork`。

## 2. 本地参考 Agent 全量调研

快照日期：2026-12-31；提交号为 `git -C references/<project> rev-parse --short=10 HEAD`。

| 项目 | 提交号 | 相关性 | 模块/文件证据 | 会话调度/唤醒设计 | 可借鉴与不采用项 |
|---|---|---|---|---|---|
| opencode | `b12e47f12d` | 最高（本轮主参考） | `packages/core/src/session/{run-coordinator,doorbell,runner/index,inbox}.ts` | `run-coordinator.ts` 定义 `Coordinator`：每 key 一个 execution/busy period，`wake` 记录 doorbell，`drain` 循环取 doorbell，`settle` 处理失败/中断/迟到唤醒；`doorbell.ts` 把 `doorbell`/`time_suspended` 持久化到 Session 表并支持 `claimAndTake`、`listRinging`；`runner/index.ts` 定义 `Position::{Fresh,Continue,BetweenTurns}` 与 `reach` | **采用**：每会话单 execution + busy period、内存/持久化 doorbell 双层、drain 后重查、失败/迟到唤醒结算、启动扫描 ringing；**不采用（本轮）**：Effect/Fiber 运行时、Position/Reach 的全量输入投影（待事件溯源阶段） |
| deepseek-harness | `e018ed8b99` | 最高 | `packages/core/agent-loop/src/{agent,inbox,runtime-context}.ts`、`docs/agent-lifecycle.zh.md` | `agent.ts` 的 driver 维护 `phase: idle/running/maintenance` 与 `wakeRequested` latch；`wakeDriver()` 在 maintenance/aborted 阶段锁存唤醒并在收敛后重放；`inbox.ts` 区分 `next-turn`/`next-step`、claim/return、turn/end 结算 | **采用**：wake latch、单 driver 串行、忙碌/维护期唤醒不丢失、`turn/end` 前 return/restore claim 的恢复思路；**不采用**：完整事件溯源 inbox projection（本批不做 Session Log 重写） |
| codex | `c38deaad74` | 最高 | `codex-rs/core/src/session/{input_queue,turn}.rs`、`session/mod.rs` | `InputQueue` 维护 `TurnInputQueue`、`pending_work_wake: Notify`、activity watch、mailbox/steer 优先级；`active_turn` 锁保证单活；`run_turn` 在采样前/中/后以 `can_drain_pending_input` 判断输入边界 | **采用**：单活 turn 锁、pending work wake、源优先级（steer > mailbox）、边界 drain；**不采用**：完整 TurnInput/mailbox 队列与 Realtime 扩展 |
| openclaude | `02223d95c6` | 高 | `src/utils/messageQueueManager.ts`、`src/query.ts` | 统一命令队列模块级单例，优先级 `now > next > later`；`query.ts` 在 query/loop 边界取队列快照并在消费后记录；无独立 per-session runner | **采用**：优先级队列与 between-turn 边界消费思路；**不采用**：全局单例队列与 React/Node 进程耦合 |
| minimax-code | `83d6ef829e` | 高 | `packages/local-runtime-v2/src/service/turn-system/queue.dispatcher.ts`、`infra/util/keyed-operation-queue.ts`、`application/session/*` | `createQueueDispatcher` 使用每会话 `requestedWake/startedWake` 计数、`running` Promise、`drain` 循环、`recoverPending`、`claim/release`、`yielded` 集合；`KeyedOperationQueue` 保证同 key 串行且失败不阻断后续 | **采用**：每会话 wake 计数合并、drain 循环终止条件、启动 `recoverPending`、同 key 串行；**不采用**：其业务 turn 队列与云同步部署逻辑 |
| pi | `a6f957f279` | 中 | `packages/agent/src/agent-loop.ts`、`packages/coding-agent/src/core/agent-session.ts` | `runLoop` 双层循环：外层 follow-up、内层 tool/steering；`getSteeringMessages` 在步骤间轮询；无持久化 doorbell | **采用**：外层 follow-up / 内层 step 的边界语义（与 Step 脊柱一致）；**不采用**：扩展 API 与内存 steering 队列 |
| grok-build | `2bdd1d6a63` | 中 | `crates/codegen/xai-grok-shell/src/session/*`（已检查会话 loop/任务实现） | 会话 loop 与任务隔离；未见独立持久 doorbell/每会话 coordinator | **不采用**：实现细节与 TS/Rust 混合运行时；仅作行为对照 |
| qwen-code | `b41dd7011d` | 中 | `packages/core/src/core/agent-loop.ts`、`packages/core/src/core/*` | 统一 query/agent loop 与工具调度；会话队列主要留在客户端/查询层 | **不采用**：不引入其 TS 运行时；无独立持久唤醒层 |
| gemini-cli | `65067659da` | 中 | `packages/core/src/core/{client,agentChatHistory}.ts` | `GeminiClient`/query loop 与 chat history 管理；无独立 SessionRunner port | **不采用**：Node/TS 客户端体系；仅参考历史存储与循环边界 |
| cline | `9989d14323` | 中 | `sdk/packages/core/src/ClineCore.ts`、`sdk/packages/core/src/*` | Task/Core 层单任务编排与工具 Hook；无每会话持久 doorbell | **不采用**：SDK 任务模型与 Node 运行时 |
| crush | `815e0190c7` | 中 | `internal/session/session.go`、`internal/agent/*` | Go 会话存储与 agent loop；未发现独立 coordinator/doorbell | **不采用**：Go 运行时；只作会话边界对照 |
| openhands | `d013c64a6b` | 低 | 仓库根与 `openhands/` 事件/运行时模块（已检查） | 以事件流驱动运行时/远程执行，非本地每会话 turn 调度器 | **不采用**：远程 runtime 与 Python 事件架构 |
| rig | `96958b725c` | 高（Rust 架构） | `crates/rig-agent/src/agent/{engine,runner}.rs`、`crates/rig-core/src/tool/*` | sans-IO `AgentRun` 状态机 + driver；无跨会话唤醒总线 | **采用**：状态机/端口分离、完成后结算；**不采用**：不引入其运行时来替代现有 `SessionRunner` |
| aider | `5dc9490bb3` | 低 | `aider/coders/*`、`aider/run_cmd.py` | 单 REPL 会话 loop；无多来源唤醒与持久队列 | 已检查排除 |
| goose | `bdaead1654` | 低（用户已降权） | `crates/goose/src/*` 会话/extension（前序核对） | 单会话执行器与扩展命令；非本轮参考重点 | 已检查排除 |
| system-prompts-leaks | `b805324127` | 非实现 | 提示词语料仓库 | 无运行时实现 | 已检查排除 |

> `references/` 全部 17 个目录逐项覆盖；不相关/低相关项均写明排除原因。

## 3. 网络检索记录

`web_search` 后端不可用；以下于 2026-12-31 使用 `curl.exe` 实际抓取官方文档与公共 API，记录 HTTP 状态与字节数。

| 日期 | 查询目的 | 来源 URL | 版本/时间 | 关键结论 | 用于决策 |
|---|---|---|---|---|---|
| 2026-12-31 | AgentScope ReAct steering/session | `https://doc.agentscope.io/tutorial/task_agent.html`（200，72,956 B） | AgentScope v1.0 在线文档 | ReActAgent 明确列出 realtime steering、parallel tool calls、State/Session Management；生命周期与输入需统一状态管理 | 验证“会话级输入/状态统一入口”方向；不引入 Python 运行时 |
| 2026-12-31 | AgentScope Hook 生命周期 | `https://doc.agentscope.io/tutorial/task_hook.html`（200，50,657 B） | AgentScope v1.0 在线文档 | Hook 覆盖 agent/reasoning/acting/reply 生命周期 | 验证生命周期边界；本轮不改 Hook |
| 2026-12-31 | OpenAI Agents SDK Runner/Sessions | `https://openai.github.io/openai-agents-python/running_agents/`（200，275,005 B）、`https://openai.github.io/openai-agents-python/sessions/`（200，217,701 B） | 2026-12-31 在线文档 | Runner 统一驱动 agent loop；Sessions 自动维护跨 run 对话历史并限制并发 session 使用 | 验证“单一 Runner + 会话状态”职责分离；不照搬 Python Session/Redis 适配 |
| 2026-12-31 | PydanticAI Hooks/Message History | `https://ai.pydantic.dev/hooks/`（200，260,533 B）、`https://ai.pydantic.dev/message-history/`（200，458,085 B） | 2026-12-31 在线文档 | run/model/tool 全阶段 Hooks；Message History 是上下文来源 | 验证外层调度应独立于模型/工具执行；不采用其 graph/DI |
| 2026-12-31 | LangGraph 持久化与中断 | `https://docs.langchain.com/oss/python/langgraph/overview`（200，289,170 B） | 2026-12-31 在线文档 | 明确 Persistence/Checkpointers/Interrupts/Fault tolerance 能力 | 验证崩溃恢复必须有持久化状态；不引入 Python 图运行时 |
| 2026-12-31 | Mastra Agent 文档 | `https://mastra.ai/docs/agents/overview`（200，102,647 B） | 2026-12-31 在线文档 | Agents 统一工具/记忆/工作流/Streaming 入口 | 验证文档型产品也收敛到 agent 入口；不采用其 TS 框架 |
| 2026-12-31 | Rust crate 候选检索 | `https://crates.io/api/v1/crates?q=session%20runner`、`q=agent%20loop`、`q=doorbell%20queue`、`q=work%20queue%20coalescing` | crates.io 2026-12-31 | `adk-runner 3.1.0`（92,076 下载，Apache-2.0，仓库 `zavora-ai/adk-rust`，826 stars，最新 v3.1.0 2026-12-23）；`hatchling-loop 0.14.0`（3,078 下载，AGPL-3.0-or-later）；未发现与现有 `StateMachineAgentLoop`/`TurnRegistry`/SeaORM 会话表匹配的 drop-in doorbell/coordinator crate | 复用现有 `tokio`/SeaORM 实现领域端口；不引入完整 ADK 运行时或 AGPL 依赖 |

## 4. 外部 Agent 框架对比

| 框架 | 组织机制 | 对 OpenCreative 的启示 | 不采用项 |
|---|---|---|---|
| AgentScope | ReActAgent + State/Session Management + realtime steering + Hooks | 会话状态/输入/生命周期必须由统一入口管理；steering 属于边界输入 | Python 运行时、Session 投影 |
| OpenAI Agents SDK | Runner 单入口 + Sessions 维护跨 run 历史 | Runner 与会话存储正交；会话只提供事实源，调度由 Runner 负责 | Python SDK、Redis/SQLAlchemy Session 适配 |
| PydanticAI | Run/Node/Model/Tool Hooks + Message History | 外层调度与内层执行 Hook 分层；历史存储不是调度器 | Python DI/Graph |
| LangGraph | Graph + Checkpointer + Interrupts | durable state 与 interrupt 恢复应由持久层支撑 | 不引入图运行时；仅采用持久 doorbell 思路 |
| Mastra | Agent 统一入口 + Memory/Workflow | 产品入口需统一，避免多个子系统自行驱动 | TS 框架 |
| ADK-Rust（外部 Rust 候选） | `adk-runner`/`adk-rust` 提供 Agent 执行 runtime、durable runs | 证明 Rust 生态存在 runner 组件，但其会话模型/工具/模型/持久化与 OpenCreative 现有端口和 DDD 存储不一致，且引入成本大于自研领域适配 | 仅作候选评估，不引入整包 |

## 5. 理论基础与标准映射

| 来源 | 核心结论 | 落地映射 | 边界/不适用 |
|---|---|---|---|
| SEDA（Welsh, Culler, Brewer, SOSP 2001，DOI `10.1145/502034.502057`） | 以队列、阶段和有界并发解耦输入与服务；避免无界并发/回压 | 每会话单 worker + 有限 `Notify` + 有界待处理源集合；不新增每唤醒任务 | SEDA 面向服务阶段吞吐；本地会话只需单会话串行与去重，不做通用阶段管线 |
| Lamport 1978（DOI `10.1145/359545.359563`） | 单写者/逻辑顺序决定确定性事件顺序 | 同一会话内“取 doorbell → 获取 turn permit → drain → 释放”单调顺序；`TurnRegistry` 单活 | 不实现分布式逻辑时钟；本地 SQLite 单写者+进程内协调已足够 |
| Rollback-Recovery Survey（Elnozahy 等，ACM CSUR 2002，DOI `10.1145/568522.568525`） | 检查点/日志/重放需明确恢复边界与非幂等副作用 | `session_wakeups` 持久化“尚欠一次 drain”；启动 `recover_pending` 只重排 drain，不重放已执行命令 | 不实现消息日志回滚；Mark terminated/合成工具结果由既有机理负责 |

## 6. 候选组件成熟度矩阵

| 候选 | 版本/来源 | 许可证 | 维护/采用 | 功能匹配 | 结论 |
|---|---|---|---|---|---|
| `tokio`（现有） | workspace 锁定 | MIT | Rust 异步事实标准 | `Notify`/`watch`/`Mutex`/task | **复用**：每会话 worker、wake notify、shutdown |
| `sea-orm` / SQLite（现有） | workspace 锁定 | MIT/Apache-2.0 | 项目 DDD 持久层 | 新 `session_wakeups` 表、事务/overlap | **复用**：doorbell 持久化；不引入 Redis/消息队列 |
| `serde` / `serde_json`（现有） | workspace 锁定 | MIT/Apache-2.0 | 事实标准 | 配置/事件复用 | **复用**：不用于新表枚举存储（用稳定字符串） |
| `adk-runner` | 3.1.0 / crates.io | Apache-2.0 | 92,076 downloads；826 stars；2026-12-23 发布 | 完整 Agent runtime；与现有 `StateMachineAgentLoop`/`TurnRegistry`/SeaORM 冲突 | **不引入**：运行时迁移成本高、无法保持现有端口/事件/审批/沙箱合同 |
| `hatchling-loop` | 0.14.0 / crates.io | AGPL-3.0-or-later | 3,078 downloads；新库 | 循环工具调用；无会话 doorbell/持久化 | **不引入**：许可证与架构不匹配 |
| 通用 keyed/distributed queue crate | crates.io 检索 | — | 多为网络/分布式队列或通用 actor 框架 | 本地单进程 SQLite 场景下过重 | **不引入**：现有 `tokio` + DDD repository 足够；避免双写与序列化边界 |

**复用/自研边界**：doorbell、去重、会话 drain、turn permit 协调属于 OpenCreative 领域编排，自研；底层并发原语复用 `tokio`，持久化复用 SeaORM/SQLite，不引入新依赖。

## 7. 方案对比

### 7.1 方案 A（推荐）：统一 SessionRunner + 持久化 Doorbell

- 新增 `SessionRunner` 端口与 `DefaultSessionRunner`：
  - `try_start` 返回 `SessionTurnPermit`（唯一 turn 许可入口）；
  - `request_wake` 合并唤醒、确保每会话一个 worker；
  - `recover_pending` 扫描持久 doorbell 与 pending Inbox；
  - worker 按“取 doorbell → 获取 permit → drain → 重新检查”运行。
- 新增 `session_wakeups(session_id, source, created_at_ms)` baseline 表与 `SessionRunnerRepository`。
- 所有来源在写入消息/Inbox 的同一 UoW 内标记 doorbell；`request_wake` 只负责 kick + 幂等保存（防止遗漏）。
- 忙碌策略：Inbox/Team 等空闲后重试；Background/Subagent/QuestionResume 保持既有“忙碌注入、活动 turn 读取”语义；Cron 保持 `SkippedBusy`。
- 删除 `DefaultInboxDispatcher`、`SessionInboxDispatcher` 与 `OuterPolicyBus`；`InboxService`、Cron、Team、Background、Subagent 全部依赖 `SessionRunner` 端口。
- 收益：单一许可/调度事实源、无界任务消失、持久恢复、可观测统一、为后续 Session Log/完整 runner 铺路。
- 代价：新增一张表与仓储/DDD 测试；需要更新多个 runtime 字段与测试夹具；需核对 Team/Question 交互。

### 7.2 方案 B：仅内存统一 Runner

- 合并两套调度器到单 `SessionRunner`，但不新增持久 doorbell。
- 收益：改动小，无 schema。
- 代价：崩溃窗口仍可能丢失唤醒；无法满足“跨重启恢复”与工业级要求；后续引入持久 doorbell 需要再次改接口/表。

### 7.3 方案 C：引入完整外部 Runner/工作流引擎

- 采用 ADK-Rust / 通用 actor/workflow crate 或重写为 Effect 式运行时。
- 收益：现成调度器/durable execution。
- 代价：与 `oc-agent` 纯状态机、既有 SeaORM DDD、审批/沙箱/事件契约冲突，迁移面远超一批能力；不符合依赖方向与“不复制第三方源码”规则。

## 8. 用户确认

- 确认方式：Default 模式仍无可用的选项式 ask-user-question 工具；用户已要求“继续”并沿用前序设计采用推荐方案。按 `AGENTS.md` 9.8 记录无法询问原因，采用推荐方案 A。
- 关联 ADR：`docs/adr/0047-unified-session-runner.md`。

## 9. 自我否定批评

1. **“为什么不保留 OuterPolicyBus，再加一个 runner？”** 那仍是双事实源：Inbox 任务和外部唤醒任务仍可能竞争、丢 wake、出现两套指标。必须删除旧类型并替换全部调用方，不做兼容层。
2. **“新表 `session_wakeups` 是否过度设计？”** Inbox 的 pending 行已持久化，但 Background/Subagent/Team/QuestionResume 没有统一“欠一次 drain”状态；仅靠内存 `Notify` 无法在崩溃后恢复。单表两列 + 复合主键比在每类消息上增加状态字段更小、更清晰，且不与协议 Session DTO 耦合。
3. **“忙碌时强制再跑 turn 会不会重复？”** 会。因此明确沿用现有语义：Background/Subagent/QuestionResume 忙碌时由活动 turn 读取；只有 Inbox/Team 在空闲边界需要继续 drain。Runner 不擅自改变各来源的 busy 契约。
4. **“持久 doorbell 与消息写入是否原子？”** 必须原子。把 `mark_wake` 放进与 Inbox/通知/回答/团队消息相同的 UoW；如果 UoW 回滚则 doorbell 一并回滚。`request_wake` 的异步重复 mark 只作兜底，不作为唯一持久化路径。
5. **“是否重复造轮子？”** 检索 `crates.io` 后没有适合现有端口/DDD 模型的 drop-in；OpenCode 的实现依赖 Effect/Fiber 与自身 Session 表，DeepSeek/Codex 依赖事件溯源或完整 InputQueue。我们只自研领域编排，复用 Tokio 与 SeaORM；不引入整包 runner。
6. **“是否会破坏 Team/Problem 恢复？”** Team 既有的 mailbox claim 需保留原子性；若把 Team 改为纯 wake 而不先 claim，会丢失消息。团队投递必须在同一 UoW 完成 claim→append→mark wake，再 kick；Question 恢复必须保留 tool_result 配对和恢复续跑语义。
7. **“是否有更小切口？”** 可先只改 Inbox，但用户明确反馈“各子系统各自调度、散装”；只合并 Inbox 无法解决外部唤醒任务与持久恢复。本批保持范围在调度层，不触碰模型流式、工具并发、事件溯源。
8. **“启动恢复会不会自动调用模型破坏现有测试？”** 现有测试要求控制器 claim 前不自动推进；`recover_pending` 只恢复 doorbell 并 kick，runner 仍按 `inbox.require_controller` 与 pause 状态判断可运行性，不绕过权限/暂停。

## 10. 实现边界、风险与不采纳项

- 目标：
  - `SessionRunner` 端口 + `DefaultSessionRunner`（worker、drain、permit、wake、recover）；
  - `session_wakeups` 表、实体、Mapper、Repository、baseline、契约测试；
  - 删除 `DefaultInboxDispatcher` / `SessionInboxDispatcher` / `OuterPolicyBus` 及旧路径；
  - Inbox、Background、Subagent、Team、QuestionResume 接入统一 runner 与 UoW doorbell；
  - `CoreService::recover_pending_wakes` 与 CLI 启动调用；
  - 现有全部测试迁移并新增忙于唤醒、持久恢复、doorbell 幂等/原子性测试。
- 非目标（后续）：完整事件溯源 Session Log/`deriveMessages`、流式模型+工具并发、Goal 与 Runner 的更深层统一、跨进程多 worker 租约化 session runner、Team pending mailbox 启动扫描（本轮只保证投递任务原子 claim+mark wake）。
- 风险：新增表是 baseline 变更；需要确认所有旧测试对 busy 语义/请求次数/消息顺序的断言；删除旧类型需全量替换 import 与测试夹具；runner 后台任务不得在测试结束时遗留孤儿任务（提供 shutdown 并等待 idle）。
- 回滚：开发期 0.x 无旧库兼容；回滚需整体回退该提交与 baseline 表；不提供双读/双写。

## 11. 验收与回归计划

- 仓储/迁移：`session_wakeups` 幂等 mark、`list_wakes` 排序、`take_wakes` 原子清空、`list_wake_sessions`、外键级联、全新库建库测试。
- 调度：每会话单活许可、事务后 wake 不丢失、忙碌 Background/Subagent 不开并发 turn、Inbox/Team 等待空闲后 drain、多个唤醒合并、Worker 关闭无孤儿任务。
- 恢复：服务重启后 doorbell + 消息恢复；pending Inbox 仍遵守 `require_controller`；Question 恢复仍补齐 tool result 并续跑。
- 兼容/回归：`session_inbox*`、`background*`、`subagent*`、`team*`、`cron*`、`question_recovery`、`goal*`、`harness_recovery`、`concurrency_stress` 全部通过。
- 门禁：`cargo fmt --all`、workspace Clippy、workspace tests、`cargo xtask schema --check`、`cargo xtask check`。

## 12. 实施结果（2026-12-31）

- **领域与持久化**：新增 `domain/repositories/session_runner.rs`（`WakeSource`、`SessionRunnerRepository`）并接入 `Repositories.session_runner`；单一 baseline 新增 `session_wakeups(session_id, source, created_at_ms)` 复合主键表、实体、Mapper 与 `SqliteSessionRunnerRepository`（幂等 upsert、稳定 list、事务 take、待恢复会话列表）。
- **统一调度**：新增 `harness/session_runner/{ports,permit,runner,drain}.rs`：`SessionRunner` 端口、`DefaultSessionRunner`、`SessionTurnPermit`；每会话单 worker（空闲退出 + `AtomicBool` pending 防丢 kick）；`request_wake` 合并唤醒；`try_start` 委托 `TurnRegistry` 单活许可；`drain_step` 按来源决定是否等待空闲；`recover_pending` 扫描 doorbell 与 pending Inbox。
- **接线与去重**：删除 `OuterPolicyBus`、`DefaultInboxDispatcher`、`SessionInboxDispatcher` 与旧 `outer_policy::bus`；Goal/Inbox 让出迁移到 `driver/continuation.rs`；Inbox 入队/steer/send_now/resume/controller claim、后台通知、子代理通知、Team lead 投递、Question 恢复均在 UoW 内写 doorbell 并 `request_wake`；Cron 保持直接 permit/`SkippedBusy`；Team 投递等待 lead 空闲后 `claim+append+doorbell+kick`，不再自行执行 turn；`CoreService::recover_pending_wakes` 与 CLI 启动恢复接入。
- **测试**：新增 `tests/session_runner.rs`（单活许可、doorbell 唤醒、多来源合并、忙碌清空、重启恢复）、`tests/session_wakeups.rs`（幂等/排序/原子取出/外键失败）与 `common/team_support.rs`/`common/cron_support.rs` 迁移；`session_inbox*`、`background*`、`subagent*`、`team*`、`question_recovery`、`cron_scheduler`、`goal_continuation` 回归通过。
- **已执行验证**：`cargo fmt --all`、`cargo clippy --workspace --all-targets --offline -- -D warnings`、`cargo test --workspace --offline`、`cargo xtask schema --check` 与 `cargo xtask check` 全部通过。
