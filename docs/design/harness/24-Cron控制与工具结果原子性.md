# 24 Cron 控制（暂停/恢复）与工具结果事件原子性

- 状态：已实施（2026-12-30）
- 关联调研：`docs/research/20261230-cron-controls-and-tool-result-atomicity.md`
- 关联 ADR：`docs/adr/0033-cron-controls-and-tool-result-atomicity.md`
- 范围：`oc-protocol`（Cron DTO/方法/工具常量/schema）；`oc-core` 的 `harness/cron/{types,error,ports,scheduler,scheduler/controls}`、`domain/repositories`（CronRepository）、`infrastructure/persistence/repositories/cron.rs`、`harness/tools/cron/{pause,resume,format,mod}`、`harness/assembly/tools.rs`、`harness/policy/defaults.rs`、`rpc/handlers/cron.rs`、`rpc/dispatch.rs`、`harness/tool_executor/{prepare,execute,approve,events}`、`harness/driver/tool_step.rs`；测试与文档。

## 1. 目标与非目标

- 目标：
  1. Cron 生命周期补齐 `Paused`：`cron_pause`/`cron_resume` 工具 + `cron.pause`/`cron.resume` RPC；暂停不参与调度、不计活跃配额；恢复按注入时钟重算下一次触发并校验过期时间；幂等与终态拒绝语义明确。
  2. 工具执行结果与事件一致性：`ToolCallCompleted` 从 `ToolExecutor` 移入 `tool_step` 的 UnitOfWork，与工具结果消息、RunSnapshot 同事务提交/回滚。
  3. Cron DTO（含新控制参数/结果）纳入协议 schema 并重新生成。
- 非目标：Cron `update`/表达式修改；暂停任务的运行历史重写；跨进程调度租约；`ToolCallStarted`/审批事件移入 UoW（开始与等待审批需即时可见）。

## 2. Cron 状态机与接口

```text
Active --pause--> Paused --resume--> Active
   \                  \
    \--slot done/expiry--> Done <--（不可暂停/恢复，InvalidState）
```

- 仓储条件更新：`pause_schedule(session,id,now)` 仅在 `status=active` 时置 `paused` 且 `next_run_at_ms=NULL`；`resume_schedule(session,id,next,now)` 仅在 `status=paused` 时置 `active` 并写入 `next_run_at_ms`。
- `CronScheduler::pause`：不存在/跨会话 → `NotFound`；Active → 条件更新后重读（竞争时重读确认）；Paused → 原样返回；Done → `InvalidState`。
- `CronScheduler::resume`：Paused → `next_occurrence_ms(expr, tz, now)`，无下一次 → `InvalidCron`，`next > expires_at_ms` → `InvalidState("任务已过期")`，条件更新后重读；Active → 原样返回；Done → `InvalidState`。
- 工具：`cron_pause`/`cron_resume` 参数 `{id}`，Low、mutating；业务错误以 `ToolOutput::error` 返回（不存在/不允许），系统错误 `ToolError::Cron`。默认策略 `CRON_MANAGEMENT_TOOLS` 加入二者（Allow）。
- RPC：`cron.pause`/`cron.resume` 参数 `CronControlParams{session_id,schedule_id}`，返回 `CronScheduleResult{schedule}`；要求会话存在；`InvalidState`/`InvalidCron` → `INVALID_PARAMS`，`NotFound` → `NOT_FOUND`。

## 3. 工具结果原子性

- `DefaultToolExecutor` 只保留 `ToolCallStarted`、审批请求/解析事件；拒绝/校验失败/审批拒绝/环境失败/正常执行均只返回 `ToolExecutionRecord{status,...}`，不写 `ToolCallCompleted`。
- `driver/tool_step::apply_tool_result` 依据 `record.status` 构造 payload（run_id/turn_id/tool_call_id/tool_name/status），在 `persist_tool_result` 的单个 `with_unit_of_work` 中依次写：工具结果消息、`ToolCallCompleted` 事件、RunSnapshot；任一失败整体回滚，turn 失败并记录 `TurnFailed`。
- `ToolCallStarted` 仍在执行前记录（可观测性要求：工具开始/等待审批必须立即可见）。

## 4. 测试与验收

- `tests/cron_controls.rs`：暂停后 tick 不执行；恢复重算 next 并执行；幂等；Done 拒绝；跨会话 NotFound；工具与 RPC。
- `tests/tool_result_atomicity.rs`：自定义 `UnitOfWorkFactory` 在第 2 次提交（工具结果事务）注入失败 → 无工具结果消息、无 `ToolCallCompleted`、存在 `TurnFailed`。
- 门禁：schema 生成与 `--check`、fmt、clippy、doc、全量测试（排除 `oc-sandbox-native`）。
