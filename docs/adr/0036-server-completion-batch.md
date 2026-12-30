# ADR-0036：服务端剩余能力补齐批次

- 状态：已接受（2026-12-30）
- 调研：`docs/research/20261230-harness-server-completion.md`
- 设计：`docs/design/harness/27-服务端剩余能力补齐.md`

## 决策

1. Eval 增加 `trials/pass_at_k/judge_rubric` 与 `EvalJudge` 端口；`ProviderEvalJudge` 复用 `ChatProvider`，未注入 judge 时 fail closed。
2. Goal 增加 `UsageLimited` 状态、请求/活跃时间预算与 `GoalJudge` 端口；`ProviderError::UsageLimited` 独立于瞬时限流且不自动重试。
3. `background_tasks.delivered_at_ms` 持久化送达状态，启动时补投未送达终态通知；不引入后台 supervisor。
4. 新增 `runtime_leases` 表与 `RuntimeLeaseRepository`；Cron/Outbox worker 使用 `WorkerLease`/`LeaseGuard` 获取、续约与释放，租约 TTL/续约间隔进入配置中心。
5. MCP Elicitation 由 `McpElicitationBroker` 挂起并以 RPC 作答，超时 Decline；stdio 连接失败按配置指数退避；协议新增 `mcp.elicitation.*`。
6. OTLP 请求头通过 `telemetry.otel.headers` 配置与 `credential:` 引用解析；数据库备份使用 `VACUUM INTO` 并拒绝覆盖。
7. 开发期仍为单基线；稳定前不引入增量迁移，备份与恢复以整库快照为准。

## 不变式与后果

- Goal 预算只在 `active` 窗口记账；`budget_limited`/`usage_limited` 恢复时重置窗口计数。
- 后台补投至少一次；送达标记仅在消息持久化成功后写入；中断任务不会伪造输出。
- 租约 fencing 单调递增；旧 fence 无法续约或释放；worker 失去租约立即停止。
- Elicitation 超时/取消一律 Decline；未知请求返回 `NOT_FOUND`。
- 备份不回写源库；目标存在必须失败，恢复由用户在 Core 停止后替换数据库文件。
- 已同步 `docs/design/harness/README.md`、`docs/adr/README.md`、`docs/standards/agent-verified-components.md` 与 `docs/standards/migration-matrix.md`。
