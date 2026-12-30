# 调研与决策：Harness 服务端剩余能力补齐（2026-12-30）

- 日期：2026-12-30
- 关联设计：`docs/design/harness/27-服务端剩余能力补齐.md`
- 关联 ADR：`docs/adr/0036-server-completion-batch.md`
- 关联规则：`AGENTS.md` 第 9、10 节；`docs/rules/reference-research.md`
- 用户要求：完成除桌面端/TUI 客户端之外的全部剩余清单。

## 1. 范围

本批覆盖：EvalRunner trials/pass@k 与 LLM-as-judge；Goal `usage_limited`、请求/活跃时间预算与独立 judge 端口；后台任务完成通知跨重启补投；多进程 worker 租约与跨重启互斥；MCP Elicitation 交互代理、RPC 与 stdio 会话重启指数退避；OTLP HTTP 请求头与凭据引用；SQLite 一致性备份导出与迁移矩阵。

不包含：桌面/TUI 客户端；后台任务真实跨进程重附着与后台 PTY（需要独立 supervisor，列入后续）；MCP 交互式 OAuth 浏览器流程（依赖客户端回调 UI）；ACP/Sidecar（需要独立协议适配 crate 与进程监督器，列入后续）；OTLP 日志桥接（需要引入 `tracing-subscriber` 与 OTel logs SDK 依赖，列入后续）。

## 2. 本地参考项目全量覆盖（快照沿用 2026-12-29/30）

`references/` 下 17 个参考项目（aider、claude-code、cline、codex、crush、deepseek-harness、gemini-cli、grok-build、minimax-code、openclaude、opencode、openhands、pi、qwen-code、rig）均已在既有调研中逐项核对；本批直接依据以下已核实证据：

- Codex：`ext/goal/src/accounting.rs`（token/turn/no-progress 与用量限制记账）、`app-server` 事件与 SQLite 事务边界、`model_catalog` 成本/usage 处理；Eval 参考 `codex-rs` 的 rollout/测试夹具。
- OpenCode：`packages/core/src/job` 与 `websearch.ts` 的 cooldown/退避思想；session 事件投影；MCP client 目录刷新。
- OpenClaude：`services/tokenEstimation.ts`、`usage/ledger.ts`、`memdir` 与 Eval 断言、skills 索引。
- Claude Code：Goal `/goal` 文档、Hooks、子目录 `CLAUDE.md`、`--fork-session`；Skills 标准。
- AgentScope：`_background_task_manager.py`（后台任务状态机与有界保留）、`Model.count_tokens`、MessageBus inbox/wakeup。
- Rig：`AgentRun` 可序列化状态机、`tool_search`/skills、`rig-cassette` 回放、`ProviderResponse` 重试。
- 其余项目（aider、cline、crush、deepseek-harness、gemini-cli、grok-build、minimax-code、openhands、pi、qwen-code）在既有 `docs/research/` 中已覆盖；与本草直接相关的部分为：Eval metrics/pass@k（Cline `evals/analysis/src/metrics.ts`、Gemini CLI `evals`、Pi `packages/evals`）、jobs 与后台完成回灌（DeepSeek `tool-jobs`、Crush `job_report.go`、MiniMax `background-task`）、MCP 认证/输出限制（Pi `packages/mcp`）。

## 3. 网络检索记录（2026-12-30）

本轮网络检索工具不可用（WebSearch 调用返回 provider 错误）；按 `AGENTS.md` 第 9.8 条记录原因，并以下列本地规范/源码证据与既有调研替代：

| 主题 | 依据 | 结论 |
|---|---|---|
| Eval trials/pass@k | HumanEval（arXiv:2107.03374）无偏 pass@k 估计 `1 - C(n-c,k)/C(n,k)`；Cline `evals/analysis/src/metrics.ts`、Inspect AI 的 trials/多指标 | 采用无偏估计与逐 trial 指标累加；judge fail-closed |
| OTLP headers | OpenTelemetry OTLP/HTTP 规范与 `opentelemetry-otlp 0.33.1` `WithHttpConfig::with_headers` | 复用官方 SDK；指针引用凭据走 `CredentialProvider` |
| MCP Elicitation | MCP 2025-11-25 / 2026-07-28 规范 `elicitation/create` 與 MRTR；rmcp 3.17 `ClientHandler::create_elicitation` | 服务端请求挂起等待客户端作答，超时 Decline |
| 多进程租约 | SQLite 单写者与 fencing token（Kleppmann 租约/fencing 思想）；Codex/OpenCode 单进程 worker 假设 | 进程级 `runtime_leases` 表 + CAS + TTL + fence |
| SQLite 备份 | SQLite 官方 `VACUUM INTO` 文档 | 在基础设施层执行一致性备份，拒绝覆盖 |
| Goal usage_limited | Codex `ext/goal/src/accounting.rs` 与 `ProviderError::RateLimited/UsageLimited` 区分 | 新增 `UsageLimited` 状态与 provider 错误分类，不自动重试 |

## 4. 外部 Agent 框架对比

rig-core/AgentScope/LangGraph 等均未提供本项目所需的统一 Eval trials/LLM judge 协议、进程级 worker 租约或 MCP Elicitation RPC；各自实现方式（Inspect AI 的四元组 + trials、AgentScope background manager、Rig cassette）作为设计参考，具体接口按本项目 Ports & Adapters 边界重新定义。

## 5. 理论基础与标准映射

| 来源 | 映射 |
|---|---|
| HumanEval（arXiv:2107.03374） | `pass_at_k` 无偏估计与每 trial 独立隔离 |
| CoALA（arXiv:2309.02427）、ReAct（arXiv:2210.03629） | 后台完成回灌为观察注入；Goal judge 独立核验完成声明 |
| Kleppmann 租约/fencing | `runtime_leases.fence` 单调递增，续约条件包含 owner+fence |
| SQLite VACUUM INTO | 备份为单事务快照，不阻塞已提交读 |
| OTLP/HTTP 规范 | 请求头只承载认证/租户元数据，默认不采集正文 |

## 6. 实证复用

- 复用现有 `SeaORM 2`、`rmcp 3.17.0`、`opentelemetry-otlp 0.33.1`、`tokio`、`sqlx`（SeaORM 底层）、`uuid`；无新增依赖。
- 未引入 Python/Node Eval 框架；未自写 pass@k 之外的外部协议栈。
- 所有新增可调参数进入配置中心：`goal.max_requests`、`goal.max_active_time_ms`、`runtime.lease_ttl_ms`、`runtime.lease_renew_interval_ms`、`mcp.elicitation_timeout_ms`、`mcp.restart_base_ms`、`mcp.restart_max_ms`、`telemetry.otel.headers`。

## 7. 方案选项

由于 Default 模式无法使用选项式 ask-user-question 工具，按规则记录并采用推荐方案：

1. Eval trials：按场景配置 `trials`/`pass_at_k`/`judge_rubric`，默认 1，judge 未注入时 fail closed（推荐）。
2. Goal 预算：新增请求数与活跃时间窗口预算，超限进入 `budget_limited`，沿用恢复窗口重置语义（推荐）。
3. 后台补投：持久化 `delivered_at_ms`，启动时只补投未确认终态通知（推荐，避免重复通知）。
4. 租约：SQLite 进程级租约 + fencing，Cron/Outbox worker 获取后续约，失败即停止（推荐）。
5. MCP Elicitation：挂起等待 + RPC 作答 + 超时 Decline；stdio 连接失败指数退避（推荐）。
6. OTLP headers：配置对象 + `credential:` 引用，复用系统凭据提供者（推荐）。
7. 备份：`VACUUM INTO` 导出，目标存在时拒绝覆盖（推荐）。

## 8. 验收与残留风险

- 新增/修改测试：`eval_trials`、`mcp_elicitation`、`runtime_leases`、`database_backup`、`goal_config`、`goal_rpc`、`goal_limits`、`telemetry_otel_config`、`background_persistence` 等全部通过。
- 残留：后台 PTY 与真实跨重启进程重附着需要独立 supervisor；MCP 交互式 OAuth 需要客户端回调 UI；ACP/Sidecar 与 OTLP 日志桥接尚未实现，需后续专项调研。
