# ADR-0012：后台任务 SQLite 持久化与完成自动回灌

- 状态：已接受（2026-12-29）
- 日期：2026-12-29
- 决策者：OpenCreative 团队 + 用户选项确认（方案 A，2026-12-29；选项工具在 Default 模式不可用，已按规范记录并采用推荐方案）
- 取代：无（补全 s13 后台任务，扩展 `BackgroundTaskManager` 端口）

## 背景

s13 首批实现了 `BackgroundTaskManager` 端口与内存管理器：经 `ExecutionEnvironment::spawn_streaming` 启动子进程、有界环形输出与偏移增量读取、`wait_output` 有限等待、进程树终止与 4 个工具（`background_start/list/output/kill`）。`docs/research/20261228-background-tasks.md` 方案 C 明确把“任务落 SQLite、完成自动唤醒、跨进程守护”延后。当前缺口：任务与输出仅在内存，Core 重启后全部丢失，无法审计或读取历史；任务完成不会通知模型，模型必须轮询；s20 综合 Agent 流程要求后台任务完成后把 `<task_notification>` 注入 messages。调研见 `docs/research/20261229-background-task-delivery.md`：Crush `job_report.go` 在任务完成后向会话报告（折叠到进行中 turn 或开启新 turn），DeepSeek `tool-jobs` 提供 `completionDelivery=wakeup|quiet` 与忙碌注入/空闲唤醒，Mastra 要求持久化 storage 并在完成后启动 follow-up turn，OpenCode 使用 SQLite `job` 表持久化状态/输出并以 `<background-result>` 回灌，AgentScope 通过 MessageBus 唤醒，rig 把 `JobRecord` 随会话保存并以 `Lost` 标识重启丢失任务、`notify_idle` 控制空闲唤醒；Claude Code 提示词要求后台命令退出后重新唤起且不得轮询输出文件。理论依据为 ReAct 观察回灌、SWE-agent ACI、AI Agents That Matter、Little's Law、Sagas 与事务性 Outbox。本项目复用现有 SQLite/SeaORM 2、DDD 仓储、`TurnRegistry`、`StateMachineAgentLoop::run_injected_turn` 与消息仓储，不新增依赖。

## 备选方案

| 方案 | 内容 | 代价 | 结论 |
|---|---|---|---|
| A（推荐） | SQLite `background_tasks` 持久化（元数据 + 终态输出快照 + 启动恢复 `interrupted`）+ 完成 `<background-task-result>` 自动注入与空闲唤醒 + `tools.background_auto_deliver` 配置 | `list`/`output` 变异步端口、管理器重命名、测试接入 SQLite | **采用** |
| B | 仅进程内完成自动回灌，不落 SQLite | 重启历史/输出丢失，持久化缺口仍在 | 不采用 |
| C | A + 持久通知 outbox 跨重启补投 + 子进程 pid/句柄重附着与存活恢复 | 跨平台进程管理、权限与恢复语义复杂，需独立 ADR 与平台测试 | 不采用（留后续） |

## 决策

### 1. 领域模型与端口

1. `BackgroundStatus` 新增 `Interrupted`（`"interrupted"`，终态）：表示上次进程退出时仍处于 `running`、且本进程无法重新附着的任务。
2. 新增数据结构：`BackgroundTaskRecord { snapshot: BackgroundTaskSnapshot, output: Option<Vec<u8>> }`（终态时保存环形缓冲的原始尾部字节）、`BackgroundTaskFinish`（终态写回参数：id/status/exit_code/finished_at_ms/total_bytes/output_truncated/output）与 `BackgroundCompletion { snapshot, output: String }`（投递载荷，输出为 UTF-8 宽松解码的尾部文本）。
3. `BackgroundTaskManager` 端口调整：
   - `list(session_id)` 与 `output(id, offset)` 改为返回 `BackgroundFuture`（先查 live 内存，未命中回退 SQLite 记录）；
   - `wait_output` 对非 live 的持久化任务立即返回终态快照与持久化输出；
   - 新增 `recover_interrupted() -> BackgroundFuture<Result<u64, BackgroundError>>`；
   - `start`/`kill` 语义保持。
4. 新增 `BackgroundCompletionSink` 端口：`fn on_completed(&self, completion: BackgroundCompletion) -> BackgroundFuture<'_, ()>`；管理器持有 `Option<Arc<dyn BackgroundCompletionSink>>`，在终态持久化后调用（`settings.auto_deliver=false` 时不调用）。
5. `BackgroundSettings` 增加 `auto_deliver: bool`（默认 true）；`BackgroundError` 增加 `Store(String)` 表示持久化失败；将 `InMemoryBackgroundTaskManager` 重命名为 `DefaultBackgroundTaskManager`（不保留旧名）。

### 2. 持久化与 DDD

1. 单一 baseline 新增 `background_tasks` 表：`id`（TEXT PK）、`session_id`（TEXT NOT NULL，FK→`sessions.id` ON DELETE CASCADE）、`command`（TEXT NOT NULL）、`status`（TEXT NOT NULL：`running|succeeded|failed|killed|interrupted`）、`exit_code`（INTEGER NULL）、`started_at_ms`（BIGINT NOT NULL）、`finished_at_ms`（BIGINT NULL）、`total_bytes`（BIGINT NOT NULL）、`output_truncated`（BOOLEAN NOT NULL）、`output`（BLOB NULL，终态尾部原始字节）；索引 `idx_background_tasks_session_started(session_id, started_at_ms)` 与 `idx_background_tasks_status(status)`。
2. 新增实体 `entities/background_task.rs`、Mapper `mappers/background.rs`、`baseline/background.rs`、`domain/repositories/background.rs`（`insert_running`/`finish`/`get`/`list_by_session`/`mark_running_interrupted`）与 `SqliteBackgroundTaskRepository`，装配到 `Repositories.background_tasks`。
3. `start` 在进程启动后写入 `running` 行（失败则终止进程并返回 `BackgroundError::Store`）；监视任务在排空输出后读取环形缓冲快照字节，写入终态记录（`output`/`total_bytes`/`output_truncated`/`exit_code`/`finished_at_ms`）；DB 写失败记录告警但不阻塞内存终态与完成投递。
4. `recover_interrupted(now_ms)` 在单一事务中把 `status='running'` 批量更新为 `interrupted` 并写 `finished_at_ms=now_ms`，返回受影响行数；不伪造退出码/输出。
5. `OutputBuffer` 增加 `snapshot_bytes()`；持久化输出读取复用同一“绝对偏移 + UTF-8 字符边界 + `lost_prefix`”算法（`read_snapshot(total_bytes, bytes, offset)`）。

### 3. 完成自动回灌与唤醒

1. 新增 `harness/background/notification.rs`：`BackgroundRuntime { repositories, provider, tools, policy, approvals, turns, settings }` + `DefaultBackgroundCompletionSink` 实现 `BackgroundCompletionSink`；管理器实现按职责拆分为 `harness/background/manager/{mod,entry,monitor,process,service}.rs`。
2. 通知格式：前缀声明 `[harness] 后台任务已结束…不是用户输入；不要复述 <background-task-result> 标签…`，XML 标签属性含 `id`、`session_id`、`status`、`exit_code`、`output_truncated`，正文包含命令、状态/退出码与尾部输出（按 `harness.max_tool_output_chars` 字符截断并附加截断标记）；属性值转义引号/换行。
3. 投递语义（与子代理完成通知一致）：以 `MessageRole::User` 追加 `MessageDraft::text` 到所属会话 messages；随后 `TurnRegistry::try_start(session_id)`：若会话空闲则构建 `StateMachineAgentLoop` 调用 `run_injected_turn(session_id, cancel_rx)` 自动处理通知并释放守卫；若 `ActiveTurnExists`（忙碌）仅保留消息，由当前 turn 下一次模型步读取；会话不存在/写入失败/唤醒失败仅告警，不影响已持久化的任务记录。
4. 监视任务在持久化与投递完成后退出；不跨 `.await` 持有 `std::sync::Mutex`。

### 4. 装配与工具

1. `Harness` 增加 `background: Arc<dyn BackgroundTaskManager>` 字段；`assemble_tools` 先创建 `InMemoryToolRegistry`，再以共享注册表克隆（用于注入 turn 的工具集）构造 `DefaultBackgroundTaskManager` 与默认 sink，随后调用 `InMemoryToolRegistry::register_builtin_tools(BuiltinToolDeps { background: Some(manager), .. })` 注册内置工具；Cron/Team/Worktree 工具沿用现有顺序。
2. `CoreService::recover_background_tasks()` 调用管理器 `recover_interrupted`；CLI `serve` 启动时调用并在中断任务数 > 0 时输出诊断（与 Cron `recover_interrupted` 相同生命周期位置）。
3. 工具调整：`background_list` 等待异步 `list`（包含历史与 `interrupted` 任务）；`background_output` 等待异步 `output`/`wait_output`（可读取重启后终态输出）；`background_start`/`background_kill` 保持不变；输出文本头格式与工具总数（47）不变。

### 5. 配置与边界

1. 新增配置 `tools.background_auto_deliver`（boolean，默认 true）：控制任务完成后是否自动注入 `<background-task-result>` 并唤醒空闲会话；配置总数 110 → 111；进入 `seeds/tools.rs`、`BackgroundSettings` 与 `RuntimeConfig`。
2. 不改变对外协议 DTO/schema，`PROTOCOL_VERSION` 保持 `2026-12-28.1`。
3. 非目标：跨重启进程重附着/存活恢复、持久 outbox 跨重启补投通知、运行中输出周期刷写、独立日志文件、后台 PTY、多任务批量等待、后台任务与 Cron/Team 的统一注册表。

## 测试与验收

- 白盒 `src/testing/background.rs`：`Interrupted` 状态字符串、输出快照字节/持久化偏移读取、通知格式（属性转义、截断、不可信前缀）。
- 持久化 `tests/background_persistence.rs`：insert running / finish / get / list / recover_interrupted、BLOB 往返、未知会话外键拒绝、截断输出偏移、重启后 list/output/wait_output、`tools.background_auto_deliver` 默认与覆盖解析。
- 投递 `tests/background_delivery.rs`：真实 Harness 自动注入 + 唤醒、忙碌会话仅注入、`auto_deliver=false`、failed/killed 通知。
- 回归 `tests/background.rs`：既有 live 子进程生命周期/并发/四工具按异步端口与 SQLite 夹具更新；MCP/其余全量回归。

## 后果与风险

- 任务记录与终态输出不再随进程退出丢失；重启后遗留 `running` 任务明确标为 `interrupted`，模型/用户可通过 `background_list`/`background_output` 审计，而不会被伪造成完成或被错误唤醒。
- 完成通知会额外触发一次模型 turn（空闲会话）并消耗 token；可通过 `tools.background_auto_deliver=false` 关闭，或模型改用轮询/等待工具；与子代理通知共享同一单活 turn 守卫，不会并发破坏会话。
- 运行中任务崩溃时未落盘的输出会丢失（仅终态快照持久化）；跨重启通知补投与进程重附着留待后续 ADR。
- 后台输出/命令视为不可信数据并受截断约束，但不能替代沙箱/权限模型；后台进程仍必须经 `ExecutionEnvironment` 启动。
