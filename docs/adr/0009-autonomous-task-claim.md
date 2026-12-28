# ADR-0009：自治任务认领（owner、revision CAS 与 teammate 空闲自动认领）

- 状态：提议（待用户验收）
- 日期：2026-12-28
- 决策者：OpenCreative 团队 + 用户选项确认（方案 A，2026-12-28；选项工具在 Default 模式不可用，已按规范记录并采用推荐方案）
- 取代：无（扩展 s12 任务系统与 s15/s16 Agent Teams）

## 背景

s12 的会话任务板支持依赖与状态流转，s15 让 teammate 共享 lead 任务板，s16 提供消息/协议握手，但任务没有 owner/revision/CAS，队友只能等待 lead 分配，无法自主认领任务；并发更新可能覆盖；worker 退出可能遗留 in_progress 任务。Harness 清单 s17（Autonomous Agents：Check the Board, Claim the Task）要求队友空闲时自行查看任务板、认领可执行任务、完成后继续找活。调研见 `docs/research/20261228-autonomous-task-claim.md`：Claude Code/OpenClaude 以 `owner`+`blockedBy`+self-claim 与 `owner_busy` 约束实现自治认领，DeepSeek Harness 使用 `revision` CAS 与 `claim/release/complete/reopen`，Cline 使用 SQL `WHERE revision=?`，AgentScope 提供 Task 模型但为 leader 指派；理论依据为 Contract Net、Blackboard 架构与乐观并发控制（OCC）。本项目复用现有 SQLite/SeaORM、`TaskRepository`、`BoardScopedTaskRepository`、Tokio 与 teammate worker，不引入新依赖、不新增表。

## 备选方案

| 方案 | 内容 | 代价 | 结论 |
|---|---|---|---|
| A（推荐） | SQLite 事务 CAS + owner/revision + teammate 空闲自动认领 + `task_claim` 工具 | 空闲轮询存在 `idle_poll_ms` 发现延迟 | **采用** |
| B | 仅工具驱动认领（owner/revision/CAS），无空闲自动认领 | 无法满足 s17 自主认领 | 不采用 |
| C | 方案 A + 任务租约/心跳过期抢占 | 租约配置、续约与迟到副作用复杂度高 | 不采用（留后续） |

## 决策

### 1. 领域模型与仓储端口

1. `TaskItem` 增加 `owner: Option<TaskOwner>` 与 `revision: u64`（创建为 1，每次状态/owner 变更 +1）；`TaskOwner { session_id, name }` 以 `session_id` 判权、`label()` 优先展示名称。
2. 新增纯规则模块 `harness/tasks/rules.rs`：`missing_dependencies`、`is_claimable`、`busy_task`、`check_claim`（产生 `ClaimRejection`）与 `plan_transition`（产生 `TransitionRejection`/`TaskTransition`），不访问 IO。
3. `TaskRepository` 端口调整：
   - `claim(TaskClaimRequest)` → `TaskClaimOutcome`：`task_id = Some` 指定认领（可带 `expected_revision` CAS）；`None` 扫描任务板认领第一个 `pending`、无 owner、依赖全部完成的任务（按 `created_at_ms`/`rowid` 顺序）；
   - `update_status(TaskUpdateRequest)` → `TaskStatusOutcome`：强制 `expected_revision` CAS，校验 owner/lead 权限、状态机与依赖；
   - `release_owned_by(board_session_id, owner_session_id)`：释放 owner 名下全部 `in_progress` 任务。
4. 认领/流转语义：
   - 仅 `pending` 且无 owner（或 owner 为本人）可认领；认领设置 `in_progress`、owner、`revision+1`；
   - 同一 owner 同时只能持有一个未完成任务（`OwnerBusy`，与 OpenClaude `checkAgentBusy` 对齐）；
   - 依赖未完成返回 `Blocked { missing }`；他人所有返回 `AlreadyOwned`；`expected_revision` 不匹配返回 `RevisionConflict`；
   - `task_update`：`pending→in_progress` 等价声明式认领（未拥有时自动绑定 actor，同样检查阻塞/单活跃任务）；`in_progress→completed`、`in_progress→pending`、`completed→pending` 仅 owner 或 team lead（`actor.session_id == board_session_id`）；`pending→completed`、`completed→in_progress` 为非法流转；完成保留 owner 供审计；释放/重开清空 owner 并回 `pending`。

### 2. 持久化与 DDD

1. 单一 baseline `tasks` 表新增 `owner_session_id`（可空）、`owner_name`（可空）、`revision`（非空）与索引 `idx_tasks_session_status_created(session_id, status, created_at_ms)`；同步实体与 Mapper。
2. `SqliteTaskRepository` 拆为 `repositories/task/{mod,claim,update}.rs`：所有认领/流转在单一 SQLite 事务内读取任务板、执行纯规则检查，并用 `update_many(...).filter(Revision.eq(expected))` 条件更新；`rows_affected != 1` 时重读返回 `RevisionConflict`，绝不静默覆盖。
3. `BoardScopedTaskRepository` 持有 `board_session_id` 与 `TaskOwner` actor：teammate 的 `task_create/get/update/list/claim` 全部映射到 lead 会话任务板，并将认领/流转 actor 固定为当前 teammate（`session_id + name`），避免伪造 owner 或越权操作团队成员任务。

### 3. 工具与策略

1. 新增 `task_claim`（`id?`、`expected_revision?`）：指定 `id` 时必须提供 `expected_revision`；省略 `id` 自动领取下一个可执行任务，无可用任务返回成功说明；被阻塞/已被认领/忙碌/冲突返回明确错误。默认策略 `Allow`（归入 `TASK_TOOLS`），与 `task_*` 同一 `TaskRepository` 端口注册进 `InMemoryToolRegistry`。
2. `task_update` 参数改为 `id` + `status` + 必填 `expected_revision`；按 `TaskStatusOutcome` 输出稳定错误（版本冲突附当前 revision）；`task_list`/`task_get` 展示 `revision` 与 `owner`；`task_create` 输出初始 revision。
3. teammate 工具视图 `TeamToolRegistry` 同步替换 `task_claim` 与其余任务工具，白名单继续排除 lead-only 团队工具。

### 4. 接入 AgentLoop / teammate worker

1. `worker::next_turn_input` 的调度顺序固定为：初始化 prompt → 邮箱/协议消息（`shutdown_request`/`plan_approval_request` 优先级由 s16 邮箱分层保证）→ 自动认领任务 → 空闲等待。
2. 自动认领：`repositories.tasks.claim(claim_next)` 成功后以 `message::claimed_task_prompt` 注入 harness 任务提示（含 task id、revision、subject、description 与不可信数据提示），下一轮直接由 `StateMachineAgentLoop`/ReAct 执行；提示词要求完成后用 `task_update(expected_revision, completed)` 标记，无法完成保持 in_progress。
3. 空闲轮询：`team.auto_claim_tasks=true` 时 `wait_for_work` 在 `wake`/`shutdown_rx`/`idle_poll_ms` 三路 `select` 上等待，超时后重新扫描邮箱与任务板；关闭自动认领时保持原有阻塞等待（消息/关闭仍立即唤醒）。
4. 退出清理：worker 无论失败、取消或优雅停止（`Stopped`），`finish_worker` 先 `release_owned_by` 释放其名下 in_progress 任务（清 owner、回 pending、revision+1），再写终态并移除登记；释放失败仅记录告警。
5. teammate 系统提示词补充任务板工作流说明；任务提示与描述按不可信文本声明，避免注入。

### 5. 配置与边界

1. 新增 2 条 `team.*` 配置（配置总数 104 → 106）：`team.auto_claim_tasks`（boolean，默认 true）、`team.idle_poll_ms`（duration_ms，默认 5000，100..=60000）；进入 baseline 种子、`TeamSettings::validate` 与 `RuntimeConfig`。
2. 内置工具 38 → 39（新增 `task_claim`）；不改变对外协议 DTO/schema，`PROTOCOL_VERSION` 保持 `2026-12-28.1`。
3. 非目标：s18 Git worktree 隔离；按名称 reassign（需要成员名解析）；任务删除/归档；任务生命周期 hooks；租约心跳过期回收；Orchestrator/ReviewGate；跨进程 worker 恢复。

## 测试与验收

- 仓储契约 `tests/task_claim_repository.rs`：claim/claim_next、revision 冲突、owner busy、阻塞、并发唯一认领、owner/lead 权限、释放与重开持久化。
- 工具 `tests/tasks.rs`：`task_claim` 注册/默认 Allow/参数校验/错误语义、`task_update` 必填 revision 与冲突、列表/详情显示 owner/revision。
- 运行时 `tests/team_autonomous.rs`：真实 Harness + teammate worker 自动认领依赖链并完成、空闲轮询发现后置任务、关闭时释放 in_progress、`auto_claim_tasks=false` 不认领、并发队友各认领一个任务、`task_claim` 工具 actor 注入。
- 白盒 `src/testing/tasks.rs` 覆盖纯规则；配置 `tests/runtime_config.rs` 覆盖新配置定义与覆盖。

## 后果与风险

- 空闲发现延迟最多 `team.idle_poll_ms`（默认 5s）；收到消息/关闭/任务自身完成后的下一轮仍即时处理。
- 同一 owner 若未完成已认领任务（未调用 `task_update` 或释放），会因 `OwnerBusy` 停止领取新任务；lead 可通过 `task_update` 释放/重开或要求其完成。
- 进程崩溃后可能遗留 in_progress 任务（无租约回收）；本批通过 worker 退出同步释放覆盖常规停止路径，跨进程/崩溃回收留待后续 ADR。
