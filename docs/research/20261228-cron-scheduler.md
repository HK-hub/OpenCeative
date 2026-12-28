# 调研与决策：Cron Scheduler（s14 定时任务调度）

- 日期：2026-12-28
- 关联需求/设计：Harness 20 项清单 s14 Cron Scheduler；`docs/design/harness/05-工具与执行系统.md`（工具管线）、`docs/design/harness/03-AgentLoop与运行时.md`（Turn 协调与注入）、`docs/design/harness/14-配置中心与执行环境.md`
- 关联规则：`AGENTS.md` 第 9、10、11 节；`docs/rules/reference-research.md`；项目 Skill `technical-selection-research`
- 状态：**已完成调研、用户确认（方案 A）并实施验收通过（2026-12-28）**
- 调研结论（推荐方案 A）：
  1. 新增 `harness/cron/` 领域模块：`CronScheduler` 端口 + `DefaultCronScheduler` + `CronSettings`；SQLite 持久化 `cron_schedules`（定义/下次触发/状态/统计）与 `cron_runs`（只追加运行历史）。
  2. 触发模型：**Schedule 绑定创建它的会话**，到期时向该会话注入 `<scheduled-task>` 框架的 harness 用户消息，并复用 `TurnRegistry::try_start` + `StateMachineAgentLoop::run_injected_turn` 运行一轮 turn（复用 s06 子代理通知的注入/唤醒机制，不新增第二套 Agent 循环）。
  3. 规则：标准 5 字段 POSIX/Vixie cron（本地时间/IANA 时区，`0 9 * * 1-5` = 工作日 9 点）、`recurring`（默认 true）区分周期任务与一次性任务；周期任务默认 30 天自动过期；数据库持久化，重启后保留。
  4. 漏跑/忙碌/重叠策略：停机恢复后**最多补跑一次过期槽位**（`late` 标记）随后跳到下一次；目标会话已有活动 turn 时跳过该次并记录 `skipped_busy`；同一调度不会并发重叠；失败不立即重试，等到下一槽位。
  5. 工具：`cron_create`（Medium→Ask）、`cron_list`（Low→Allow）、`cron_delete`（Low→Allow），任务归属当前会话且按会话隔离。
  6. 调度 worker 接入 Core/CLI：`run_cron_worker` 随 `serve` 启动与关闭信号退出；启动时把遗留 `running` 运行记录标记为 `interrupted`；`cron.enabled=false` 时不注册工具也不启动 worker。
  7. 依赖复用：cron 表达式/时区计算复用 `croner 5.1.2`（MIT，带 `jiff` 后端）+ `jiff 1.1.1`（Unlicense/MIT，已在 Cargo.lock）；不自己写解析器/时区库。
  8. 本批不含：RPC/UI 管理端点、pause/resume/run-now/update 工具、shell/代码动作、事件触发（event bus）、跨进程租约、审批镜像/无人值守策略；这些作为后续演进（方案 C）。

## 1. 问题与约束

- 问题：让用户/模型把「自包含提示词」安排在指定时间（一次性提醒或周期任务）自动执行，且重启后不丢、可审计、可控成本、不重叠、不绕过权限。
- 架构约束：`oc-core` 为唯一组合根；工具经 `ToolRegistry`/`ToolExecutor`；Agent 运行只走 `StateMachineAgentLoop`/`TurnRegistry`；SQLite 为唯一真相源，SeaORM + DDD 分层（entities/mappers/repositories/migrations）；时间统一 UTC 毫秒 + 可注入 `Clock`；`oc-core` `#![forbid(unsafe_code)]`。
- 已有不变量：每会话至多一个活动 turn（`TurnRegistry`）；消息只追加；事件只追加；审批绑定（session/run/call_index/摘要/epoch/过期）；配置进入数据库配置中心（`config_definitions/config_values/config_history`）；开发期无内部兼容，baseline 直接演进。
- 可复用现有机制：`StateMachineAgentLoop::run_injected_turn`（s06 已实现：不追加用户消息、直接运行已注入消息的 turn）、`TurnRegistry::try_start`（单活守卫）、`StateMachineAgentLoop::new`（由端口装配循环）。

## 2. 本地参考 Agent 全量调研（`references/` 16 个项目）

快照日期：2026-12-28。提交号来自 `references/<project>`（`git rev-parse --short=12 HEAD`）。

| 项目 | 提交号 | 相关性 | 证据路径 | 设计模式/算法/数据结构 | 依赖/SDK/测试 | 可借鉴与不适用项 |
|---|---|---|---|---|---|---|
| claude-code | `ff48a07d3757`（提示词快照 `b805324`） | 直接相关 | `references/system-prompts-leaks/Anthropic/claude-code/claude-code-fable-5.2.md` `## CronCreate` / `## CronDelete` / `## CronList`；`claude-code-opus-5.md` 同章节 | 工具 `CronCreate`/`CronDelete`/`CronList`：`cron`(5 字段本地时区)/`prompt`/`recurring`(默认 true)/`durable`（无实际作用）；`recurring:false` 触发一次后自动删除；返回 job id 与该任务实际 next run 时间；仅 REPL 空闲时触发（非查询中）；每任务固定 offset/抖动（周期最多延迟 50% 周期且 ≤30 分钟，一次性 :00/:30 最多提前 90s）；周期任务 30 天自动过期（最后一次运行附带说明后删除）；提示模型避开 :00/:30；实时监视用 Monitor 而非 cron | 仅提示词快照（无源码）；工具 schema 为 JSON Schema | 采用：5 字段本地时区语义、`recurring` 一次性/周期模型、返回真实 next run、会话绑定、TTL 自动过期、空闲触发（忙碌跳过）、next run 写入工具结果；不采用（本批）：每任务抖动 offset、30 天到期文本说明、Monitor 工具（属其他组件） |
| openclaude | `02223d95c6c8` | 直接相关 | `src/utils/cronScheduler.ts`（`CHECK_INTERVAL_MS=1000`、`LOCK_PROBE_INTERVAL_MS=5000`、`isRecurringTaskAged`、`onFire/onMissed/onFireTask`、`filter`、`isKilled`、`getNextFireTime`）、`src/utils/cronTasks.ts`、`src/utils/cronTasksLock.ts`、`src/tools/ScheduleCronTool/prompt.ts`、`src/skills/bundled/loop.ts` | `.claude/scheduled_tasks.json` 文件 + chokidar watch + 1s 检查定时器；文件锁按 PID 选主（5s 重试接管）；`CronJitterConfig`、`recurringMaxAgeMs`（0=无限）；`findMissedTasks`/`onMissed` 处理停机漏跑；`isLoading` 门控忙碌时延迟到空闲；`DEFAULT_MAX_AGE_DAYS`；`/loop` 技能解析间隔并生成维护提示词 | TypeScript；`chokidar`；单测覆盖 jitter/missed/lock | 采用：持久化调度定义 + 锁/单主思路（本批本地单进程简化）、`maxAgeMs=0` 表示永不过期、`onMissed` 漏跑识别、忙碌门控、任务过滤/健康开关（`cron.enabled`）；不采用：JSON 文件存储（本项目用 SQLite）、1s 轮询（本项目按 next due + 最大休眠）、`/loop` 语义 |
| opencode | `b12e47f12dbd` | 直接相关 | `packages/core/src/automation.ts`、`packages/core/src/automation/{lifecycle,sql,code,shell,event,author}.ts` | Automation 子系统：SQLite 表 + Drizzle；触发器 `at`/`every`/`cron`/`event`；动作 `prompt`（投递到 session/subagent，注入 synthetic 用户消息并带 metadata）/`code`/`shell`；生命周期 `active`/`paused`/`done`，`nextDue`；`LATE_AFTER=1min` 标记 late；过期（`expires`）后迟到槽位不跑；漏跑槽位跳过（停机后最多补一次）；`RUN_CONCURRENCY=4`；`MAX_SLEEP=30s` 定期重读表防时钟跳变；SQLite 租约选主（`automation:leader`，`LEADER_TTL=2*MAX_SLEEP`，每次运行前重新 claim）；失败/目录缺失退避（failed 5min、disabled 1h）；`runNow` 不占槽位；同 automation 不重叠；`MIN_PROMPT_INTERVAL=1min`；时间触发支持 `in N minutes`/ISO/带偏移/本地时区；工具/服务接口 create/update/list/get/pause/resume/runNow/remove/tick | TypeScript/Effect；SQLite/Drizzle；大量测试 | 采用：SQLite 持久化、状态机 active/done、下次触发字段、漏跑最多补一次、1 分钟 late 标记、同任务不重叠、每轮次重新校验、`MAX_SLEEP` 重读表、失败不重试到下一槽位、`expires` 过期语义、prompt 注入带来源标记；不采用：多动作 code/shell、事件 watch（MCP）、pause/resume/update/runNow、多进程租约选主（本地单实例） |
| deepseek-harness | `e018ed8b99ec` | 直接相关 | `packages/schedule/schedule/src/{domain,runtime,storage,types,update,delivery-history,time-source,cleanup-failure,workspace-targets}.ts`；`packages/schedule/tool-schedule/src/index.ts`；`packages/util/time/src/{cron,recurrence}.ts` | Host 级 Schedule 服务：任务归属 Host 而非 Session；类型 `rrule`/`cron`/`every`/`after`/`at`/`daily`/`weekly`；目标 `session` / `new_once`（首次开新 session 后复用）/ `new`（每次新 session，受最小间隔限制）；工具 `schedule_create`/`schedule_list`/`schedule_view`/`schedule_edit`；`MIN_EVERY_INTERVAL_SECONDS=60`、`MAX_TITLE_LENGTH=120`、`MIN_DELIVERY_INTERVAL_MS=60s`；说明明确“停机后只投递最新一次漏跑，崩溃后可能重复投递”；子代理禁止使用定时任务；交付历史、保留窗口、按目标 Session 批量合并提醒 | TypeScript；Temporal polyfill；严格单测（cron/rrule/weekly/delivery） | 采用：Host 持久化 + 明确投递语义文案（漏跑只补最新一次）、最小间隔 60s、标题长度限制、子代理禁用调度（本项目通过工具白名单在 depth 达限时移除？可按需）；不采用：RRULE/多类型触发、target `new`/`new_once`、批量合并、交付历史 |
| minimax-code | `83d6ef829e74` | 直接相关 | `packages/agent-modules/cron/src/{types,busy-queue,executor,registry,active-hours,report-delivery,retired-cleanup}.ts` | `.md` cron 配置（frontmatter：`schedule`/`scheduleType cron|once`/`runAtMs`/`deleteAfterRun`/`timezone`/`activeHours`/`session mode root|sessionId|new(keepSessions)`，prompt 在正文）；`BusyQueue` 忙碌队列（同 session+cron latest-wins，TTL 30min，session 任意终态事件触发 drain）；每任务 session 历史读写锁；activeHours 时段限制；IM 渠道投递与 `retired-cleanup` | TypeScript/Zod；事件总线 | 采用：`scheduleType`/`deleteAfterRun` 语义、`activeHours` 想法（后续）、忙碌时“排队/跳过”作为可选策略依据、终态事件触发后续处理（与 `TurnGuard` 释放一致）；不采用（本批）：活跃时段、IM 投递、latest-wins 队列（v1 跳过 busy 并记录） |
| grok-build | `2bdd1d6a6369` | 直接相关 | `crates/codegen/xai-grok-tools/src/implementations/grok_build/scheduler/{create,delete,list,interval,types,occurrence_journal}.rs`；`crates/common/xai-tool-runtime/src/notification.rs:229-254` | `SchedulerCreate/Delete/List` 工具：interval 字符串 `5m`/`2h`/`1d`/`60s`（最小 60s）、`prompt`、`task_id` 原地更新（保留相位）、`recurring`（默认 true）、`durable`（默认 false 仅会话内）、`fire_immediately`（默认 false 等第一个间隔）；最多 50 个任务；任务 TTL 天数自动过期；`ScheduledTaskCreated/Fired/Removed` 通知含 `task_id`/`prompt`/`human_schedule`/`next_fire_at`；`occurrence_journal` 持久化一次性任务的 fire/removal 版本收据与重启对账（防重复/漏删） | Rust；`tokio`/`chrono`/`uuid`；scheduler 单测 + journal 测试 | 采用：最大任务数上限、一次性/周期 TTL、不改相位（保留周期相位）、`fire_immediately` 可选、生命周期通知/对账思路、`timezone`/`next_fire_at` 展示；不采用：仅 interval（无 cron 字段）、原地更新、journal UUIDv7 版本收据（本批用 DB CAS） |
| cline | `9989d14323e8` | 直接相关 | `sdk/ARCHITECTURE.md`（Scheduled Agents / File-Based And Event-Driven Automation）；`sdk/packages/core/src/cron/{specs,store,runner,service,reports}`；`sdk/packages/shared/src/cron/cron-spec-types.ts`；`apps/cli/src/wizards/schedule/cron-presets.ts`；`README.md`（`cline schedule create ... --cron "0 9 * * MON-FRI"`） | `@cline/core` cron 子系统：`.cline/cron/*.md`（YAML frontmatter）+ `events/*.event.md`；`CronSpec` 判别联合 `one_off|schedule|event`；独立 `cron.db` SQLite；Reconciler 扫描 upsert（坏 spec 记录 `parse_status=invalid` 不静默丢弃，文件消失标记 removed 并取消 queued runs）；Watcher 250ms debounce 触发 reconcile；Materializer：one-off 每个 `(spec_id,revision)` 最多一条 run；schedule “启动时补一次过期槽位后前进”；`getNextCronTime` 时区感知；事件 ingress 事务写 event log + 匹配 run + dedupe/debounce/cooldown；Schedule tool + CLI 向导（cron 预设）；automation 策略 manual/auto_start/unattended 与并发/链深/小时启动护栏 | TypeScript；SQLite；大量单测 | 采用：持久化 spec + 运行记录、坏数据显式记录而非丢弃、单次一次性任务只执行一次（按 revision 去重）、启动补一次过期后前进、时区感知 next cron、删除级联取消/清理、运行统计；不采用：文件式 spec 编辑/文件监听、事件触发、多策略无人值守 |
| rig | `96958b725c2c` | 直接相关 | `corpus/base/src/cron_agent.rs`、`corpus/base/src/cron_agent/schedule.rs` | `CronPlugin`：`/cron add [--catch-up] "<schedule>" <prompt>`、`/cron list/remove/run`；`schedule` 工具；schedule 语法 `every 30m`/`in 1h`/五字段本地时区 cron（`SEARCH_DAYS=366*8` 搜索上限）；`CronJobs` 随会话保存；`next()` 计算下次 tick；每次运行 spawn 一个一次性 helper 子代理 `cron:<id>`，最终答案作为 note 回传给 owner；`--catch-up` 控制启动是否补跑停机期间的 tick | Rust（chrono、Bevy ECS）；Rust 单测 | 采用：5 字段本地时区、最多搜索 8 年避免无解死循环、`every`/`in` 可选扩展、`--catch-up` 语义、把最终答复回传父会话；不采用：Bevy ECS 实现、每次新子代理（本批向目标会话注入 turn 保留对话连续性） |
| goose | `bdaead165409` | 直接相关 | `crates/goose/src/agents/schedule_tool.rs`、`crates/goose/src/scheduler/{full,common}.rs`、`scheduler_trait.rs` | `ScheduleTool` action：`list`/`create`/`run_now`/`pause`/`unpause`/`delete`/`kill`/`inspect`/`sessions`/`session_content`；基于 `tokio_cron_scheduler` + 本地文件持久化 `ScheduledJob`（`JobId`、legacy 5 字段自动转 6 字段、`Job::new_async_tz` 本地时区、运行/完成状态持久化）；recipe 调度校验（≤1MiB、必须含 `instructions` 或 `prompt`） | Rust；`tokio-cron-scheduler`、`chrono`；ACP 集成 | 采用：动作面完整思路（后续加 pause/resume/run_now）、recipe 大小限制、job 状态持久化位；不采用：直接嵌 `tokio-cron-scheduler`（其内存 job store + 自建调度循环难以复用本项目 SQLite 事务 CAS/测试可控时钟）、6 字段 cron 兼容转换 |
| qwen-code | `b41dd7011df8` | 相关（UI/自动化） | `packages/web-shell/client/hooks/useSessionScheduledTasks.ts`、`utils/scheduledTaskManualRun.test.ts`、`packages/serve/src/hosted-automation-{gate,session}.ts`、`scripts/run-managed-agent-server-e2e.ts:2783,3196` | Web shell 展示/手动运行会话定时任务；serve 侧 hosted automation 门控；测试提到真实 cron 工具（create/list/clear）与后台 daemon 调度 | TypeScript | 采用：会话级定时任务 UI/手动运行语义（后续客户端阶段）；核心 cron 引擎不在本地裁剪范围，不采用实现 |
| crush | `815e0190c71d` | 不相关（本主题） | 全仓检索无 cron/scheduled task 实现（仅 background jobs） | — | Go | 已检查排除（后台任务属其他组件） |
| pi | `a6f957f279b5` | 不相关（本主题） | `packages/env/daemon/src/agent/service.rs:409,593`（仅提示用 `crontab @reboot` 启动守护进程） | 无 Agent 定时任务 | TypeScript | 已检查排除 |
| gemini-cli | `65067659da4d` | 不相关（本主题） | 全仓检索无 cron/scheduler | — | TypeScript | 已检查排除 |
| aider | `5dc9490bb35f` | 不相关 | 全仓检索无定时任务实现 | — | Python | 已检查排除 |
| openhands | `d013c64a6b05` | 相关（仅前端/外部服务） | `docs/architecture.md`（“不运行 scheduled/event-triggered automations without an automation backend”；Automation Server 为独立运行时服务）；`src/utils/automation-*.ts`（模板/导出/drafts） | 定时/事件自动化由独立 Automation Server 负责，仓库内是 UI 与模板工具 | TypeScript/React | 采用：自动化模板与 UI 配置思路（后续）；不采用实现（无本地调度器源码） |
| codex | `c38deaad7415` | 相关（插件声明） | `codex-rs/app-server-protocol/src/protocol/v2/plugin.rs:777-820`（`ScheduledTaskSummary{key,name,prompt,schedule}`，`ScheduledTaskSchedule::{Hourly,Daily,Weekdays,Weekly}`，`ScheduledTaskWeekday`）；`codex-rs/plugin-materialization/src/remote.rs:550` | 插件可声明定时任务摘要（小时/每日/工作日/每周 + 时间），由宿主插件体系读取；未发现模型可调用的本地 cron 工具或调度 worker（仓库内 `update_loop` 为自动更新轮询，不是 Agent 定时任务） | Rust/TS 协议 | 采用：插件声明式 schedule 结构（`Hourly/Daily/Weekdays/Weekly` 领域枚举参考，以及“定时任务属于插件/宿主能力”的边界）；本批不实现插件定时任务执行 |

## 3. 网络检索记录（2026-12-28）

| 检索目标 | 方式 / URL | 结果 | 用于决策 |
|---|---|---|---|
| 内置 web_search | 工具调用 | 不可用（Provider 鉴权/额度错误 `PROVIDER_AUTH_ERROR`） | 改用 `curl`/crates.io API 直接检索 |
| Rust cron crate 生态 | crates.io API：`https://crates.io/api/v1/crates?q=cron&per_page=15&sort=downloads` | 返回：`cron 0.17.0`（dl 37,267,146；recent 12,592,086；更新 2026-06-18）、`croner 5.1.2`（dl 17,834,553；recent 8,590,452；更新 2026-12-23）、`tokio-cron-scheduler 0.15.1`（dl 8,336,946；recent 1,931,946；更新 2025-10-28）、`cron-parser 0.13.0`（dl 3,183,191；updated 2026-11-25）、`saffron 0.1.0`（old 2021，non-standard license）、`apalis 1.5.0`（通用任务队列） | 选型矩阵 §6 |
| 候选 crate 元数据 | `https://crates.io/api/v1/crates/{cron,croner,cron-schedule,tokio-cron-scheduler,chrono-tz,jiff,saffron,job_scheduler_ng}` | `cron 0.17.0`：MIT OR Apache-2.0；`croner 5.1.2`：MIT，rust-version 1.85，features `chrono/jiff/serde/std`；`cron-schedule 0.3.1`：MIT（2023 停更，dl 42,240）；`tokio-cron-scheduler 0.15.1`：MIT/Apache-2.0；`chrono-tz 0.10.4`：MIT OR Apache-2.0（dl 237,731,244）；`jiff 1.1.1`：Unlicense OR MIT（dl 407,427,757，默认 features 含 `std,tz-system,tz-fat,tzdb-bundle-platform,tzdb-zoneinfo,tzdb-concatenated`）；`saffron 0.1.0`：non-standard license | 选 `croner + jiff`；排除 `saffron`（许可证）与停更/仅运行时 crate |
| croner 源码核对（crates.io 下载到临时目录，只读研究） | `https://crates.io/api/v1/crates/croner/5.1.2/download`（本地解包 `README.md`、`Cargo.toml`、`examples/simple_demo_jiff.rs`、`examples/timezone_demo.rs`、`src/parser.rs`） | 支持 5/6/7 字段、POSIX/Vixie（0/7=周日，1=周一起）、月份/星期名称、别名、`L`/`#`/`W`、时区（`chrono` 或 `jiff` 后端）、`find_next_occurrence`、`describe` 人类可读描述、`CronParser::builder().seconds(Seconds::Disallowed)` 可限制秒字段；MIT | 采用 `croner`（`jiff` feature）解析/next；限制 5 字段 |
| Mastra Schedules 文档 | `https://mastra.ai/docs/harness/schedules`（HTTP 200）+ 本地浅克隆 `docs/src/content/en/docs/harness/schedules.mdx` | `@mastra/core@1.50.0`：持久化 schedules；cron 5/6/7 段 + `croner` 昵称；`timezone` IANA（缺省本机本地时区）；threadless（每次独立 generate）vs threaded（信号注入 thread，`ifActive: discard`/`ifIdle: wake`）；`prepare/onFinish/onError/onAbort` 钩子；Run now/Pause/Resume/Delete；投递尽力而为（最多 3 次发布尝试，跳过不重放）；墙钟边界跨 DST；晚于 1 分钟或睡眠期间的 fire 跳过；窗口内重叠 fire 跳过 | 采用：本地时区默认、信号注入框架、busy 时跳过、生命周期钩子思想、投递语义说明 |
| Kubernetes CronJob 官方规范 | `https://kubernetes.io/docs/concepts/workloads/controllers/cron-jobs/`（HTTP 200） | `concurrencyPolicy: Allow/Forbid/Replace`、`startingDeadlineSeconds`、错过调度与保留历史限制；默认 UTC 时区（可指定时区） | 采用：默认不重叠（Forbid 语义）、错过槽位有界补跑；不作为实现依赖 |
| GitHub Actions schedule 事件 | `https://docs.github.com/en/actions/reference/events-that-trigger-workflows`（HTTP 200） | `schedule` 使用 POSIX cron（UTC）；高负载时段可能延迟甚至丢弃；最短 5 分钟间隔 | 参考：最小间隔与 UTC/时区显式语义；说明 cron 并非精确实时保证 |
| crontab(5) 手册 | `https://man7.org/linux/man-pages/man5/crontab.5.html`（HTTP 200） | 五字段 `minute hour day-of-month month day-of-week`；本地时间；`0/7` 周日、`1-5` 周一到周五；月/星期名称；`@daily` 等别名；DST 跳变行为 | 采用：字段语义与本地时区概念；不照搬“@reboot/用户 crontab 文件”机制 |
| LangGraph Platform Cron Jobs | `https://docs.langchain.com/langgraph-platform/cron-jobs`（HTTP 200） | `CronClient.create_for_thread`：schedule（UTC，除非指定 IANA timezone）、input/config/context、`end_time`、`enabled`、`multitask_strategy`（reject/interrupt/rollback/enqueue）、webhook | 采用：字段命名与 `timezone/end_time/enabled/multitask` 语义参考；不采用多任务策略实现（本批固定 skip busy） |
| ReAct 论文 | `https://arxiv.org/abs/2210.03629`（HTTP 200） | 推理-行动-观察循环 | 定时提示词等价于 harness 注入的新一轮输入，复用同一 Agent 循环 |
| AI Agents That Matter | `https://arxiv.org/abs/2407.01502`（HTTP 200） | 自主 Agent 成本敏感、需评测与预算控制 | TTL/上限/不重叠/运行历史/预算沿用 `agent.*` 配额 |
| Liu & Layland 1973（速率单调调度） | DOI `10.1145/321738.321743`（经典文献，未抓取全文） | 周期任务可调度性、利用率边界与优先级理论 | 说明本项目不是硬实时系统：采用 best-effort 定时、限制并发与任务数、禁止积压突发补跑 |

## 4. 外部 Agent 框架对比（候选池权重相同，逐项记录）

外部浅克隆位于 `%TEMP%/oc-external-research/`（`--filter=blob:none --no-checkout --depth 1`）。

| 框架/项目 | 版本/提交 | 架构与机制 | 依赖/组件 | 优势 | 代价/风险 | 对 OpenCreative 的适配性 |
|---|---|---|---|---|---|---|
| rig-core（rig 仓库） | `96958b7` | `corpus/base/src/cron_agent.rs`：`CronJobs` 随会话保存；`every/in/5 字段本地 cron`；helper 子代理运行并回传 note；`--catch-up` | Rust + Bevy ECS + `chrono` | 本地时区语义清晰、next 计算简单、有 catch-up 开关 | ECS 运行时与 ADR 禁止 Bevy ECS 冲突；每次新子代理不适合连续对话 | 借鉴调度语义与 catch-up；不复用实现 |
| AgentScope | `77accf0` | `src/agentscope/app/_manager/_scheduler/_scheduler_manager.py`：APScheduler AsyncIOScheduler；Storage 为真相源，单节点持有 timers；reconcile 周期 60s + 变更通知；触发向目标 session 投递 `HintBlock` + 入队 wakeup 由 `WakeupDispatcher` 处理；支持有状态会话复用与每次新会话；`ScheduleCreate/Delete/List/View` 工具；时区名校验 | Python；APScheduler | 调度与 ChatService 解耦（inbox + wakeup），与 team/background 结果投递统一 | 依赖 APScheduler 内存 jobstore + 需要指定单主节点 | **重点参考**：存储为真相源、触发通过 inbox/wakeup（本项目用注入消息 + `TurnRegistry`/`run_injected_turn`）、有状态/无状态目标 |
| Mastra | `4d9a174` | `@mastra/core` Schedules：持久化 CRUD；threadless vs threaded 信号注入；`ifActive discard`/`ifIdle wake`；hooks；Run now/Pause/Resume/Delete；尽力投递最多 3 次、跳过不重放；墙钟/DST/晚 1 分钟跳过/重叠跳过 | TypeScript；croner 昵称 | 生命周期语义与失败投递边界清晰、体验完整 | 运行时不同；调度器需 storage 与 background workers | 借鉴：本地时区默认、信号注入框架、busy 跳过、run 结果边界与历史 |
| LangGraph | `b792412` | SDK `CronClient`：`create_for_thread`（schedule/timezone/end_time/enabled/multitask_strategy/webhook）；服务端实现不在 SDK 克隆中 | Python/JS SDK | 字段设计完整、明确 UTC 默认 + IANA 覆盖 | 平台服务端闭源/许可限制，无法复用 Rust 实现 | 借鉴字段语义（timezone/end_time/enabled/multitask）；不复用实现 |
| PydanticAI | `ee279a4` | `docs/harness/subagents.md` 等未见内置 cron/schedule；仅模型运行/委托与超时/usage 限制 | Python | 无调度子系统 | 不适用 | 已检查排除（本主题） |
| OpenAI Agents SDK | `d588069` | 仅 `examples/agent_patterns/scheduled_wait.py` 应用层等待示例；无内建 cron 调度 | Python | 无调度子系统 | 不适用 | 已检查排除 |
| CrewAI | `7122963` | 树检索无 cron/scheduler 模块 | Python | 无调度子系统 | 不适用 | 已检查排除 |
| AutoGen / Microsoft Agent Framework | `8390985` | 树检索无 cron/scheduler | Python/.NET | 无调度子系统 | 不适用 | 已检查排除 |
| Semantic Kernel | `f63e0ed` | 树检索无 cron/scheduler | .NET/Python | 无调度子系统 | 不适用 | 已检查排除 |
| LlamaIndex | 本地克隆 | 树检索无 cron/scheduler | Python | 无调度子系统 | 不适用 | 已检查排除 |
| Haystack | `2d1a6e0` | 树检索无 cron/scheduler | Python | 无调度子系统 | 不适用 | 已检查排除 |

## 5. 理论基础、论文与标准映射

| 论文/标准/报告 | 作者/机构/年份 | 核心结论 | 落地映射 | 不适用边界 |
|---|---|---|---|---|
| ReAct（arXiv:2210.03629） | Yao et al., 2022 | 推理-行动-观察循环；输入作为观察进入下一步 | 定时任务触发=向目标会话注入带来源标记的用户消息，复用同一 `StateMachineAgentLoop`/工具/上下文/压缩管线 | 不涉及时间调度策略 |
| AI Agents That Matter（arXiv:2407.01502） | Kapoor et al., 2024 | 自主 Agent 成本与评测必须显式约束 | 周期任务 TTL（默认 30 天）、全局任务上限、并发上限、不重叠、失败不立即重试；每次 run 计入会话账单、可查运行历史 | 不提供具体调度算法 |
| 速率单调调度（Liu & Layland, 1973, DOI 10.1145/321738.321743） | Liu & Layland, 1973 | 周期任务的利用率约束与抢占调度理论 | 承认本系统为 best-effort 本地调度：限制 `max_schedules`/`max_concurrent`，不积压补跑，一次只补一个过期槽位 | 硬实时系统假设（确定性期限/最坏执行时间）不成立，不采用其优先级分配算法 |
| crontab(5) POSIX/Vixie 手册（man7.org，2026-12-28 访问） | Linux man-pages | 5 字段 cron、本地时间、0/7=周日、1=周一、名称/别名、DST 语义 | 工具参数与 `croner` 语义统一为 5 字段 POSIX/Vixie + IANA 时区 | 不引入系统 crontab 文件/系统守护 |
| Kubernetes CronJob 规范（2026-12-28 访问） | CNCF | `concurrencyPolicy` Forbid/Allow/Replace、`startingDeadlineSeconds`、错过调度与历史限制 | 固定 fordbidden 语义（§7 忙碌跳过）、错过槽位有界补跑、历史限制思路 | 容器编排对象与 Kubernetes API 不适用 |
| GitHub Actions schedule 事件（2026-12-28 访问） | GitHub | cron 使用 UTC；高负载可延迟/丢弃；最短 5 分钟间隔 | 明确调度是尽力而为、非精确实时；返回真实 next run；最小有效间隔与限制 | 云 Runner 语义不适用 |
| Mastra Schedules 文档（`@mastra/core@1.50.0`） | Mastra | 本地时区默认、threaded 信号注入、`ifActive discard`、尽力投递、跨 DST 墙钟边界 | 本地时区默认 + IANA 覆盖、注入消息框架、busy 跳过、DST 依赖 `croner+jiff`、投递语义文档化 | JS 运行时与 storage 实现不适用 |

## 6. 候选开源组件成熟度矩阵

| 候选 | 版本 | 许可证 | stars/下载量/生产采用 | 最近 release/commit | 维护与安全 | 功能/协议覆盖 | 测试/文档 | 适配性 | 结论 |
|---|---|---|---|---|---|---|---|---|---|
| `croner` | `5.1.2` | MIT | 17,834,553 总下载 / 8,590,452 近期下载（crates.io 2026-12-28）；croner 多语言家族（JS/Python/.NET/C++） | 2026-12-23（活跃） | 活跃维护；Rust 1.85+，支持 `no_std`；无已知安全公告检索异常 | 5/6/7 字段、POSIX/Vixie 星期语义、名称/别名、`L/#/W`、UTC/时区（`chrono`/`jiff` 后端）、`find_next_occurrence`、`describe` 人类可读 | 完整示例/测试（jiff/chrono/DST 测试） | **高**：零自研解析/时区边界；`jiff` 后端无需额外时区库 | **采用**（`default-features=false, features=["std","jiff","serde"]`） |
| `jiff` | `1.1.1` | Unlicense OR MIT | 407,427,757 总下载 / 201,750,706 近期下载；BurntSushi 维护，Rust 生态广泛采用 | 2026-12-09（活跃） | 活跃；默认含系统时区（`tz-system`）与打包 tzdb | 民用时间、IANA 时区库、系统本地时区、时间戳/带时区时间转换、DST 处理 | 官方完整文档与测试 | **高**：`Cargo.lock` 已含 `jiff 1.1.1`（已是传递依赖），无需新版本下载 | **采用**（作为直接依赖固定 `=1.1.1`，供 croner jiff 后端与本地时区解析） |
| `cron` | `0.17.0` | MIT OR Apache-2.0 | 37,267,146 总下载 / 12,592,086 近期下载（下载量最高） | 2026-06-18 | 活跃但时区需调用方自备 `chrono-tz` | 5/6/7 字段（秒/年）、`@` 别名、`L/#` 部分支持；`Schedule::after(Utc)`；无内建时区感知 | 文档较多；时区/本地时间需额外组合 | 中：需额外 `chrono`/`chrono-tz`/本地时区识别，组合 3-4 个 crate | 备选（不选） |
| `tokio-cron-scheduler` | `0.15.1` | MIT/Apache-2.0 | 8,336,946 总下载 / 1,931,946 近期下载 | 2025-10-28（较久未发版） | 维护放缓；带自建调度循环与内存/Postgres 存储 | 完整调度器（job store、cron/interval、时区、pause/resume）但 cron 语法以 6/7 字段为主，5 字段需转换；job 持久化不贴合本项目 SQLite 事务 CAS/DDD 模型 | 较完整 | 中：嵌入后与 `TurnRegistry`/`Clock`/配置/测试冲突，需绕开其存储与循环 | 仅参考（Goose 使用），不采用 |
| `cron-schedule` | `0.3.1` | MIT | 42,240 总下载 / 1,661 近期下载 | 2023-09 停更 | 长期未更新 | 5/6/7 字段解析/next | 较少 | 低 | 排除（停更） |
| `saffron` | `0.1.0` | non-standard | 2,661,456 总下载（历史） | 2021-02 停更 | 停更、许可证非标准 | 简单 cron 解析 | 少 | 低 | 排除（许可证/停更） |
| 自研解析器/时区 | — | — | — | — | — | 易在 DST/星期语义/字段边界出错 | 需大量测试 | 低 | **禁止**（违反 §10 复用规则，且 `croner` 已生产验证） |

> 决策：仅新增 `croner = "=5.1.2"`（MIT）与直接依赖 `jiff = "=1.1.1"`（已在 `Cargo.lock`，Unlicense/MIT）；不新增 `chrono-tz`/`iana-time-zone`/`tokio-cron-scheduler`。

## 7. 方案对比与推荐

### 7.1 备选方案

1. **方案 A（推荐）：SQLite 持久化定时提示词调度（会话绑定）**
   - 领域：`harness/cron/{mod,types,settings,error,calculator,message,runtime,ports,scheduler,worker}.rs` + `scheduler/execution.rs`；`CronSettings`（6 条配置）；`CronSchedule`/`CronRun`/`CronStatus`/`CronRunStatus`/`CronOutcome`/`CronError`。
   - 存储：`cron_schedules` + `cron_runs` 两表（SeaORM 实体/Mapper/`CronRepository` 端口/仓储实现/baseline `cron.rs`）；`Repositories.cron`。
   - 触发：目标会话绑定；到期 claim（CAS）→ 向目标会话写入 `<scheduled-task>` 框架的 `MessageRole::User` 注入消息（前缀声明 harness 注入、不是用户实时输入）→ `TurnRegistry::try_start` + `StateMachineAgentLoop::run_injected_turn`；失败/取消/busy/过期/中断恢复均有明确状态与运行历史。
   - 时间计算：`croner` + `jiff`；5 字段 POSIX/Vixie；`timezone` 可选 IANA（缺省解析系统本地 IANA 时区，不可判定时回退 `UTC`）；DST 由库处理；搜索上限（`croner` 内置/8 年参照 Rig）。
   - 语义：`recurring` 默认 true；`recurring=false` 一次性，触发后 `done`；周期任务默认 TTL 30 天（`expires_at_ms`）；**停机恢复最多补跑一次**（`late` 标记）后跳到未来槽位；**忙碌会话跳过并记录 `skipped_busy`**；同调度不重叠（claim + 顺序 tick）；失败不立即重试；`catch_up=false` 时过期槽位直接跳过。
   - 工具：`cron_create`（`cron`/`prompt`/`recurring?`/`timezone?`/`name?`，Medium→Ask）、`cron_list`（Low→Allow）、`cron_delete`（`id`，Low→Allow、mutating 能力）。
   - Worker：`run_cron_worker(scheduler, poll_interval_ms, shutdown)` 由 CLI `serve` 启动；启动时 `recover_interrupted()` 把遗留 `running` run 标为 `interrupted`；循环 `tick`，休眠 `min(poll_interval_ms, next_due - now)`，有剩余到期任务时立即再次 tick；关闭信号退出。
   - 配置（6 条）：`cron.enabled`（默认 true）、`cron.max_schedules`（默认 50，1..=200，活跃任务全局上限）、`cron.max_concurrent`（默认 2，1..=8）、`cron.max_age_days`（默认 30，0..=3650，0=不过期）、`cron.poll_interval_ms`（默认 15000，1000..=300000，最大休眠与外部 DB 变更检测）、`cron.catch_up`（默认 true）。
   - 协议：`oc-protocol::tools` 新增 `CRON_CREATE`/`CRON_LIST`/`CRON_DELETE` 常量（不改变 JSON Schema，`PROTOCOL_VERSION` 保持 `2026-12-28.1`）；RPC/UI 端点延后到客户端阶段。
2. **方案 B：内存态会话级 cron（Claude Code session-only 形态）**
   - 只在进程内存保存，重启即丢；实现小但违背“本地 Agent 持久化、可信赖”定位，无法跨重启、无法审计历史；**不推荐**。
3. **方案 C：完整自动化平台（OpenCode/Cline/Mastra 形态）**
   - 增加多触发源（cron/interval/at/event/MCP 事件）、多动作（prompt 到 session/subagent/新会话 + shell/code）、pause/resume/update/runNow 完整 CRUD、RPC/UI、跨进程 SQLite 租约、运行报告与投递重试、无人值守策略（Cline manual/auto_start/unattended）。范围约 2-3 倍，适合 A 稳定后演进；本批不混做。
4. **方案 D：仅 shell 命令托管（类系统 crontab）**
   - 不触发 Agent turn，偏离 Harness 定位；且命令执行已由 `run_command` + `background_*` + 沙箱覆盖；**不推荐**。

### 7.2 推荐方案

- **推荐：方案 A**。
- 理由：覆盖 Claude Code（CronCreate/List/Delete 语义）、OpenCode/Cline/DeepSeek（SQLite 持久化、补跑/跳过/过期语义）、Mastra（本地时区、注入框架、busy 跳过）共同验证的核心能力；直接复用 s06 的 `run_injected_turn` 与 `TurnRegistry`；零自研解析器；范围可控、可完整验收。
- 默认选择/配置：见 §7.1 配置 6 条；默认 `recurring=true`、`catch_up=true`、TTL 30 天、忙碌跳过、`subagent` 深度限制不适用于 cron（cron 由用户显式创建，仍走统一策略/审批/沙箱）。
- 放弃其他方案的原因：B 不持久化；C 范围过大且依赖 UI/RPC/多触发设计；D 非 Agent 调度。
- 自研边界：仅领域编排（调度状态机、claim/完成事务、消息注入框架、工具适配、worker 循环）；cron 解析/时区/next 计算用 `croner+jiff`；存储用 SeaORM/SQLite；循环用 `StateMachineAgentLoop`；不重写任何通用基础设施。

## 8. 用户确认

- 确认方式：对话选项确认（沿用“先产出调研方案文档，审核后再编码”的流程）。
- 确认结果：**用户回复“按推荐方案实施”，选择方案 A**（2026-12-28）；实施交付见 §10.1。
- 当时提供的选项：
  - **A（推荐）**：按 §7.2 实施持久化 Session 绑定定时提示词调度（2 表 + `croner+jiff` + 3 工具 + worker + 6 配置 + 运行历史 + 补跑/忙碌/过期语义）。
  - **B**：先做最小内存版（不持久化，重启丢失）。
  - **C**：一次做到完整自动化平台（多触发源 + 多动作 + pause/resume/runNow/update + RPC/UI + 租约 + 无人值守策略）。
  - **其他**：调整范围（例如去掉 TTL、改默认时区为 UTC、增加 `cron_run`/`cron_pause` 工具等）。
- 选项工具记录：已尝试调用选项式 ask-user-question（`request_user_input`），返回 `request_user_input is unavailable in Default mode`；按规范记录原因，改为在文档与对话中列文字选项等待用户确认后再编码。
- 关联 ADR/RFC：已新增 `docs/adr/0006-cron-scheduler.md`（持久化定时任务模型、注入/补跑/忙碌/过期语义、worker 生命周期与依赖引入）。

## 9. 实现边界、风险与不采纳项

- 目标/非目标：
  - 目标：SQLite 持久化调度定义与运行历史；5 字段 cron + IANA/本地时区；`recurring` 一次性/周期；TTL 自动过期；补跑/跳过语义；会话隔离；`cron_create`/`cron_list`/`cron_delete` 工具与默认策略；`cron.enabled` 门控；`run_cron_worker` 接入 CLI；启动恢复 `interrupted`；配置 6 条进入配置中心；完整单测与集成测试。
  - 非目标（本批）：RPC/UI 管理端点、pause/resume/runNow/update 工具、shell/代码动作、事件触发、跨进程租约/多实例、cron 与 subagent/background 任务的相互联动（调度运行本身可调用全部现有工具）、审批镜像/无人值守自动审批、时区/DST 之外的日历规则（RRULE）。
- 端口/适配器与模块边界：
  - `harness/cron/{mod,types,settings,error,calculator,message,runtime,ports,scheduler,worker}.rs` + `scheduler/execution.rs`；`harness/tools/cron/{mod,format,create,list,delete}.rs`（每个工具独立文件，工具以 `Weak` 持有调度器避免引用环）；
  - `domain/repositories.rs` 新增 `CronRepository` 端口与 `Repositories.cron`；实体 `cron_schedule.rs`/`cron_run.rs`；Mapper `mappers/cron.rs`；仓储 `repositories/cron.rs`；baseline `migrations/baseline/cron.rs`；种子 `seeds/cron.rs`；
  - `state_machine`/`driver` 不改内部结构（worker 用 `StateMachineAgentLoop::new` + `run_injected_turn` + `TurnRegistry`）；`Harness` 持有 `pub cron: Arc<dyn CronScheduler>` 并在 `Harness::new` 装配 `DefaultCronScheduler`；`CoreService` 暴露启动 worker 所需句柄；CLI `run_server` 在 `cron.enabled` 时启动 `run_cron_worker` 并与 `shutdown` 同生命周期。
- 失败/取消/恢复/并发/安全风险：
  1. 单活约束：`TurnRegistry::try_start` 失败（目标会话有活动 turn）→ `skipped_busy`，不注入消息、不排队；同一调度不重叠（tick 等待本轮完成后再进入下一次）。
  2. 崩溃/重启：claim 事务先推进 `next_run_at` 并写入 `running` run；进程崩溃后重启时 `recover_interrupted()` 将 `running` 标记 `interrupted`；调度不会重放该槽位（at-most-once，符合 OpenCode/Cline/Cline DeepSeek 语义）；不会重复触发。
  3. 停机补跑：`next_run_at_ms` 持久化；恢复后 `tick` 看到过期槽位，`catch_up=true` 补跑一次（`late=true`）后跳到当前时间之后的下一槽位，不补 backlog；`catch_up=false` 直接跳到下一槽位并写入 `skipped_missed` 运行记录（`CronRunStatus::SkippedMissed`）与调度 `last_outcome=skipped_missed`；`expires_at_ms < now` 时跳过并 `done`（不跑过期槽位）。
  4. 过期：周期任务 `expires_at_ms = created_at_ms + max_age_days*86400000`（`max_age_days=0` 为 None）；到期前最后一次合法槽位照常执行，执行后 next > expires 则标记 `done`；到期后未执行的槽位跳过并 `done`。
  5. 审批/沙箱：调度触发的 turn 与其他 turn 走同一 `PolicyEvaluator`/`ApprovalGateway`/`ExecutionEnvironment`；无人值守时需审批的工具会等待客户端响应直到 TTL 过期并被拒绝（fail-closed）；不允许 cron 绕过审批；后续可增加 Cline 式 `unattended` 策略（需 ADR）。
  6. 成本：每次触发是一次完整 turn（模型调用/工具/账单记入目标会话）；受 `agent.*` 预算、TTL、`max_schedules`、`max_concurrent` 约束；运行历史便于审计；模型调用账户聚合沿用现有 `model_calls`。
  7. 时间/时区：使用 `croner + jiff` 处理 IANA/DST；`timezone` 非法拒绝创建；默认解析系统本地 IANA 时区（无法解析时明确回退 `UTC` 并在创建结果中返回实际时区）；调度不保证精确到秒（worker 最大休眠 `poll_interval_ms`，并发运行时后到槽位以补跑/跳过策略处理）。
  8. 安全：`cron_create` 默认需审批（Medium）；`cron_list`/`cron_delete` 仅操作当前会话的调度（按 `session_id` 过滤，防跨会话越权）；提示词上限（32KiB）与标题/名称上限（120 字符）避免超大载荷；不记录密钥。
  9. 数据一致性：claim（CAS 更新 schedule + 插入 run）与 finish（更新 run + schedule 统计）在 Repository 事务内；删除 schedule 级联删除 runs；`max_schedules` 在创建事务内校验；无需补偿事件（只追加）。
- 不采纳项：内存态（B）；多触发/多动作平台（C，留待后续）；自研 cron 解析/时区；`tokio-cron-scheduler`（与 SQLite CAS/单活 turn 模型不匹配）；每任务随机抖动（Claude Code 为云端负载；本地单用户不加，保持确定性）；默认队列 busy 策略（Mastra/MiniMax 的 queue/steer 留后续）。

## 10. 验收与回归计划

- 验收标准：
  1. 解析/时间：5 字段合法/非法校验；`0 9 * * 1-5` 在指定时区下个触发为下一个工作日 9 点；`0/7` 周日语义；一次性任务 next 正确；非法时区/非法表达式/超出搜索范围报可读错误；`describe` 人类可读描述可用；DST 切换日偏移已由白盒测试覆盖（America/New_York 2026-03-08）。
  2. 仓储/DDD：`cron_schedules`/`cron_runs` baseline、实体、Mapper、`CronRepository` 契约测试（创建/查询/列表按会话隔离/删除级联/活跃计数/到期列表/claim CAS 仅成功一次/finish 更新统计/过期标记/中断恢复）；旧多版本 DB 拒绝语义沿用现有迁移测试。
  3. 触发执行：手动时钟推进到 due → `tick` 运行一次：`cron_runs` 记录 `scheduled_for_ms`/`late`/`succeeded` + `turn_id`/`run_id`；目标会话出现 `<scheduled-task>` 注入消息（`MessageRole::User`，前缀声明非用户实时输入）与助手回复；schedule `next_run_at_ms` 前进、`run_count`/`last_outcome` 更新；相同槽位再次 tick 不重复执行。
  4. 一次性/TTL：`recurring=false` 触发后 `status=done` 不再触发；`max_age_days` 生效：到期前最后槽位可跑，之后 `done`；过期后槽位跳过并 `done`；`max_age_days=0` 永不过期。
  5. 补跑/忙碌：`catch_up=true` 停机后首次 tick 只补跑一次（`late=true`）后跳到未来；`catch_up=false` 跳过过期槽位；目标会话持有 `TurnGuard` 时触发 → `skipped_busy`、不注入消息、next 前进；`max_concurrent` 限制每次 tick 并发执行数量。
  6. 工具与装配：`Harness::new` 在 `cron.enabled=true` 注册 `cron_create`/`cron_list`/`cron_delete`，禁用时不注册也不启动 worker；默认策略 `cron_create` Ask、`cron_list`/`cron_delete` Allow；工具校验参数（空 prompt、非法 cron、非法时区、`name` 超长、会话上下文缺失）；跨会话 list/delete 不可见；`cron_delete` 后不再触发。
  7. 限制与恢复：活跃任务达到 `max_schedules` 拒绝创建；`recover_interrupted()` 将残留 `running` run 标记 `interrupted`；`run_cron_worker` 对 `shutdown` 信号退出且不遗留任务。
  8. 配置与文档：6 条 `cron.*` 配置种子进入 baseline 并由 `RuntimeConfig` 解析进 `HarnessSettings.cron`（总数 97）；研究记录、ADR-0006、设计文档（05/12/14/README）与实证清单同步；`cargo xtask schema --check` 通过（无 schema 变更）。
- 测试层级与失败路径：白盒 `src/testing/cron.rs`（cron 表达式/时区/next/DST 纯函数、settings 校验、消息格式化、状态枚举）；集成 `tests/cron_persistence.rs`（仓储事务/CAS/配额/级联/过期/恢复）+ `tests/cron_scheduler.rs`（执行/补跑/忙碌/一次性/TTL/并发/失败）+ `tests/cron_tools.rs`（装配/参数校验/会话隔离/默认策略）+ `tests/cron_worker.rs`（worker 生命周期/中断恢复）+ `tests/common/cron_support.rs` 复用 `ManualClock`/`MockProvider`/`setup_session`。
- 可观测与回滚：`cron_runs` 表 + `cron_list` 可查每次运行结果/错误/耗时；`tracing` 记录 tick 配额/失败摘要（不含 prompt 原文）；回滚时删除新增模块/表/工具与配置种子（开发期破坏性重建 baseline，无旧库兼容）。

### 10.1 实施验收结果（2026-12-28）

- 代码落地：`harness/cron/` 调度器（`DefaultCronScheduler`、`CronRuntime`、`CronScheduler` 端口、`croner 5.1.2` + `jiff 1.1.1` 时间计算、`run_cron_worker`）；`cron_schedules`/`cron_runs` baseline + 实体/Mapper/`CronRepository`/SQLite 仓储；`cron_create`/`cron_list`/`cron_delete` 工具与默认策略；`Harness.cron` 装配、`CoreService::cron_scheduler()` 与 CLI `serve` worker 生命周期；6 条 `cron.*` 配置种子（配置总数 97）。
- 验收测试：`cargo test -p oc-core --offline --test cron_persistence --test cron_scheduler --test cron_tools --test cron_worker` 全部通过（2 + 7 + 4 + 2）；白盒 `cron::` 测试全部通过（7 个，含 DST）；`runtime_config` 测试验证 6 条配置默认值与覆盖解析。
- 门禁：`cargo fmt --all`、`cargo clippy --workspace --all-targets --offline -- -D warnings`、`cargo test --workspace --offline`、`cargo xtask schema --check`、`cargo xtask check`、`cargo doc --workspace --no-deps` 均已执行（全量结果见交付记录）。
- 交付边界：不含 RPC/UI、pause/resume/runNow/update、shell/代码动作、事件触发、多进程租约与无人值守审批策略；这些留待后续演进。
