# 主流 Agent 已验证组件清单

本清单是 `AGENTS.md` 第 9、10 节的落地索引：做技术选型时先执行项目 Skill `technical-selection-research`，查参考 Agent 是否已经使用同类组件/SDK/依赖/算法，并必须通过网络检索核对最新版本、外部 Agent 框架、官方文档、安全公告与前沿论文；参考 Agent 有生产验证时优先复用，不再按个人偏好另写一套。本清单与本地快照都会过期，只作为调研起点，不替代每次实施重新检索与 `docs/research/` 对比。

## 1. Rust 组件（Codex / Rig / Grok Build / OpenCode Rust）

证据快照（2026-12-28）：Codex `c38deaa`、Rig `96958b7`、Grok Build `2bdd1d6`、MiniMax Code `83d6ef8`、OpenCode `b12e47f1`。

| 能力 | 参考 Agent 证据 | 已验证组件/版本 | 本项目采用 | 备注 |
|---|---|---|---|---|
| 异步运行时 | Codex `codex-rs/Cargo.toml`；Rig `Cargo.toml`；Grok Build `Cargo.toml:290` | `tokio 1` | `tokio =1.54.1` | Core 与本地传输统一 |
| HTTP 客户端 | Codex `codex-rs/Cargo.toml:498`；Rig `:354`；Grok Build `Cargo.toml:247` | `reqwest`（0.12 / 0.13） | `reqwest =0.12.28` | 复用连接池、TLS、流式响应；自定义 SSRF resolver 属于领域安全边界 |
| 序列化/Schema | Codex `:508,:511`；Rig `:364,:365`；Grok Build `Cargo.toml:259-263` | `serde`、`serde_json`、`schemars` | 已采用 | 协议类型唯一事实源 |
| CLI | Codex `:394`；Grok Build `Cargo.toml:150` | `clap 4` | `clap =4.6.7` | |
| 结构化日志/遥测 | Codex `:574`；Rig `:405`；Grok Build `Cargo.toml:302-304` | `tracing 0.1` | `tracing =0.1.44` | OTel 适配后续接入 |
| MCP SDK | Codex `:499`；Rig `:357`；Grok Build `crates/codegen/xai-grok-mcp/Cargo.toml:10`；OpenCode 使用官方 TS SDK | `rmcp 3.x`（TS 为 `@modelcontextprotocol/sdk`） | `rmcp =3.17.0` | 复用官方握手、传输、MRTR |
| JSON Schema 校验 | Grok Build `Cargo.toml:202` | `jsonschema` | `jsonschema =0.67.0` | |
| PTY | Codex `:476`；OpenCode `packages/process-daemon/Cargo.toml:16`；Cline 桌面示例 `Cargo.toml:18` | `portable-pty 0.9.0` | `portable-pty =0.9.0` | Codex 另做 Job Object 加固，后续 ADR |
| 终端解析/VT | Codex `:597`（0.16.2）；Rig `:414`（0.18.1） | `vt100` | `vt100 =0.18.1` | 无头 PTY 查询应答 |
| PATH 可执行发现 | Codex `:601`；Grok Build `Cargo.toml:322`；DeepSeek/OpenClaude 等价实现 | `which 8` | `which =8.0.7` | shell 固定路径策略由 `SystemShellResolver` 补充 |
| 忽略规则/文件遍历 | Codex `:440`；Rig `:319`；Grok Build `Cargo.toml:195` | `ignore 0.4` | `ignore =0.4.35` | grep/glob 复用 ripgrep 生态 |
| Retry-After HTTP-date | Codex `:432`（`httpdate 1.0.3`）；Rig `:316`（`httpdate 1`） | `httpdate` | `httpdate =1.0.3` | 支持 HTTP-date + `x-ms-retry-after-ms` |
| Token 估算 | OpenClaude `src/context/repoMap/tokenize.ts`（`js-tiktoken 1.0.21` `cl100k_base`）；Cline evals 使用 `tiktoken` | `tiktoken-rs` | `tiktoken-rs =0.12.1` + `lru =0.19.2` | 同族 tiktoken 编码与有界缓存；上游 BPE 数据不重写 |
| Prompt Cache 前缀指纹 | Rig `test-support/rig-test-support/src/cache_prefix.rs`；Pi `openai-responses-prompt-cache.test.ts`；MiniMax Code 缓存友好压缩 | `ring 0.17.14` SHA-256（已有依赖） | `DefaultPromptCacheStrategy` | `opencreative:` + 16 字节 hex，45 字符；不新增依赖 |
| 精确 Token 计数 | OpenClaude `src/services/tokenEstimation.ts:131-230`（Anthropic SDK `beta.messages.countTokens` → `/v1/messages/count_tokens`，Bedrock `CountTokensCommand`，失败回退 `js-tiktoken`/char 估算）；Grok Build `crates/common/xai-grok-compaction/src/token.rs`（`ItemTokenCounter` 端口，引擎不内建计数策略，grok-build 侧 bytes/4、Grok chat 侧真实 tokenizer）；PydanticAI Anthropic `count_tokens`；AgentScope `Model.count_tokens` | `tiktoken-rs 0.12.1` + Provider 官方 API | `ChatProvider::count_tokens` / `ContextBudgetPlanner` / `TokenEstimator` 端口 | OpenAI 本地 tiktoken；Anthropic 官方 count_tokens；失败回退 estimator；计数策略由端口注入而非写死 |
| 缓存 | Codex `:458`（`lru 0.18`）；Grok Build `xai-grok-memory` 使用内存缓存 | `lru` | `lru =0.19.2` | 仅用于 Token 估算缓存 |
| 长期记忆 | Codex `codex-rs/ext/memories/src/backend.rs`（`MemoriesBackend` 四操作 + cursor/limit）；Grok Build `xai-grok-memory/src/search.rs`（时间衰减 + 来源权重 + 使用频次）；CrewAI `unified_memory.py`（importance/last_accessed + 超额取样重排）；MiniMax `memory-system/secret-redactor.ts` | 领域端口 + SQLite + `regex` | `MemoryStore`/`MemoryRetriever`/`MemoryRanker`/`MemoryDecayPolicy` + `memory_entries` 表 | 复用现有 SQLite/SeaORM；`regex 1.13.2` 已在依赖树中（无新增下载）；检索为词面候选 + 加权重排，向量检索留作可替换实现 |
| OS 沙箱 | Codex `codex-rs/sandboxing/src/{bwrap.rs,seatbelt.rs}` + `linux-sandbox`（bwrap + seccomp + `PR_SET_NO_NEW_PRIVS`）；Grok Build `xai-grok-sandbox`（nono 封装 Landlock/Seatbelt）；DeepSeek `sandbox-policy`（策略与执行分离）+ `sandbox-windows-acl`；MiniMax `third_party/sandbox-runtime`（pin 版本 + 每调用净化 env） | 系统 CLI（bwrap / firejail / sandbox-exec / docker / podman）+ `landlock 0.4.8` + `seccompiler 0.5.0` + `windows-sys 0.101.0`（独立 crate `oc-sandbox-native`）+ gVisor runsc | `SandboxBackend`/`SandboxProbe`/`SandboxRegistry` + `SandboxPolicy` + `oc-sandbox-helper` | 六个 CLI 后端零 `unsafe`；Linux 为 Landlock + seccomp 组合；Windows 为 AppContainer/Job Object（唯一 `unsafe` 例外，ADR-0004）；microVM 需先满足 ADR 四项前置 |
| SQLite/ORM | Codex `:534`、Rig `:381` 使用 `sqlx`；Rig `:361` 使用 `rusqlite`；MiniMax Code `packages/local-runtime` SQLite 工作状态 | `sqlx`（SeaORM 底层） | `sea-orm =2.0.4` | **有意分歧**：按 ADR-0003 用 SeaORM 统一实体/仓储/迁移；底层仍复用 `sqlx-sqlite` |
| 重试/退避 | Codex `async-utils/src/backoff.rs`；Rig `provider_response.rs`；Grok Build 使用 `tokio-retry 0.3`；DeepSeek `retryIntervalsMs` | 领域策略 + `httpdate` | `RetryPolicy`/`ExponentialBackoffRetry` + `httpdate` | 未发现通用 Rust 重试 crate 能同时覆盖 Provider 分类与 Retry-After 截断 |
| 限流 | OpenCode `packages/core/src/websearch.ts` cooldown map；DeepSeek retry intervals；Codex/Grok Build 无通用 Rust 限流 crate | 领域状态 + 高 star 组件 | `governor 0.10.4`（GCRA keyed） | 参考 Agent 均按 Provider 语义自管 cooldown；本项目用高 star GCRA 实现 keyed 限流 |
| 熔断 | OpenCode per-provider cooldown；Codex/Pi/Grok Build 只有重试/延迟上限，无通用 Rust 熔断 crate | 领域状态机 | `atomic-circuit-breaker 16.0.0` | 参考 Agent 未使用通用熔断 crate；本项目选择锁自由状态机并记录候选对比 |
| 成本/账单 | Pi `packages/ai/src/telemetry.ts`；OpenClaude `usage/ledger.ts`/`modelCost.ts`；Crush `stats.sql.go`；Cline pricing 元数据；Claude Code 估算价 | 领域计价/累计 + SeaORM 持久化 | `CostCalculator` + 异步 `CostLedger` + `model_calls` 仓储（micro-USD） | 无跨 Agent 通用计费 crate；沿用 provider-reported usage + 目录定价分离，预算硬限制由领域 `BudgetManager` 执行 |
| Cassette 录制/回放 | Rig `rig-cassette`（HTTP/effect-log）+ `serde_yaml`/`axum`；Cline `vcr.ts` 基于全局 fetch；Crush Taskfile VCR | `serde_json` + Tokio 文件 IO | `CassetteStore`/`CassetteProvider`（Provider 端口级） | 不直接依赖 `rig-cassette`：其耦合 Rig HTTP client 与 replay server，抽象错配；吸收 replay 默认、严格匹配、脱敏、未消费校验思想 |
| 恢复/状态机 | Rig `AgentRun` 可序列化状态机；Codex rollout/state；OpenCode snapshot/event；Pi JSONL；DeepSeek session 数据面 | `serde` + 仓储/事务 | `AgentRun` 纯状态机 + `RunSnapshot` + SeaORM | 无 drop-in Agent 恢复 crate；按参考模式自研领域编排边界 |
| 后台任务输出与进程树 | Codex `unified_exec/{process,process_manager,output}.rs`（HeadTail 1MiB、`MAX_UNIFIED_EXEC_PROCESSES=64`、yield 250..=30_000ms、`TRAILING_OUTPUT_GRACE` 有界排空、后台会话同 sandbox）；Grok Build `xai-tool-types/src/task.rs`（`get_task_output` 多 id / `timeout_ms` 等待 / `MAX_WAIT_BLOCK_MS_DEFAULT` / `kill_task`）；DeepSeek `tool-jobs`（`waitTimeoutMs=30_000`、`maxWaitTimeoutMs=600_000`、增量读取）；MiniMax `background-task`（`TaskOutputReadOptions{offset,limitBytes}`、`TaskStore`/`TaskOutputStore` 端口）；OpenClaude README `--bg`/`wait`/`kill`；AgentScope `_background_task_manager.py`（状态机 + `_MAX_RETAINED_TASKS=50` + `ToolStop`）；PydanticAI `background_tools`（task id + 完成结果注入）；OpenCode `<background-result>` 回灌 | `tokio::process` 流式管道 + `tokio::sync::watch` 通知 + `nix 0.32`（Unix `killpg`，已有依赖）+ Windows 系统 `taskkill /T /F` | `BackgroundTaskManager` + `InMemoryBackgroundTaskManager`（经 `ExecutionEnvironment::spawn_streaming` 启动，沙箱同策略） | 环形输出按字节偏移增量读取并在不完整 UTF-8 边界暂停；有界等待由配置 `tools.background_max_wait_ms` 约束；进程退出后 500ms 排空并 abort 读取；持久化/完成自动回灌/后台 PTY 待补 |
| 子代理（Subagent） | Claude Code Agent 工具提示词（`claude-code-opus-5.md`：`subagent_type`/`description`/`prompt`/`isolated worktree`/内置 Explore、general-purpose、Plan）；Codex `multi_agents_spec.rs`（`spawn_agent`/`agent_type`/`wait_agent`/`list_agents`/`close_agent`、`DEFAULT_AGENT_MAX_DEPTH=1`）；DeepSeek `packages/subagent`（`maxDepth=1`、`maxActiveSubagents=8`、持久化单调深度、`subagent/start|end`、`send_message`/`wait_agent`/`list_agents`/`interrupt_agent`）；OpenCode `tool/plugin/subagent.ts`（子会话 `parentID`、`subagent_depth=2`、`<background-result kind="subagent">`）；Grok Build `task.rs` + `xai-grok-subagent-resolution`（`run_in_background`/`isolation`/`resume_from`）；MiniMax `TaskToolDef`（同步 one-shot 3 字段）；Qwen `tools/agent/agent.ts`（白名单差集、`DEFAULT_MAX_SUBAGENT_DEPTH=5`）；AgentScope `_subagent_hitl.py`（子会话审批投影到 leader）；PydanticAI `docs/harness/subagents.md`（`delegate_task`、`max_calls`/`max_depth`）；OpenAI Agents SDK handoffs；Mastra `docs/subagents.mdx`；rig `plugins/rig-basics/src/subagents.rs`（仅借鉴 `task/message/wait` 与报告语义；Bevy ECS 实现不复用） | 复用现有 `Agent`/`ReActAgent`/`StateMachineAgentLoop`/`ScopedToolRegistry` + `tokio::sync::Semaphore`/`watch`（已有依赖）+ SeaORM `sessions` 增列（无新依赖） | `SubagentManager` 端口 + `DefaultSubagentManager` + `SubagentRegistry`；`subagent`/`subagent_list`/`subagent_wait`/`subagent_kill` | 子会话持久化（parent_session_id/delegation_depth、controller 继承）、3 内置类型只读白名单、深度/并发/模型调用/等待 5 条配置、父子事件、后台完成 `<subagent-result>` 注入与空闲父会话自动唤醒（ADR-0005）；fork/续聊/worktree/审批镜像/跨重启后台持久化待补 |

## 2. TypeScript/Go 参考组件（跨栈设计对照）

| 能力 | 参考项目与依赖 | 对本项目的意义 |
|---|---|---|
| Provider 协议/SDK | Cline `sdk/packages/llms/package.json` 使用 Vercel `ai` + `@ai-sdk/*`；OpenCode 使用 `@ai-sdk/openai-compatible` 等；OpenClaude 使用 `@anthropic-ai/sdk`；Crush 使用官方 OpenAI/Anthropic Go SDK | Rust 侧按协议分别实现 adapter，但不改变 `ChatProvider` 端口与统一事件流设计 |
| MCP | OpenClaude/Cline/Gemini/Qwen 使用 `@modelcontextprotocol/sdk`；Crush 使用 `modelcontextprotocol/go-sdk` | Rust 侧统一使用官方 `rmcp`，不自行实现协议帧 |
| Token 计数 | OpenClaude `js-tiktoken`（Repo Map 预算）与 Anthropic 官方 `countTokens`（上下文/工具/MCP 校验）；Cline evals `tiktoken`；OpenCode 为字符估算（`estimateTokens`） | 本项目采用 `tiktoken-rs` + `lru`，并保留 `TokenEstimator` 端口供后续 Anthropic/厂商精确 tokenizer 替换 |
| SQLite | Crush `modernc.org/sqlite`；OpenCode `drizzle-orm`；Cline `better-sqlite3` | 本项目按 ADR-0003 选择 SeaORM 2 + SQLite 单写者，不引入 Node ORM |
| PTY | Crush `charmbracelet/x/xpty`；OpenCode `node-pty`；Cline 桌面示例 `portable-pty` | Core 统一复用 Rust `portable-pty`，不引入 Node PTY |
| 限流/重试 | OpenCode `websearch.ts` cooldown；DeepSeek retryIntervals；Cline `supervision.ts` restart backoff | 采用 cooldown/半开探测思路，但由 Core 的 `RateLimiter`/`CircuitBreaker` 端口统一抽象 |

## 3. 选择纪律

1. 新增或修改任何模块/组件/算法/依赖前，先加载 `technical-selection-research` Skill，并被强制完成 `docs/rules/reference-research.md` 的本地全量 + 网络检索 + 理论/论文 + 成熟度对比流程；禁止只查本清单或凭记忆选型。
2. 新增通用依赖前先查本清单、`references/` 的 `Cargo.toml`/`package.json`/`go.mod`，再通过网络核对最新 release/提交、维护状态、安全公告、许可证与生产采用；若参考 Agent 已使用同类组件，优先采用并记录版本/提交/用法证据。
3. 若参考 Agent 未使用或版本/抽象不匹配，按“官方 SDK > 高 star 且持续维护并有生产采用证据的 crate/包 > 轻量 port 适配”选择；必须在 `docs/research/` 写明外部 Agent 框架、候选组件、参考 Agent 未采用实证与不选原因。
4. 不允许以“自己写更快/更轻/更可控”为由跳过已验证组件；只有许可证/安全不合规、功能覆盖不足、抽象严重错配或引入额外运行时/平台栈不成立时才允许自研，并必须用 ADR 记录替代方案与风险。
5. 候选组件矩阵至少包含版本、许可证、stars/下载量/生产采用、最近 release/commit、安全、功能覆盖、测试/文档、集成成本与参考 Agent 采用情况；高 star 只用于筛选，不能单独作为正确性证据。
6. 参考 Agent 的实证依赖若存在多个候选（例如 `reqwest 0.12/0.13`、`sqlx` 与 `rusqlite`），在调研记录中对比兼容性、安全供应链、许可证与当前 workspace 依赖图后再锁定版本。
