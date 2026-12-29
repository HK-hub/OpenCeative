# 调研与决策：s13 补全（后台任务 SQLite 持久化与完成自动回灌）

- 日期：2026-12-29
- 关联需求/设计：`docs/design/harness/05-工具与执行系统.md`（后台任务后续）、`docs/design/harness/03-AgentLoop与运行时.md`（turn 注入/唤醒）、`docs/design/harness/14-配置中心与执行环境.md`（配置中心）、`docs/design/harness/08-事件持久化与恢复.md`；`docs/research/20261228-background-tasks.md`（s13 首批：内存实现、4 工具、3 配置）
- 关联规则：`AGENTS.md` 第 7、9、10、11 节；`.agents/skills/technical-selection-research/SKILL.md`
- 状态：**已实施并通过门禁，用户已验收（2026-12-29）；选项工具在 Default 模式不可用，已记录原因并采用推荐方案 A（见 §8）**
- 调研结论（推荐方案 A）：
  1. **SQLite 持久化（SeaORM DDD）**：新增 `background_tasks` 表（`id` PK、`session_id` FK→sessions 级联、`command`、`status`、`exit_code`、`started_at_ms`、`finished_at_ms`、`total_bytes`、`output_truncated`、`output BLOB` 终态尾部字节）。启动时插入 `running` 行；进入终态时同一条记录写入状态/退出码/结束时间/输出计数/尾部输出字节快照；进程启动时把遗留 `running` 行标为新增状态 `interrupted`（不跨重启重附着进程，不补投完成通知）。
  2. **端口与实现**：`BackgroundStatus` 增加 `Interrupted`；`BackgroundTaskManager` 的 `list`/`output` 改为异步（可回退查询持久化记录），新增 `recover_interrupted()`；将 `InMemoryBackgroundTaskManager` 重命名为 `DefaultBackgroundTaskManager`（持有 `BackgroundTaskRepository`、`BackgroundSettings`、`Clock`、可选 `BackgroundCompletionSink`），删除旧名不做兼容。`BackgroundTaskRepository` 端口 + `SqliteBackgroundTaskRepository`。
  3. **完成自动回灌**：新增 `BackgroundCompletionSink` 端口（`on_completed(BackgroundCompletion) -> BackgroundFuture<()>`），管理器在监视任务完成持久化后调用；默认实现 `DefaultBackgroundCompletionSink` 格式化 `<background-task-result id/session_id/status/exit_code/output_truncated>` harness 消息（不可信外部数据提示、`max_tool_output_chars` 截断），以 `MessageRole::User` 追加到所属会话；空闲会话经 `TurnRegistry::try_start` + `StateMachineAgentLoop::run_injected_turn` 自动开新 turn，忙碌会话仅保留消息由当前 turn 下一次模型步读取（与子代理完成通知完全一致）。`background_start` 后模型无需轮询。
  4. **配置与装配**：新增 `tools.background_auto_deliver`（boolean，默认 true，配置总数 110 → 111，`BackgroundSettings.auto_deliver`）；`Harness` 新增 `background: Arc<dyn BackgroundTaskManager>` 字段；`assemble_tools` 先创建空 `InMemoryToolRegistry` 再构造带投递 sink 的后台管理器（sink 共享同一注册表克隆用于注入 turn），随后注册内置工具；`CoreService::recover_background_tasks()` 由 CLI `serve` 启动时调用（类似 Cron `recover_interrupted`）。
  5. **工具**：`background_list`/`background_output` 适配异步端口，重启后仍可列出历史任务并读取终态输出（`interrupted` 返回空输出）；`background_start`/`background_kill` 语义不变；工具总数保持 47；不改变对外协议 DTO/schema（`PROTOCOL_VERSION` 保持 `2026-12-28.1`）。
  6. **非目标**：跨重启重新附着存活子进程/pid 守护、持久 outbox 跨重启补投完成通知、运行中输出周期刷写/独立日志文件、后台 PTY、批量等待、Cron/Team 后台任务统一注册表。

## 1. 问题与约束

- 问题（s13 首批遗留，已在 `docs/research/20261228-background-tasks.md` 方案 C 明确延后）：
  1. 后台任务仅存在于进程内存：Core 重启或崩溃后任务历史、终态与输出全部丢失，`background_list` 无法审计；遗留运行中的子进程状态不可知。
  2. 任务完成不会通知模型：模型必须主动 `background_output` 轮询才能得知结果，与 Claude Code（退出后重新唤起）、DeepSeek `completionDelivery=wakeup`、Mastra follow-up turn、OpenCode `<background-result>`、AgentScope MessageBus wakeup、rig `notify_idle` 等主流实现不一致。
  3. s20 综合 Agent 流程明确要求 “background notifications：后台任务完成后把通知注入 messages（LLM 前）”。
- 目标：后台任务生命周期与终态输出进入 SQLite 唯一真相源；启动恢复标记中断；进程内完成时自动向所属会话注入 `<background-task-result>` 并在空闲时唤醒 turn；可由配置关闭；工具与 Harness 装配实际接线。
- 非目标：进程重附着/跨重启重新接管运行中的子进程（需平台专用 pid/句柄持久化与权限模型）；持久化通知 outbox 与重启补投；运行中输出落盘；后台 PTY 交互；多任务批量等待；输出落独立日志文件（会引入额外清理与路径安全策略）。
- 不可违反的不变量：
  1. SQLite 是唯一真相源；新表只进单一 `baseline`；DDD 实体/Mapper/仓储/端口齐全；SQL 只在仓储实现。
  2. 后台进程仍必须经 `ExecutionEnvironment::spawn_streaming` 启动（沙箱与 fail closed 同策略），持久化与通知不得绕过。
  3. 完成通知必须标注为 harness 注入而非用户输入；后台输出视为不可信外部数据；通知正文受 `max_tool_output_chars` 约束。
  4. 唤醒会话复用 `TurnRegistry` 单活守卫与 `run_injected_turn`，不得绕过 turn 生命周期、预算或并发约束；忙碌会话只写入消息，不并发开第二个 turn。
  5. 所有后台任务（读取/监视/投递）不得跨 `.await` 持有 `std::sync::Mutex`；监视任务在终态后完成持久化与投递即退出。
  6. 开发阶段不做内部兼容：旧名 `InMemoryBackgroundTaskManager` 直接删除；端口签名变化同步更新全部调用方与测试。

## 2. 本地参考 Agent 全量调研

快照日期：2026-12-29；提交号为各 `references/<project>` 的 `git rev-parse --short=12 HEAD`。

| 项目 | 提交号 | 相关性 | 证据路径 | 设计模式/算法/数据结构 | 依赖/SDK/测试 | 可借鉴与不适用项 |
|---|---|---|---|---|---|---|
| aider | `5dc9490bb35f` | 不相关（已检查排除） | 全仓检索 `background-result|task_notification|run_in_background|BackgroundTask|job_output` 无命中 | 无后台进程任务抽象 | — | **不采用** |
| claude-code | `ff48a07d3757` | 直接相关（语义/提示词） | `references/system-prompts-leaks/Anthropic/claude-code/claude-code-fable-5.2.md:932,971,1502`（`run_in_background` 跨 turn 运行、退出后重新唤起 agent、“不要轮询输出文件”）；`references/claude-code/CHANGELOG.md:54-57,130,185,204`（后台工作启动下一 turn、`-p` 等待后台工作结束、`earlier_results`） | Bash `run_in_background` + `BashOutput` 有限等待；完成重新唤起 agent；提示词禁止轮询 | 提示词快照与变更日志 | **采用**：退出后自动回灌/唤醒、提示词指引“不要轮询”；**不采用**：Monitor 流式工具（本批不需要） |
| cline | `9989d14323e8` | 低（已检查排除） | 全仓检索后台任务关键词无命中（仅 CLI hub/Zen mode 后台派发，非模型 shell 任务） | 无后台进程任务管理器 | — | **不采用** |
| codex | `c38deaad7415` | 相关（进程管理） | `codex-rs/core/src/unified_exec/{process_manager.rs,process_state.rs,output.rs,async_watcher.rs}`（`BackgroundTerminalInfo`、`OutputRetention::UntilExit`、`OutputDrainPolicy::BoundedAfterExit`、`list_processes`、退出后短暂排空读取）；`codex-rs/tui/src/app/tests/background_exit_tests.rs` | 内存进程管理器 + HeadTail 输出 + `Notify` 等待 + 有界退出排空；退出作为事件/命令项发布；未见 SQLite 持久化后台任务注册表 | Rust/Tokio；`process_manager_tests.rs` | **采用**：终态前有界排空、内存态与终态事件模型；**不采用**：统一 exec 会话/PTY `write_stdin`、跨进程 exec-server |
| crush | `815e0190c71d` | 直接相关（完成报告注入） | `internal/agent/job_report.go`（`reportJob`/`jobReport`：任务完成自动向发起会话报告，折叠到进行中 turn 或启动新 turn，避免模型轮询或阻塞）；`internal/shell/background*.go`（`BackgroundShellManager` 内存管理） | 完成报告含 Command/outcome/耗时/输出；会话锁串行化多个同时完成报告；会话已删除则丢弃报告 | Go；`internal/shell/background_test.go`、`job_report` 相关测试 | **采用**：自动报告格式（命令/结果/输出）、写入会话并在空闲时起 turn、会话删除时安全丢弃；**不采用**：Go 会话锁实现方式（本仓用 `TurnRegistry`） |
| deepseek-harness | `e018ed8b99ec` | 直接相关（完成投递语义最完整） | `packages/jobs/tool-jobs/src/index.ts:32-67,239-265,320-460`（`CompletionDelivery = 'quiet' | 'wakeup'` 默认 `wakeup`、`maxConsecutiveWakes` 预算、`inlineOutputBytes`、`deliverSettlement`：忙碌 owner 下一步注入、空闲 owner `followup(message)` 唤醒；模型自身 `job_output` 等待已收集或 `job_kill` 的 settlement 不再重复通知）；`packages/jobs/jobs-local/src/{index,ring,events}.ts`；`docs/config-catalog.md` | Job 注册表 + 有界环形输出 + 事件订阅；settlement 事件与 `awaited`/`killedByModel` 去重；系统提示片段教模型不要忙等轮询 | TypeScript；`packages/jobs/**/tests` | **采用**：`wakeup` 默认与配置开关、忙碌注入/空闲唤醒、输出内联上限、系统提示不轮询；**不采用**：turn 预算计数、`awaited` 精细去重（本批实现边界见 §9） |
| gemini-cli | `65067659da4d` | 相关（后台进程历史/日志） | `packages/core/src/tools/shellBackgroundTools.integration.test.ts`（`ListBackgroundProcessesTool`/`ReadBackgroundOutputTool`、`ShellExecutionService.backgroundProcessHistory` 为内存 `Map`、临时目录日志、`getShellBackgroundCompletionBehavior: 'silent'`）；`integration-tests/shell-background.test.ts` | 后台进程登记在内存 Map，输出写临时目录文件，完成后可静默不通知 | TypeScript；集成测试 | **采用**：列表/读输出分离与日志清理意识；**不采用**：仅内存 Map/临时文件（无 SQLite 真相源）、静默完成行为（默认应唤醒） |
| goose | `bdaead165409` | 不相关（已检查排除） | 全仓检索 `background-result|task_notification|run_in_background|BackgroundTask|job_output` 仅桌面设置命中 | 无模型侧后台 shell 任务体系 | — | **不采用** |
| grok-build | `2bdd1d6a6369` | 相关（任务通知文案） | `crates/common/xai-tool-types/src/task.rs`（`run_in_background`、`task_id`、`format_subagent_completed`、后台任务通知与检索行）；`crates/codegen/xai-chat-state/src/...`（通知投影） | 后台子任务注册表 + 完成通知/检索工具；任务 id 与 tool call 解耦 | Rust；单测 | **采用**：完成通知统一格式与任务 id 引用；**不采用**：与 chat-state 强耦合的通知通道 |
| minimax-code | `83d6ef829e74` | 相关（端口化存储） | `packages/agent-modules/background-task/src/{types.ts,manager.ts,in-memory-store.ts,in-memory-output-store.ts}`（`TaskStore`/`TaskOutputStore` 端口注入，默认内存实现；状态 patch；输出分块） | 管理器依赖可替换 Store 端口；`ownerSessionId` 归属 | TypeScript；单测 | **采用**：存储端口化（本仓 DDD 仓储）、状态 patch 语义；**不采用**：内存默认实现（本仓要求 SQLite 唯一真相源） |
| openclaude | `02223d95c6c8` | 相关（后台 shell 生命周期） | `src/tools/MonitorTool/MonitorTool.ts`（后台命令逐行流式通知）；`README.md`（`--bg`/`ps`/`logs -f`/`kill`/`wait --timeout` 与 print 模式等待后台）；`CHANGELOG` 中 background session 相关条目 | 后台会话/进程独立于 turn；等待超时可配置；终态展示退出码/信号/kill | TypeScript；测试 | **采用**：独立于 turn 的生命周期、终态区分；**不采用**：跨进程守护后台会话（本批仅同进程 + 持久化记录） |
| opencode | `b12e47f12dbd` | 直接相关（SQLite job + outbox） | `packages/core/src/job/sql.ts`（`job` 表：`notification_id` PK、`session_id`、`kind`、`status`、`output`、`recovery` JSON、时间戳与索引）；`job.ts:131-221`（`unacknowledgedBackground` outbox、`acknowledged` Deferred、`cancelSession quiet`、recovery）；`job/recovery.ts`；`session/background-result.ts`（`<background-result>` 渲染）；`session/background.ts`；`session/compaction-background.ts`（压缩检查点列出运行中后台工作）；`tool/plugin/shell.ts` | SQLite 持久 job 表 + 未确认完成通知 outbox；重启按 `recovery` 重建；`<background-result kind=...>` 注入；结束前需收集运行中任务 | TypeScript/Drizzle/SQLite；`test/job*` | **采用**：SQLite `job` 表持久化状态/输出、`<background-result>` 包装、终态可查、压缩检查点意识；**不采用**：通知 outbox 跨重启补投、进程重附着 recovery（本批列后续） |
| openhands | `d013c64a6b05` | 不相关（已检查排除） | 全仓检索后台任务关键词无命中 | 无 | — | **不采用** |
| pi | `a6f957f279b5` | 不相关（已检查排除） | `packages/env/docs/protocol.md:209`、`kept-terminal.test.ts:315`：仅终端关闭时清理后台作业/进程组 | 无模型可用的后台任务管理器 | — | **不采用** |
| qwen-code | `b41dd7011df8` | 低（子代理后台通知） | `docs/developers/tools/task.md`（`run_in_background` 子代理完成通知、`list_agents`/`send_message` 续聊）；无 shell 后台进程持久化实现 | 后台子代理通知/续聊模型 | TypeScript；集成测试 | **不采用**（主题是子代理，不是 shell 后台任务；通知文案可参考） |
| rig | `96958b725c2c` | 直接相关（同栈参考） | `corpus/base/src/background_jobs.rs:1-140,534-564,646-659`（`AgentJobs(saved with session)`、`JobRecord{pid,log,state,started/ended}`、`JobState::{Running,Exited,Killed,Lost}`、输出写日志文件、完成 `Deliver` Note/Steer、`notify_idle` 开启空闲唤醒、`survive_reload` 重附着与 `Lost` 标记） | 会话持久化 JobRecord（log 文件 + pid/status 文件）；退出后 `Deliver` 写 Note 或 Steer 起 turn；`/reload` 可重附着，重启丢失标 `Lost` | Rust（Bevy ECS 不可复制）；单测 | **采用**：`notify_idle` 空闲唤醒、`Lost/Interrupted` 重启状态、完成文本摘要（命令/退出/尾部输出）；**不采用**：独立日志文件 + pid 重附着与 Bevy ECS |
| system-prompts-leaks | `b805324127e6` | 相关（提示词语义） | `Anthropic/claude-code/claude-code-fable-5.2.md:932`（后台命令退出后重新唤起、不要轮询）；`xAI/grok-build.md`（后台任务通知/检索语义） | 厂商提示词明确“后台完成会通知，勿轮询输出文件” | 文本语料 | **采用**：系统提示/工具描述强调完成后自动通知、无需轮询；**不采用**：厂商原文 |

## 3. 网络检索记录

检索日期：2026-12-29。沿用前序已确认的网络能力边界（`raw.githubusercontent.com`/`arxiv.org` 在部分网络不可达时改用 GitHub API/OpenAlex/本机浅克隆；外部仓库浅克隆位于 `target/ext/`，非产品目录）。

| 日期 | 查询词/目的 | 来源 URL/文献 | 版本/提交/年份 | 关键结论 | 用于决策 |
|---|---|---|---|---|---|
| 2026-12-29 | 外部框架后台任务实现核对 | `git clone --depth 1 --filter=blob:none --no-checkout` 到 `target/ext/` 后 `git show`（仓库 URL 见 §4） | AgentScope `a6a0774a7721`、PydanticAI `5f2e1892f344`、Mastra `450432e286c4`、OpenAI Agents SDK `3507c80d4158` 等 | AgentScope 完成后经 MessageBus inbox/wakeup 投递；Mastra 持久化 storage + 完成后写 memory 并起 follow-up turn / notification signal；PydanticAI 将结果作为 `BackgroundToolResultPart` 入队下一次请求 | 完成自动回灌与空闲唤醒设计 |
| 2026-12-29 | 后台任务完成投递/持久化语义 | DeepSeek `packages/jobs/tool-jobs/src/index.ts`（`completionDelivery=wakeup|quiet`、`maxConsecutiveWakes`、settlement 去重）；OpenCode `packages/core/src/job/sql.ts`、`job.ts`、`session/background-result.ts`（SQLite `job` 表 + 未确认通知 outbox + recovery）；rig `background_jobs.rs`（`JobRecord`/`AgentJobs`、`notify_idle`、`survive_reload`/`Lost`）；Crush `job_report.go`（完成报告折叠/起 turn） | 各引用仓库提交见 §2 | 主流实现共同点：持久化任务记录、终态摘要/输出回灌、忙碌注入/空闲唤醒、重启将旧运行任务标 `Lost/Interrupted` | 方案 A 范围与状态模型 |
| 2026-12-29 | 事务性 Outbox 模式边界 | `https://microservices.io/patterns/data/transactional-outbox.html`（HTTP 200，2026-12-29 抓取） | Chris Richardson，microservices.io | 状态变更与待发消息同事务落库、后台投递可重试；解决“写库成功但通知丢失” | 记录为本批限制：只持久化终态与输出，不实现持久 outbox 跨重启补投（后续） |
| 2026-12-29 | 理论与文献元数据核验 | OpenAlex `https://api.openalex.org/works/https://doi.org/{doi}`（2026-12-29 查询） | ReAct DOI `10.48550/arXiv.2210.03629`（2023，cited 17739）；SWE-agent DOI `10.48550/arXiv.2405.15793`（2024，cited 4821）；AI Agents That Matter DOI `10.48550/arXiv.2407.01502`（2025，cited 743）；Little's Law DOI `10.1287/opre.9.3.383`（1961，cited 4206）；Sagas DOI `10.1145/38713.38742`（1987，cited 875） | 背景观察回灌、ACI 工具反馈、成本/可靠性权衡、有界并发与补偿/恢复语义 | §5 理论映射 |

## 4. 外部 Agent 框架对比

| 框架/项目 | 版本/提交 | 架构与机制 | 依赖/组件 | 优势 | 代价/风险 | 对 OpenCreative 的适配性 |
|---|---|---|---|---|---|---|
| AgentScope `agentscope-ai/agentscope` | `a6a0774a7721`（stars 38122，Apache-2.0） | `src/agentscope/app/_manager/_background_task_manager.py`：`BackgroundTask`/`BackgroundTaskRecord`、`TaskStatus{running,completed,failed,cancelled}`、`_MAX_RETAINED_TASKS=50`、`ToolStop` 取消；完成结果经 `MessageBus` inbox + `WakeupDispatcher` 投递（与团队消息同路径） | Python asyncio；MessageBus | 完成后唤醒任意进程的 dispatcher；终态留存裁剪；跨进程通知语义清晰 | 任务本体仍是 asyncio task（不落 SQLite，重启丢失）；整工具 offload 模型与本仓不同 | **采用**：完成结果走会话 inbox/唤醒路径、终态留存策略；**不采用**：跨进程 MessageBus 与整工具 offload |
| Mastra `mastra-ai/mastra` | `450432e286c4`（stars 30412） | `docs/src/content/en/docs/harness/background-tasks.mdx`：`backgroundTasks{enabled,globalConcurrency,perAgentConcurrency,backpressure,defaultTimeoutMs}`；**要求 storage 后端，任务持久化以跨重启存活**；完成后结果写 memory 并起 follow-up turn；`untilIdle` 流与 `notifyAgentOnFinish` 信号；`_background` 参数 disposition `foreground/awaited/deferred` | TypeScript + storage（LibSQL 等） | 持久化任务状态/结果/挂起数据；完成后自动 follow-up；通知与流协调避免重复 | 独立 storage 与 memory 两套需要协调；本仓本地 SQLite 即真相源 | **采用**：SQLite 持久化任务状态/结果 + 完成后 follow-up/通知（忙碌注入、空闲唤醒）、可关闭自动通知；**不采用**：queue/backpressure 调度与 suspension |
| PydanticAI `pydantic/pydantic-ai` | `5f2e1892f344`（stars 21996，MIT） | `docs/harness/background-tools.md` + `src/pydantic_ai_harness/pydantic_ai_harness/background_tools/`：慢工具立即返回 started+task id，完成时把 `BackgroundToolResultPart` 入队到下一次模型请求；early stop 取消未完成；`RunningCalls(on_complete=...)` | Python | 结果作为模型输入自然回灌，无需模型轮询；取消语义明确 | 只做工具级结果注入，不管理 shell 输出偏移/持久化 | **采用**：完成结果入队为下一次模型输入（本仓以会话消息实现）；**不采用**：工具级 offload |
| OpenAI Agents SDK `openai/openai-agents-python` | `3507c80d4158`（stars 31639，MIT） | 树检索仅 `examples/agent_patterns/background_booking.py` 应用层异步示例；无内置后台 shell 任务/完成回灌 | Python | — | 无对应能力 | **排除**（主题不匹配） |
| AutoGen `microsoft/autogen` | `8390985108cb` | 树检索 `background` 无匹配；无内置后台 shell 任务管理器 | Python/.NET | — | 无对应能力 | **排除** |
| Semantic Kernel `microsoft/semantic-kernel` | `f63e0ed87184` | 树检索 `background` 无匹配 | .NET/Python | — | 无对应能力 | **排除** |
| LangGraph `langchain-ai/langgraph` | 前序元数据 `b792412387b6` | 检查点持久化 + 并行分支；无后台 shell 进程任务与自动回灌 | Python/TS | — | 无对应能力 | **排除**（图编排/检查点非进程任务） |
| CrewAI `crewAIInc/crewAI` | `7122963e4f05` | `Task.async_execution` 为整任务异步，非 shell 后台进程管理 | Python | — | 粒度不同 | **排除** |
| LlamaIndex `run-llama/llama_index` | `84453fa82764` | 树检索 `background` 无匹配 | Python | — | 无对应能力 | **排除** |
| Haystack `deepset-ai/haystack` | `1a48575e134e` | 树检索 `background` 无匹配 | Python | — | 无对应能力 | **排除** |

## 5. 理论基础、论文与标准映射

| 论文/标准/报告 | 作者/机构/年份 | 核心结论 | 落地映射 | 不适用边界 |
|---|---|---|---|---|
| ReAct（arXiv:2210.03629，DOI `10.48550/arXiv.2210.03629`） | Yao 等，2023 | 推理-行动-观察循环，观察应进入下一步推理 | 后台任务完成结果以 `<background-task-result>` 注入会话 messages，空闲会话自动开启下一 turn 作为观察 | 不改变 AgentRun 状态机与预算模型 |
| SWE-agent（arXiv:2405.15793，DOI `10.48550/arXiv.2405.15793`） | Yang 等，2024 | Agent-Computer Interface 的反馈设计显著影响成功率 | 工具描述明确“完成后自动通知，无需轮询”；通知正文含命令/状态/退出码/尾部输出 | 不实现其容器化 ACI  |
| AI Agents That Matter（arXiv:2407.01502，DOI `10.48550/arXiv.2407.01502`） | Kapoor 等，2025 | 成本与可靠性权衡，避免为演示过度设计 | 本批只补齐持久化与完成回灌闭环；不引入独立日志文件体系/跨进程守护 | 不构建评测基准 |
| Little's Law（DOI `10.1287/opre.9.3.383`） | Little，1961 | 并发受到达率与停留时间约束 | 保持 `max_concurrent` 上界与输出环上界；持久化记录不增加运行中并发 | 不实现队列背压（仍显式拒绝） |
| Sagas（DOI `10.1145/38713.38742`） | Garcia-Molina & Salem，1987 | 长事务拆分为可补偿步骤，失败时执行补偿 | 重启不可恢复的运行任务标记为 `interrupted`（明确终态），不伪造成完成、不自动重放 | 不实现分布式事务/补偿动作 |
| Transactional Outbox（microservices.io，2026-12-29 抓取） | Chris Richardson | 状态变更与待发消息同事务持久化、异步投递与重试 | 本批终态与输出同事务落库；完成通知在进程内投递并记录为“不跨重启补投”的边界 | 未实现持久 outbox 投递器（后续任务） |

## 6. 候选开源组件成熟度矩阵

| 能力 | 候选 | 版本/许可证 | 维护/采用 | 功能/适配 | 结论 |
|---|---|---|---|---|---|
| SQLite 持久化 | SeaORM 2 + SQLite（现有 `sea-orm = 2.0.4`） | MIT/Apache-2.0 | 已用于全部持久化；参考 Agent MiniMax/OpenCode 均用 SQLite 持久任务状态 | 事务、实体、条件更新、BLOB 列 | **复用**（无新依赖） |
| 输出缓冲与偏移读取 | 现有 `OutputBuffer`（VecDeque+UTF-8 边界） | 本项目领域算法 | 已被 s13 白盒与集成测试覆盖 | 终态快照用 `snapshot_bytes` 保留原始尾部字节，持久化读取复用同一解码/边界算法 | **复用并扩展** |
| 变更通知 | 现有 `tokio::sync::watch` | MIT；Tokio 1.55.1 | 现有依赖 | `wait_output` 唤醒与终态通知 | **复用** |
| 完成通知/命中唤醒 | 参考 Agent 均为领域实现（Crush job_report、DeepSeek settlement、OpenCode background-result、AgentScope MessageBus、rig Deliver） | — | 无跨 Agent 通用 crate | 与 `TurnRegistry`/`StateMachineAgentLoop`/仓储强耦合 | **领域实现**（复用现有 turn/消息基础设施，不引入新依赖） |
| 后台任务存储端口 | `BackgroundTaskRepository`（SeaORM 实现） | 本项目 | MiniMax `TaskStore`/OpenCode `JobTable` 实证 | 端口化便于测试替身与未来替换 | **自研端口 + SeaORM 适配器** |
| 跨重启进程重附着 | 无跨平台成熟 Rust 抽象（rig 仅 Unix 日志+pid 探测，Mastra 依赖外部 worker） | — | 平台差异大 | 超出本批 | **不采用**（标记 `interrupted`） |

## 7. 方案对比与推荐

### 7.1 备选方案

1. **方案 A（推荐）：SQLite 持久化（元数据 + 终态输出快照）+ 完成自动回灌/唤醒**
   - `background_tasks` 表与仓储；`running` 插入、终态更新、启动恢复 `interrupted`；`BackgroundCompletionSink` + 默认投递实现（`<background-task-result>` 注入 + `TurnRegistry` 唤醒）；`tools.background_auto_deliver` 配置；工具适配异步端口；`Harness`/`CoreService`/CLI 装配。
   - 代价：端口 `list`/`output` 变异步、旧管理器重命名、测试需接入 SQLite 会话；刷新/重启边界需文档化。
   - 收益：满足 s13 遗留与 s20 后台通知要求，任务历史可审计、重启状态明确、模型无需轮询。
2. **方案 B：仅进程内完成自动回灌**
   - 不做 SQLite；只在监视任务退出时注入消息并唤醒。
   - 收益：改动小；代价：重启丢失任务与输出，`background_list` 无法审计，持久化缺口仍在。
3. **方案 C：方案 A + 持久 outbox 跨重启补投 + 子进程重附着（存活恢复）**
   - 额外实现通知 outbox 投递器、进程 pid/句柄持久化与平台重附着、启动时补投/恢复。
   - 收益：崩溃恢复最强；代价：跨平台进程管理（Windows/Unix 权限、进程组、pid 复用）复杂，需独立 ADR 与大量平台测试，超出本轮。

### 7.2 推荐方案

- 推荐 **方案 A**。吸收 Crush/DeepSeek/Claude Code 的自动完成回灌与唤醒、OpenCode/Mastra 的 SQLite 持久任务状态与终态输出、rig 的 `Interrupted/Lost` 重启语义与 `notify_idle` 默认思路、AgentScope 的结果经会话 inbox/唤醒路径。
- 配置默认：`tools.background_auto_deliver=true`；`tools.background_max_output_bytes/concurrent/wait_ms` 保持 s13 默认；通知正文截断沿用 `harness.max_tool_output_chars`。
- 放弃 B 的原因：持久化与审计缺口仍存在；放弃 C 的原因：进程重附着与持久 outbox 需平台专项设计与验收，本批明确列为非目标。
- 自研边界：仅领域编排（状态机/恢复/通知格式化/投递触发）与 SeaORM 适配器；复用 Tokio watch/watch 通道、现有 TurnRegistry/StateMachineAgentLoop 消息管道，无新依赖。

## 8. 用户确认

- 确认方式：2026-12-29 已调用选项式 `message_user__request_user_input` 提交 3 个问题（Q1 范围 A/B/C；Q2 自动回灌默认开启可配置/默认关闭；Q3 终态快照/周期刷写/日志文件），工具返回 `request_user_input is unavailable in Default mode`。
- 处理：按 `AGENTS.md` 第 9 节第 8 条记录无法询问原因，采用推荐项：方案 A、自动回灌默认 true 且可配置、终态输出快照（BLOB 尾部字节）。
- 关联 ADR：`docs/adr/0012-background-task-persistence-delivery.md`（状态：提议，待用户验收）。

## 9. 实现边界、风险与不采纳项

- 目标模块：
  - 领域/端口：`harness/background/types.rs`（`Interrupted`、`BackgroundTaskRecord`、`BackgroundTaskFinish`、`BackgroundCompletion`）、`ports.rs`（异步 `list`/`output`、`recover_interrupted`、`BackgroundCompletionSink`）、`buffer.rs`（`snapshot_bytes` 与持久化偏移读取复用）、`settings.rs`（`auto_deliver`）、`notification.rs`（`BackgroundRuntime`/`DefaultBackgroundCompletionSink`/`format_notification`/`deliver`）、`manager/{mod,entry,monitor,process,service}.rs`（`DefaultBackgroundTaskManager`，按职责拆分）。
  - 持久化：`domain/repositories/background.rs`、`infrastructure/persistence/{entities/background_task.rs,mappers/background.rs,repositories/background.rs,migrations/baseline/background.rs}`、`Repositories.background_tasks`、`database.rs` 装配；baseline 迁移注册与公共 DDL 辅助（boolean/blob/integer）。
  - 装配：`harness/assembly/{tools,parts,harness}.rs` 构造并暴露 `Harness.background`；`CoreService::recover_background_tasks()`；CLI `serve` 启动时调用并输出诊断；`InMemoryToolRegistry::register_builtin_tools` 支持先建注册表再注入后台管理器（sink 共享注册表克隆）。
  - 工具：`background_list`/`background_output` 适配异步端口；输出头保持兼容格式（`id=`/`status=`/`next_offset=`/`lost_prefix=`）。
  - 配置：`KEY_TOOLS_BACKGROUND_AUTO_DELIVER="tools.background_auto_deliver"`、`seeds/tools.rs`（17 → 18 条）、`BackgroundSettings`、`runtime_config` 解析、`HarnessSettings::validate`（无需额外范围）。
  - 文档：设计文档 05/03/14/08/README/12、标准清单、ADR-0012、本文件 §11。
- 失败/取消/恢复/并发/安全语义：
  1. 启动：进程启动成功后插入 `running` 行；插入失败则终止已启动进程并返回 `BackgroundError::Store`，不留下无记录进程。
  2. 终态：监视任务排空输出后读取环形缓冲快照字节与计数，更新内存状态并写回 DB（状态/exit_code/finished_at_ms/total_bytes/output_truncated/output BLOB）；DB 写失败记录告警但保留内存终态并继续投递，`background_list` 仍能看到终态。
  3. 恢复：`recover_interrupted(now_ms)` 将 DB 中 `status='running'` 的记录批量更新为 `interrupted` 并写 `finished_at_ms`；不伪造退出码与输出；由 CLI 启动期调用，库调用方可显式调用 `CoreService::recover_background_tasks`。
  4. 读取：live 任务走内存环形缓冲（既有精确偏移/UTF-8 边界/`lost_prefix`）；非 live 任务回退 SQLite 读终态快照（`total_bytes` 与存储字节计算 floor/offset）；`interrupted` 无输出时返回空内容与终态快照。
  5. 完成回灌：终态后（且 `auto_deliver=true` 且配置了 sink）调用 sink；默认 sink 先追加 `<background-task-result>`（`MessageRole::User`，前缀声明 harness 注入且内容不可信），再尝试 `TurnRegistry::try_start`，空闲则 `run_injected_turn` 自动唤醒并等待/释放守卫，忙碌则仅保留消息；会话不存在或消息写入失败仅告警，不影响任务持久化；重复完成（同一 id 仅一次终态）不会重复通知。
  6. 并发/清理：任务 `start` 串行化槽位检查；监视任务在终态、DB 写入与投递完成后退出；不跨 `.await` 持有 `std::sync::Mutex`；`completed` 通知中的后台输出与命令视为不可信数据并截断。
- 不采纳项：方案 B/C；跨重启补投 outbox；进程 pid/句柄重附着；周期刷写运行中输出；独立日志文件；后台 PTY；多任务批量等待。

## 10. 验收与回归计划

- 验收标准：
  1. 持久化生命周期：`start` 立即写入 `running`；完成后 DB 行为终态（status/exit_code/finished_at_ms/total_bytes/output_truncated/output）；重启后的新 manager（同一 SQLite）可 `list` 历史任务、`output` 读取终态输出并可 `wait_output` 立即返回；超过输出上限时持久化尾部字节，`output(0)` 返回 `lost_prefix=true`。
  2. 恢复：预置 `running` 记录后调用 `recover_interrupted` → 变为 `interrupted`（terminal，`finished_at_ms` 非空）；`CoreService::recover_background_tasks` 可用；`background_output` 对 interrupted 返回终态快照与空内容。
  3. 完成自动回灌：真实 Harness + MockProvider，任务完成后会话消息包含 `<background-task-result id="…" status="succeeded" exit_code="0" …>` 与 harness 前缀，空闲会话自动运行一次注入 turn（产生模型调用/完成事件）；失败的会话/故障任务通知含 `status="failed"` 与退出码；`kill` 产生 `status="killed"`。
  4. 忙碌会话：持有活动 turn 时任务完成仅写入会话消息、不并发开新 turn；释放后下一次模型步可见。
  5. 配置：`tools.background_auto_deliver=false` 时不注入通知/不唤醒，但持久化与 `background_list/output` 正常；默认 true；baseline 种子与 `runtime_config` 覆盖与默认值测试通过（配置总数 111）。
  6. 工具与既有行为：`background_list/output/kill` 对 live 任务行为不回归（既有 `tests/background.rs` 全部通过，按异步端口与 SQLite 夹具更新）；`background_output` 输出头格式不变；工具总数保持 47；协议 DTO/schema 无变更。
  7. 生命周期：监视任务在终态投递后结束，测试无遗留后台任务；`cargo xtask check` 通过。
- 测试层级：
  - 白盒 `src/testing/background.rs`：`Interrupted` 状态文本、输出快照字节与偏移读取、`format_notification`（截断/属性转义/不可信前缀）。
  - 仓储/持久化 `tests/background_persistence.rs`：插入 running、终态写回与 BLOB 往返、`recover_interrupted` / `CoreService::recover_background_tasks`、未知会话外键拒绝、重启后 list/output/wait_output、截断输出偏移语义、`tools.background_auto_deliver` 默认与覆盖解析。
  - 回灌 `tests/background_delivery.rs`：真实 Harness 自动注入与唤醒、忙碌会话仅注入、`auto_deliver=false`、failed/killed 文案。
  - 既有 `tests/background.rs` 更新为 SQLite 会话夹具与异步端口，覆盖 live 生命周期、kill、并发、四工具链路与装配/策略。
  - 配置解析测试放入 `tests/background_persistence.rs`（`runtime_config_resolves_background_auto_deliver`）；`tests/runtime_config.rs` 等既有回归保持通过。
- 门禁：`cargo fmt --all`、`cargo clippy --workspace --all-targets --offline -- -D warnings`、`cargo test --workspace --offline --exclude oc-sandbox-native`（沿用宿主限制说明）、`cargo xtask schema --check`、`cargo xtask check`、`git diff --check`；生产文件 ≤400 行、测试 ≤500 行、生产函数 ≤50 行。

## 11. 实施结果与门禁（2026-12-29）

- 已按方案 A 落地：
  1. 领域与端口：`BackgroundStatus::Interrupted`、`BackgroundTaskRecord`/`BackgroundTaskFinish`/`BackgroundCompletion`；`BackgroundTaskManager` 异步 `list`/`output`/`wait_output` + `recover_interrupted` + `BackgroundCompletionSink`；`DefaultBackgroundTaskManager` 取代 `InMemoryBackgroundTaskManager`（无兼容别名）；`harness/background/manager/` 按 entry/monitor/process/service 拆分，所有生产文件 ≤400 行、函数体 ≤50 行。
  2. 持久化（SeaORM DDD）：`background_tasks` 表单基线创建（会话外键级联、两项索引）、`BackgroundTaskRepository` 端口 + `SqliteBackgroundTaskRepository`（运行插入、终态写回含 BLOB 尾部字节、读取、按会话列出、批量标记 `interrupted`）、实体/Mapper/baseline/公共 DDL 辅助；终态缺失记录显式返回 `StoreError::NotFound`，状态值统一由 `BackgroundStatus::as_str` 生成。
  3. 完成回灌：`DefaultBackgroundCompletionSink` 写入 `<background-task-result>`（harness 注入前缀、不可信数据提示、`max_tool_output_chars` 截断、属性转义），空闲会话经 `TurnRegistry::try_start` + `StateMachineAgentLoop::run_injected_turn` 自动唤醒，忙碌会话仅保留消息；投递/写入失败仅告警，不影响已持久化任务记录。
  4. 装配与恢复：`Harness.background` 暴露管理器；`assemble_tools` 先建共享 `InMemoryToolRegistry` 再构造带 sink 的后台管理器（sink 共享同一注册表用于注入 turn）；`CoreService::recover_background_tasks()` 由 CLI `serve` 启动时调用并输出诊断；`background_list`/`background_output` 适配异步端口，重启后可列出历史并读取终态输出。
  5. 配置：新增 `tools.background_auto_deliver`（boolean，默认 true，`seeds/tools.rs` 17 → 18 条，配置总数 110 → 111，归入 `BackgroundSettings.auto_deliver`）。内置工具保持 47；无对外协议 DTO/schema 变更，`PROTOCOL_VERSION` 保持 `2026-12-28.1`。
- 测试结果：
  - 后台任务相关 22 项全部通过：`tests/background.rs` 7 项（live 生命周期/终止/并发/四工具/装配规则）、`tests/background_persistence.rs` 5 项（生命周期与重启、中断恢复、未知会话外键、截断偏移、配置解析）、`tests/background_delivery.rs` 4 项（空闲唤醒、忙碌仅注入、关闭自动投递、failed/killed 通知）、白盒 `testing::background` 6 项（状态/缓冲/偏移/配置/通知格式）。
  - 全量 `cargo clippy --workspace --all-targets --offline -- -D warnings` 通过；`cargo test --workspace --offline --exclude oc-sandbox-native` 通过；`cargo xtask schema --check` 与 `cargo xtask check` 通过（`xtask check` 含 `oc-sandbox-native` 3 项、全量测试、doc 构建）。
  - 规模检查：本次改动生产 `.rs` 均 ≤400 行、测试 `.rs` 均 ≤500 行、生产函数体均 ≤50 行（`manager/` 拆分前 569 行已拆分）。
- 已知边界：不实现跨重启通知补投/子进程重附着；运行中输出不周期刷写、不落独立日志文件；后台 PTY、多任务批量等待、Cron/Team 统一后台注册表留待后续；`interrupted` 任务仅返回终态快照与空输出。
