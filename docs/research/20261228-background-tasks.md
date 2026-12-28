# 调研与决策：Background Tasks（s13 后台任务）

- 日期：2026-12-28
- 关联设计：`docs/design/harness/05-工具与执行系统.md`（工具管线、执行环境）、`docs/design/harness/03-AgentLoop与运行时.md`（并发与预算）、`docs/design/harness/14-配置中心与执行环境.md`
- 关联规则：`AGENTS.md` 第 9、10、11 节
- 状态：调研、方案、实施与验收均已完成

## 0. 结论摘要

1. **端口与实现**：新增 `BackgroundTaskManager` 端口（`start`/`list`/`output`/`wait_output`/`kill`）与 `InMemoryBackgroundTaskManager`。
2. **必须经执行环境启动**：后台进程不能绕过 `ExecutionEnvironment` 直连宿主。执行端口新增 `ExecutionEnvironment::spawn_streaming(prepared) -> StreamingProcess`（仅 pipe 模式、不设超时、不缓冲全量输出），`ExecutionRequest.timeout_ms` 改为 `Option<u64>`（`None` = 无超时）；`SandboxedExecutionEnvironment` 在 `prepare` 完成策略重写后经同一 `spawn_streaming` 启动，因此**沙箱策略与 fail-closed 对后台任务同样生效**。
3. **有界输出 + 字节偏移增量读取**：输出进入有界环形缓冲（默认 64KiB，可配置 1KiB..=1MiB），超出丢弃最旧字节并报告 `lost_prefix`；`read_from(offset)` 只在完整 UTF-8 字符边界推进偏移，跨块被截断的多字节序列留待下次读取，避免乱码与重复。
4. **有限等待而非忙等**：`wait_output(id, offset, wait_ms)` 用 `watch` 版本通知唤醒，返回条件为「有新输出 / 进入终态 / 超时 / `wait_ms=0` 立即快照」；`background_output` 工具参数 `wait_ms` 上限由配置 `tools.background_max_wait_ms` 约束（默认 30s，可配置 100ms..=600s），超限显式返回 `InvalidArguments`（与 schema `maximum` 一致；区别于 DeepSeek/Grok 的静默 clamp，理由见 §5）。
5. **进程树终止与排空**：Unix 启动时 `process_group(0)`，kill 用 `nix::killpg(SIGKILL)`；Windows 用系统 `taskkill /PID <pid> /T /F` 并对子进程 `start_kill` 兜底；进程退出后读取任务最多再排空 500ms，超时 abort，避免后代进程继承管道导致挂死（对齐 Codex 有界排空）。`StreamingProcess` 开启 `kill_on_drop(true)`。
6. **工具与策略**：新增类别 `tools/background/{mod,start,list,output,kill}.rs`；`background_start` 风险 Medium（默认 Ask，与 `run_command` 一致），`background_list/output/kill` 风险 Low 并加入默认 Allow；`background_output` 单次正文超过 `max_tool_output_chars` 时按字符截断并回退 `next_offset`，保证续读不丢数据。
7. **配置**：新增 3 条配置种子并进入配置中心：`tools.background_max_output_bytes`（65536）、`tools.background_max_concurrent`（4）、`tools.background_max_wait_ms`（30000）。

## 1. 本地参考 Agent 全量调研（`references/` 16 个项目）

| 项目 | 提交号 | 证据路径 | 机制要点 | 采用 / 不采用 |
|---|---|---|---|---|
| codex | `c38deaaad741` | `codex-rs/core/src/unified_exec/{mod.rs,process.rs,process_manager.rs,output.rs,async_watcher.rs}` | `exec_command` + `write_stdin` 统一会话；`HeadTailBuffer` 保留 1MiB 输出、`Notify/broadcast` 输出通知；`MAX_UNIFIED_EXEC_PROCESSES=64`；`clamp_yield_time` 250..=30_000ms；进程退出后短暂排空读取（`TRAILING_OUTPUT_GRACE`）；后台会话仍经 runtime/sandbox 启动 | 采用：沙箱一致性、并发上限、等待上限、有界排空、不忙等；不采用（v1）：PTY 统一会话与 `write_stdin`、head-tail 双缓冲（改为环形保留尾部）、跨进程 exec-server |
| claude-code | `ff48a07d3757`（提示词快照 `b805324`） | `references/system-prompts-leaks/Anthropic/claude-code/claude-code-fable-5.2.md:932,971,1502` | `Bash{run_in_background:true}` 跨 turn 运行、完成后重新唤起 agent；`BashOutput` 支持 block/timeout 阻塞等待；提示词明确“不要轮询输出文件” | 采用：有界等待 + 不忙等指引；不采用（本批）：完成后自动唤起 turn（需 driver 事件回灌，后续） |
| deepseek-harness | `e018ed8b99ec` | `packages/jobs/tool-jobs/src/index.ts`（`job_output`/`job_list`/`job_kill`、增量读取、`wait only when genuinely blocked`、收尾前收集；配置 `waitTimeoutMs=30_000`、`maxWaitTimeoutMs=600_000`、`inlineOutputBytes=2048`、`completionDelivery=wakeup|quiet`） | job 中心模型：增量输出 + 显式 wait + kill；超限 wait 被 clamp；完成通知可唤醒空闲 owner | 采用：三工具形态、增量偏移、wait 默认/上限数值、收尾提示、显式 kill；不采用（本批）：wakeup/CompletionNotice（需 agent 输入队列与事件回灌） |
| minimax-code | `83d6ef829e74` | `packages/agent-modules/background-task/src/{types.ts,manager.ts,in-memory-store.ts,in-memory-output-store.ts}` | `TaskStatus{queued,running,stopping,succeeded,failed,canceled,lost}`；`TaskOutputReadOptions{offset,limitBytes,stream}`；`TaskStore`/`TaskOutputStore` 端口注入；按 `ownerSessionId` 归属 | 采用：端口化、`offset` 增量语义、会话归属；不采用（v1）：多 kind（subagent/workflow/custom）与完整状态集（仅 shell 任务，Running/Succeeded/Failed/Killed） |
| grok-build | `2bdd1d6a6369` | `crates/common/xai-tool-types/src/task.rs`（`get_task_output`、`timeout_ms` 正数等待/0 快照、`MAX_MULTI_WAIT_IDS=20`、`MAX_WAIT_BLOCK_MS_DEFAULT=3_600_000`、`kill_task`）；`crates/common/xai-tool-runtime/src/notification.rs`（`BashExecutionBackgrounded`：输出文件 + task registry id） | 后台子任务/进程共用 task registry；等待上限写入 schema 与描述；前台命令可转后台并发通知；提示语强调不要只轮询子任务 | 采用：`timeout_ms` 等待语义与上限进 schema/描述、task id 独立于 `tool_call_id`、显式 kill；不采用（本批）：多 id 批量等待、输出落文件、默认 1h 上限（先用 10min，对齐 DeepSeek） |
| openclaude | `02223d95c6c8` | `README.md` “Background shells in print mode”“Background sessions” | `-p` 结束后最多等 60s（可配置 0/负值），超时终止并对 stderr 提示；`--bg`/`ps`/`logs -f`/`kill`/`wait --timeout --json`，区分退出码/信号/显式 kill | 采用：终态区分退出码/信号/显式 kill、可配置等待与超时终止思路；不采用（本批）：`--bg` 跨进程守护与日志文件 |
| opencode | `b12e47f12dbd` | `packages/core/src/session/runner/prompt/system.txt:6-8` | 后台结果作为 harness 输入（user 角色 `<background-result>` XML）回灌，模型不得复述 XML | 借鉴：结果回灌作为后续 driver 输入事件；本批用工具读取 |
| pi | `a6f957f279b5` | `packages/env/docs/protocol.md:209`、`packages/env/test/kept-terminal.test.ts:315` | 终端关闭时清理程序及其后台作业（进程组语义）；后台作业不单独报告 | 采用：进程树/进程组清理（与我们 killpg/taskkill 一致）；排除：无模型侧后台任务工具 |
| gemini-cli | `65067659da4d` | `.gemini/skills/async-pr-review/scripts/async-review.sh` | 仅示例 skill 脚本异步化，无 harness 后台任务管理器 | 排除 |
| cline | `9989d14323e8` | `apps/cli/src/main.ts:997,1275,1347` | CLI 后台 hub / Zen mode 后台派发任务，非模型工具级后台进程与增量输出 | 已检查，排除（后续 CLI 会话后台可参考） |
| goose | `bdaead165409` | `crates/goose/src/gateway/telegram.rs`、文档 | 仅渠道/文档层后台，无后台进程管理器 | 排除 |
| crush | `815e0190c71d` | 全仓检索无独立后台任务工具 | — | 排除 |
| qwen-code | `b41dd7011df8` | 全仓检索无独立后台任务工具 | — | 排除 |
| aider | `5dc9490bb35f` | 全仓检索无后台任务 | — | 排除 |
| openhands | `d013c64a6b05` | 全仓检索无后台任务 | — | 排除 |
| rig | `96958b725c2c` | 无后台 shell 任务管理器；`AgentRun` 流式事件与取消模型可借鉴 | — | 本主题排除 |

> 只读约束：`references/` 全程只读，未修改、未复制源码。

## 2. 外部 Agent 框架对比（候选池权重相同，逐项记录）

外部浅克隆位于 `%TEMP%/oc-external-research/`（`--filter=blob:none --no-checkout --depth 1`），证据用 `git show HEAD:<path>` 读取。

| 框架 | 版本/提交 | 证据 | 机制 | 结论 |
|---|---|---|---|---|
| rig-core | 本地 `96958b7` | `references/rig` | 无后台 shell 任务管理器；AgentRun/流式事件/取消可借鉴 | 排除（本主题） |
| AgentScope | `77accf02e76f` | `src/agentscope/app/_manager/_background_task_manager.py` | 后台任务管理器 offload 整个工具调用；`TaskStatus{running,completed,failed,cancelled}`；`_MAX_RETAINED_TASKS=50`；`ToolStop` 取消工具；完成经 `MessageBus`/`WakeupDispatcher` 通知；记录租约续期 | 采用：状态枚举、取消工具、终态留存上限与租约思路（后续清理策略）；不采用：整工具 offload 模型（本项目需增量读取 shell 输出） |
| Mastra | `4d9a1747204b` | `docs/src/content/en/docs/harness/background-tasks.mdx` | `backgroundTasks{enabled, globalConcurrency:10, perAgentConcurrency:5, backpressure:'queue', defaultTimeoutMs:300_000}`；工具级 `timeoutMs:600_000`；持久化 storage；完成后写 memory 并触发 follow-up turn；`_background` 参数可选 foreground/deferred/awaited | 采用：并发/背压/超时配置与工具级超时思想；不采用（本批）：持久化任务与自动 follow-up turn |
| PydanticAI | `ee279a442db8` | `docs/harness/background-tools.md`、`src/pydantic_ai_harness/pydantic_ai_harness/background_tools/README.md` | `BackgroundTools` 能力：按 metadata/annotation 把慢工具放后台，立即返回 started+task id，完成后以 `BackgroundToolResultPart` 注入下一次模型请求；`calls.background/cancel`、`RunningCalls(on_complete=...)`；early stop 取消未完成任务 | 采用：task id 关联结果、取消语义；不采用：工具级结果注入模型（本项目按进程输出偏移读取，结果回灌后续补） |
| CrewAI | `7122963e4f05` | `lib/crewai/tests/cassettes/...async_execution...` | `Task.async_execution` 异步执行整任务 | 佐证异步任务语义；无 shell 后台管理器，排除实现层 |
| LangGraph | `b792412387b6` | 树检索无 `background` 任务实现 | 检查点持久化 + 并行分支，无独立后台 shell 任务 | 排除 |
| LlamaIndex | 本地克隆 | `git ls-tree -r HEAD \| findstr background` 无匹配 | 无后台进程任务抽象 | 排除（RAG/编排框架） |
| Haystack | — | 未克隆；按定位与官方文档范围（RAG 管道）排除，无后台 shell 进程任务管理器 | 无相关抽象 | 排除 |
| AutoGen / Microsoft Agent Framework | 本地浅克隆 `autogen` | `git ls-tree -r HEAD \| findstr background` 无匹配 | 无独立后台 shell 任务管理器 | 排除 |
| Semantic Kernel | 本地浅克隆 `semantic-kernel` | 树检索无 `background` 匹配 | 无独立后台 shell 任务管理器 | 排除 |
| OpenAI Agents SDK | `openai-agents-python` 浅克隆 | `examples/agent_patterns/background_booking.py` 为应用层异步模式示例 | 无内置后台 shell 任务/增量输出工具 | 排除 |

## 3. 网络检索日志（2026-12-28）

| 检索目标 | 方式 / URL | 结果 | 采用结论 |
|---|---|---|---|
| 内置 `web_search` | 工具调用 | 不可用（Provider 鉴权限额错误 `PROVIDER_AUTH_ERROR`） | 改用直接 HTTP 抓取 |
| raw.githubusercontent.com Mastra 文档 | `Invoke-WebRequest`，`https://raw.githubusercontent.com/mastra-ai/mastra/main/docs/src/content/en/docs/harness/background-tasks.mdx` | 20s 超时 | 改用官网页面与本地浅克隆 |
| GitHub Code Search API | `https://api.github.com/search/code?q=org:agentscope-ai+background+task` | 403 rate limit | 改用浅克隆 + `ls-tree`/`git show` |
| Mastra 官方文档 | `https://mastra.ai/docs/harness/background-tasks` | HTTP 200；确认 `globalConcurrency/perAgentConcurrency/backpressure:'queue'/defaultTimeoutMs:300_000`、`timeoutMs:600_000`、持久化 storage、follow-up turn | 见 §2 |
| AgentScope 文档站 | `https://doc.agentscope.io/` | HTTP 200；文档页无后台任务专章 | 以源码 `77accf0` 为准 |
| ReAct | `https://arxiv.org/abs/2210.03629` | HTTP 200 | §4 理论映射 |
| SWE-agent ACI | `https://arxiv.org/abs/2405.15793` | HTTP 200 | §4 理论映射 |
| AI Agents That Matter | `https://arxiv.org/abs/2407.01502` | HTTP 200 | §4 理论映射 |
| Little's Law 出版商页 | `https://pubsonline.informs.org/doi/10.1287/opre.9.3.383` | HTTP 403（未抓取全文，仅引用经典 DOI） | 作为并发上界工程原则说明 |

## 4. 理论基础与映射

| 来源 | 结论 | 本项目落地与边界 |
|---|---|---|
| ReAct（Yao et al., 2022, arXiv:2210.03629） | 长耗时动作会阻塞推理链；观察结果应可控回灌 | 后台任务把长动作移出 turn 同步等待，按需增量读取；结果自动回灌留后续 |
| SWE-agent（Yang et al., 2024, arXiv:2405.15793） | Agent-Computer Interface 设计显著影响成功率 | 工具描述明确“不要忙等轮询、用 `wait_ms` 有限等待、收尾前收集并 kill”；结构化输出头（状态/退出码/偏移）便于模型决策 |
| AI Agents That Matter（Kapoor et al., 2024, arXiv:2407.01502） | 成本/可靠性权衡；避免为演示过度设计 | v1 只做进程任务核心闭环（有界输出/等待/终止/配置），持久化与跨进程守护延后到需要时 |
| Little's Law（J. D. C. Little, 1961, DOI 10.1287/opre.9.3.383） | 系统并发受到达率与停留时间约束，需要上界与背压 | `max_concurrent`（默认 4，上限 16）+ 有界输出环；并发超限显式 `ConcurrencyLimit`，不排队堆积 |

## 5. 方案对比与用户确认

| 方案 | 内容 | 结论 |
|---|---|---|
| A（采用） | `BackgroundTaskManager` 端口 + 内存实现，经 `ExecutionEnvironment::spawn_streaming` 启动（沙箱同策略）；环形输出 + 偏移增量读取 + `wait_output` 有限等待；4 个工具 `background_start/list/output/kill`；3 条配置 | **采用** |
| B | 直接 `tokio::spawn` 并在工具内 `.await` 完整命令 | 不采用：无法查询/终止/增量读取，跨 turn 丢失，且绕过执行环境与沙箱 |
| C | 任务落 SQLite + 跨进程守护 + 完成自动唤醒（Mastra/DeepSeek/OpenClaude 形态） | 延后：需要与驱动事件注入、崩溃恢复、进程所有权模型一起设计；列入后续任务 |

关键取舍说明：

1. **显式校验 vs clamp**：DeepSeek 对超限 `timeout_ms` 做 clamp、Codex 对 `yield_time` 做 clamp；本项目工具 Schema 已声明 `maximum` 并由 `JsonSchemaValidator` 校验，语义为“无效参数显式失败”，执行期再次按配置 `max_wait_ms` 校验，避免模型误判实际等待时长。
2. **环形尾部缓冲 vs head-tail 双缓冲**：v1 只需“最近输出 + 偏移续读”，环形缓冲实现简单且有界；`lost_prefix` 明确提示模型前缀已丢失。head-tail 方案（Codex）留待输出落文件/Artifact 阶段。
3. **后台任务经执行环境流式启动**：新增 `spawn_streaming` 而非让工具直接 `tokio::process::Command`，保证 `execution.environment=sandboxed` 时后台进程同样被 bwrap/firejail/landlock/容器等重写与隔离，且后端不可用时 fail closed（与 `run_command` 一致）。

**用户确认记录**：用户要求按路线图与调研规范继续，并强调“不是参考网站教学项目，而是深度研究其他 Agent 标准实现”；选项式 ask-user-question 工具在当前 Default 模式不可用，已按上述推荐方案 A 实施并在本文留痕。

## 6. 组件成熟度与复用矩阵

| 能力 | 候选 | 许可证/维护 | 参考 Agent 采用 | 决策 |
|---|---|---|---|---|
| 流式子进程与管道 | `tokio::process::Command`（workspace `tokio 1.54.1`） | MIT；活跃 | Codex/OpenCode/Sandbox 均基于 Tokio 生态 | 复用（已有依赖） |
| Unix 进程组信号 | `nix 0.32`（已有 `signal`/`process` feature） | MIT；活跃 | PTY 终止已在使用 | 复用（无新增依赖） |
| Windows 进程树终止 | 系统 `taskkill /PID /T /F` + `Child::start_kill` | OS 内置；Node 系 `tree-kill` 等广泛采用 | Claude Code/OpenCode 等 Node Agent 通用做法 | 复用系统工具，不引入 unsafe（`oc-core` 禁止 unsafe） |
| 变更通知 | `tokio::sync::watch` | MIT；Tokio 自带 | Codex 使用 `Notify`/`watch`/`broadcast` 组合 | 复用（无新增依赖） |
| 有界输出环 | 自研 `OutputBuffer`（VecDeque + UTF-8 边界） | 领域算法 | MiniMax `in-memory-output-store`、DeepSeek stream job retention 均为领域实现；未发现覆盖“字节偏移 + UTF-8 边界 + lost_prefix”的通用 crate | 自研领域算法（约 90 行），配对单测覆盖 |

## 7. 落地清单与验收

1. 执行层：`ExecutionRequest.timeout_ms: Option<u64>`；`ExecutionEnvironment::spawn_streaming`；`StreamingProcess`（take stdout/stderr、try_wait/wait/terminate、进程树终止）；`Native`/`Sandboxed` 双实现。
2. 后台领域：`harness/background/{types,error,ports,buffer,settings,manager,mod}.rs`；`BackgroundStartRequest.cwd: PathBuf`；`BackgroundSettings{max_output_bytes,max_concurrent,max_wait_ms}`。
3. 工具：`harness/tools/background/{mod,start,list,output,kill}.rs`；`ToolError::Background`；`support/shell.rs` 抽取 `resolve_command_program` 供 `run_command` 与 `background_start` 共用（`program` 直接 argv / `command` 经配置 shell，互斥）。
4. 装配与策略：`BuiltinToolDeps.background`；`Harness::new` 以 `settings.background` 构造 `InMemoryBackgroundTaskManager`；默认规则 `BACKGROUND_MANAGEMENT_TOOLS` Allow，`background_start` 走 Medium→Ask。
5. 配置：`KEY_TOOLS_BACKGROUND_MAX_OUTPUT_BYTES`、`KEY_TOOLS_BACKGROUND_MAX_CONCURRENT`、`KEY_TOOLS_BACKGROUND_MAX_WAIT_MS`；`seeds/tools.rs` 17 条；`runtime_config/resolver.rs` 解析进 `HarnessSettings.background`。
6. 测试：
   - 白盒 `src/testing/background.rs`：偏移增量读取、环形丢弃与 `lost_prefix`、UTF-8 跨块边界、状态文本、配置范围校验；
   - 集成 `tests/background.rs`（7 项）：真实命令完成与增量输出、kill 进程树、并发上限与槽位释放、非法启动请求、四工具完整链路（start/list/output+wait/kill）、参数校验（`wait_ms` 上限/缺会话/不存在）、`Harness` 装配与默认策略。
7. 门禁：`cargo xtask schema --check`、`cargo fmt --all`、`cargo clippy --workspace --all-targets --offline -- -D warnings`、`cargo test --workspace --offline`、`cargo xtask check` 全部通过。
