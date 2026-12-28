# ADR-0006：持久化 Cron 定时任务调度、注入 turn 与 worker 生命周期

- 状态：已接受
- 日期：2026-12-28
- 决策者：OpenCreative 团队 + 用户确认（选择方案 A）
- 取代：无

## 背景

Harness 清单 s14（Cron Scheduler）要求用户/模型可把自包含提示词安排在指定时间（一次性提醒或周期任务）自动执行，并满足重启持久化、可审计、不重叠、可控成本与不绕过权限。调研见 `docs/research/20261228-cron-scheduler.md`：Claude Code（CronCreate/CronDelete/CronList）、OpenClaude/OpenCode/Cline/DeepSeek（持久化调度、漏跑与过期语义）、Mastra（本地时区、信号注入、busy 跳过）等均采用「持久化调度定义 + 绑定目标会话 + 到期注入消息 + 运行历史」模型。

本项目已有约束与可复用能力：

1. SQLite 是唯一真相源，必须使用 SeaORM 2 + DDD 分层与单一 baseline；时间统一 UTC 毫秒并由 `Clock` 注入。
2. `StateMachineAgentLoop::run_injected_turn`（s06 已实现）可执行已注入消息的 turn，不重复追加用户消息；`TurnRegistry` 已提供每会话单活 turn 守卫。
3. 工具必须经 `ToolRegistry`/`ToolExecutor`，审批/策略/沙箱/预算不得被调度绕过。
4. 通用时间解析能力必须复用成熟 crate，禁止自研 cron 解析器或时区库。

## 备选方案

| 方案 | 内容 | 代价 | 结论 |
|---|---|---|---|
| A（用户选择） | SQLite 持久化 Session 绑定定时提示词调度（2 表 + croner/jiff + 3 工具 + worker + 6 配置） | 需要新增持久化、注入与 worker 生命周期 | **采用** |
| B | 仅内存态会话级 cron（Claude Code session-only） | 重启丢失、无法审计 | 不采用 |
| C | 完整自动化平台（多触发/多动作/pause-resume/runNow/update/RPC/租约/无人值守） | 范围约为 A 的 2-3 倍 | 后续演进 |
| D | 仅 shell 命令托管（类系统 crontab） | 不触发 Agent turn，偏离 Harness 定位 | 不采用 |

## 决策

### 1. 领域模块与端口

1. 新增 `harness/cron/`：`CronScheduler` 端口、`DefaultCronScheduler`、`CronRuntime`、`CronSettings`、`CronSchedule`/`CronRun`/`CronStatus`/`CronRunStatus`/`CronOutcome`、`CronTickReport` 与 `CronError`；执行逻辑拆为 `scheduler/execution.rs`，每条生产文件满足 ≤400 行与单一职责。
2. cron 表达式解析/时区/next 计算复用 `croner 5.1.2`（`std+jiff+serde`，MIT）与 `jiff 1.1.1`（Unlicense/MIT），强制 5 字段 POSIX/Vixie；禁止自研解析器或时区库。
3. 工具通过 `Weak<dyn CronScheduler>` 持有调度器，避免 `Harness.tools → 工具 → 调度器 → ToolRegistry` 引用环；`Harness` 持有 `pub cron: Arc<dyn CronScheduler>` 并在 `Harness::new` 装配。

### 2. 持久化与 DDD

1. baseline 新增 `cron_schedules`（`id` 主键、`session_id`/`project_id` 外键级联、`name`、`cron_expression`、`timezone`、`prompt`、`recurring`、`status`、`next_run_at_ms`、`expires_at_ms`、`last_run_at_ms`、`last_outcome`、`last_error`、`run_count`、`created_at_ms`、`updated_at_ms`）与 `cron_runs`（`id`、`schedule_id` 外键级联、`scheduled_for_ms`、`started_at_ms`、`finished_at_ms`、`status`、`late`、`turn_id`、`run_id`、`error`）。
2. 索引：`idx_cron_schedules_session`、`idx_cron_schedules_due(status,next_run_at_ms)`、`idx_cron_runs_schedule_started(schedule_id,started_at_ms)`。
3. `domain::repositories::CronRepository` 定义端口与 `Repositories.cron`；实现 `SqliteCronRepository` 仅使用 SeaORM 实体/查询构建器/事务。创建时在事务内校验会话/项目一致与活跃配额；`claim_due` 以 `status='active' AND next_run_at_ms=expected` CAS 更新调度并插入 `running` 运行记录；`finish_run` 在同一事务更新运行记录与调度摘要；删除调度级联删除运行历史。
4. 运行历史只追加；`run_count` 与 `last_run_at_ms` 只对实际开始过 turn 的终态（`succeeded`/`failed`/`cancelled`）更新，`skipped_busy`/`skipped_missed` 不增加执行次数。

### 3. 时间与调度语义

1. 5 字段 POSIX/Vixie（0/7=周日，1=周一）+ IANA 时区；`timezone` 省略时解析系统本地 IANA 时区，无法判定时显式回退 `UTC` 并在创建结果返回实际时区；非法表达式/时区拒绝创建。
2. `recurring=true`（默认）为周期任务，默认 30 天 TTL（`cron.max_age_days`，0=不过期）；`recurring=false` 为一次性任务，触发后 `status=done`、`next_run_at_ms=NULL`。
3. 到期槽位先认领再执行：`late = now - scheduled_for >= 60_000ms`；`catch_up=true` 时迟到槽位补跑一次（`late=true`）后直接跳到当前时间之后的下一次槽位，不补 backlog；`catch_up=false` 时写入 `skipped_missed` 运行记录并推进，不注入消息。
4. 目标会话已有活动 turn 时 `TurnRegistry::try_start` 返回 `ActiveTurnExists` → 记录 `skipped_busy`、不注入消息、`next_run_at` 已前进；失败/取消只记录不立即重试；同一调度依赖 claim CAS 与顺序 tick 不重叠。
5. `expire_schedules` 在 tick 开头将 `expires_at_ms < now` 的活跃调度标记 `done`、`last_outcome=expired`；到期前最后合法槽位可执行，执行后若 next 晚于 expires 则转为 `done`。
6. 停机恢复：worker 启动调用 `recover_interrupted()` 将遗留 `running` 运行记录标为 `interrupted` 并写 `finished_at_ms`；不重放该槽位（at-most-once）。

### 4. 注入、审批与执行

1. 到期后向绑定会话写入 `MessageRole::User` 的 harness 注入消息：固定前缀声明“系统按计划注入、不是用户实时输入、不要复述标签”，正文为 `<scheduled-task id="…" name="…" scheduled_for_ms="…" fired_at_ms="…" late="…">prompt</scheduled-task>`，属性值转义引号与换行。
2. 注入后经 `TurnRegistry::try_start` 获取单活守卫，使用 `StateMachineAgentLoop::new(...)` + `run_injected_turn` 运行 turn；不新增第二套 Agent 循环。调度触发的 turn 仍走同一 `PolicyEvaluator`/`ApprovalGateway`/`ExecutionEnvironment`/预算/账单，不绕过审批（无人值守时需审批工具等待至 TTL 并按现有 fail-closed 语义拒绝）。
3. 调度器消费注入的 `Clock` 做调度时间计算；测试可注入 `ManualClock` 实现确定性。

### 5. 工具、配置与 worker

1. 工具归入 `tools/cron/{mod,format,create,list,delete}.rs`：`cron_create`（`cron`/`prompt`/`recurring?`/`timezone?`/`name?`，风险 Medium→默认 Ask）、`cron_list`（Low→Allow）、`cron_delete`（`id`，Low→Allow，mutating 能力）；仅操作当前会话，按 `session_id` 隔离。
2. 6 条配置进入单一 baseline 与 `RuntimeConfig`：`cron.enabled`（true）、`cron.max_schedules`（50，1..=200）、`cron.max_concurrent`（2，1..=8）、`cron.max_age_days`（30，0..=3650）、`cron.poll_interval_ms`（15000，1000..=300000）、`cron.catch_up`（true）；配置总数 97。
3. `cron.enabled=false` 时不注册 cron 工具、不启动 worker；`tick` 返回空报告。
4. `run_cron_worker(scheduler, poll_interval_ms, shutdown)` 启动恢复后按 `min(poll_interval_ms, next_due-now)` 休眠（至少 1ms）；一次 tick 后 `has_more_due=true` 立即继续，否则重新计算；tick 失败记录日志并按轮询间隔退避；收到 `shutdown=true` 或关闭通道释放后退出。
5. CLI `serve` 在 `cron.enabled=true` 时启动 worker，并与 IPC 服务共享关闭信号；服务退出后等待 worker 收尾。`CoreService::cron_scheduler()` 暴露调度器句柄。

## 后果与风险

- 正向：调度定义/运行历史持久化、可审计；复用现有 turn/工具/审批/预算体系，不产生绕过路径；cron 解析与 DST 处理由成熟库承担；工具/持久化/worker 解耦，测试可注入 `ManualClock` 与 `MockProvider`。
- 负向/风险：
  1. 调度为尽力而为，不保证精确到秒；worker 休眠上限与并发执行会引入延迟，迟到槽位按补跑/跳过策略处理。
  2. 进程崩溃时已认领但未完成的槽位不重放（at-most-once），运行记录由启动恢复标记 `interrupted`。
  3. 需审批的调度任务在无人值守时会等待审批 TTL 并失败；后续可增加 Cline 式 `unattended` 策略（需新 ADR）。
  4. 本批不含 RPC/UI、pause/resume/runNow/update、shell/代码动作、事件触发、多进程租约与跨进程 leader 选主。
  5. 调度在执行期间占用 `max_concurrent` 名额；长耗时 turn 会降低同批其他到期任务吞吐，后续可评估异步派发或独立 worker 池。

## 关联文档

- 调研与方案：`docs/research/20261228-cron-scheduler.md`
- 相关设计：`docs/design/harness/05-工具与执行系统.md`、`docs/design/harness/12-重构路线图与验收门槛.md`、`docs/design/harness/14-配置中心与执行环境.md`
- 相关 ADR：`docs/adr/0003-seaorm-ddd-persistence.md`、`docs/adr/0005-subagent-sessions-and-background-delivery.md`
