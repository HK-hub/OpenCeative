# ADR-0007：SQLite 持久 Agent Teams、邮箱投递与多轮 teammate worker

- 状态：已接受
- 日期：2026-12-28
- 决策者：OpenCreative 团队 + 用户验收确认（方案 A，2026-12-28）
- 取代：无

## 背景

Harness 清单 s15（Agent Teams）要求 lead 能创建拥有独立上下文的多轮持久队友，通过持久邮箱直接通信、共享任务板、按需唤醒并受成员/预算上限约束。调研见 `docs/research/20261228-agent-teams.md`：Claude Code/OpenClaude/AgentScope 采用「lead + 独立上下文 teammates + 消息邮箱 + 共享任务列表 + idle 唤醒」模型；DeepSeek Harness 把共享任务板与委派分离；OpenCode 使用 SQLite `session_inbox` 做持久待处理队列；Codex 采用命名 agent、续聊与深度限制。本项目已具备 s06 子会话模型、`TurnRegistry` 单活 turn、`StateMachineAgentLoop::run_injected_turn`、`TaskRepository` 任务板、SQLite/SeaORM DDD 持久化与统一工具管线，可直接复用而不新增第三方依赖。

约束：SQLite 是唯一真相源；团队属于本地单进程单用户；工具必须经 `ToolRegistry`/`ToolExecutor`；teammate 不得提权、递归创建团队或访问 cron；开发期不保留内部兼容别名或旧表兼容。

## 备选方案

| 方案 | 内容 | 代价 | 结论 |
|---|---|---|---|
| A（推荐） | SQLite 持久团队 + 持久邮箱 + 多轮 teammate worker + 共享 lead 任务板 | 需要新表、worker 生命周期与投递/唤醒协调 | **采用** |
| B | 文件系统 JSON inbox + 文件锁（OpenClaude/Claude Code 形态） | 与 SQLite 唯一真相源冲突，需跨平台锁与损坏恢复 | 不采用 |
| C | 纯内存 channel 邮箱 | 重启丢失、无审计、无法恢复 pending | 不采用 |
| D | 完整团队协议平台（shutdown/plan/permission 冒泡 + 自动认领 + worktree + RPC/UI） | 覆盖 s16/s17/s18，范围过大 | 后续演进 |

## 决策

### 1. 领域模块与端口

1. 新增 `harness/team/`：`TeamManager` 端口 + `DefaultTeamManager` + `TeamRuntime` + `TeamSettings`，领域类型 `Team`/`TeamMember`/`TeamMemberStatus`/`TeamMessage`/`TeamMessageKind`/`TeamMembership`/`TeamRoster`/`TeamSendReceipt` 与 `TeamError`。
2. `DefaultTeamManager` 拆分为 `manager.rs`（装配/生命周期/发送）、`recipients.rs`（lead 别名、直接成员与广播解析）、`delivery.rs`（lead 邮箱后台投递）、`worker.rs`（持久队友循环）、`validation.rs`（名称/角色/提示词/消息校验）、`message.rs`（`<teammate-message>` 信封与结果截断）、`prompt.rs`（teammate 系统提示词、工具白名单、预算收敛）、`task_scope.rs`/`tool_scope.rs`（共享任务板与白名单工具视图）、`state.rs`（进程内 worker 登记与唤醒句柄）。
3. 组合根 `Harness` 新增 `pub team: Arc<dyn TeamManager>`；`Harness::new` 创建默认管理器并把 `TeamRuntime` 注入 4 个团队工具（`tools/team/` 以 `Weak` 持有管理器，避免 `tools → 工具 → manager → tools` 引用环）。
4. 团队以 lead 会话为根（`lead_session_id` 同时是团队主键）：只有顶层会话（`parent_session_id=None` 且 `delegation_depth=0`）可创建团队；teammate 是挂载在 lead 下的独立子会话（复用 `SessionRepository::create_subagent_session`，继承 project/cwd/controller，深度 +1），拥有独立消息/事件/账单上下文。

### 2. 持久化与 DDD

1. 单一 baseline 新增三表：
   - `teams`：`lead_session_id` 主键（外键 `sessions.id` 级联）、`project_id`（外键 `projects.id` 级联）、`name`、`created_at_ms`、`updated_at_ms`；
   - `team_members`：`session_id` 主键（外键 `sessions.id` 级联）、`team_id`（外键 `teams.lead_session_id` 级联）、`name`、`role`、`status`、`created_at_ms`、`updated_at_ms`；
   - `team_messages`：`id` 主键、`team_id`、`sender_session_id`、`sender_name`、`recipient_session_id`、`recipient_name`、`kind`（`message`/`result`）、`content`、`created_at_ms`、`delivered_at_ms`（可空）；外键分别指向团队与收发方会话并级联。
2. 索引：`uq_team_members_team_name(team_id, name)` 保证团队内成员名唯一；`idx_team_members_team_created(team_id, created_at_ms)`；`idx_team_messages_recipient_pending(recipient_session_id, delivered_at_ms, created_at_ms)` 支持邮箱领取；`idx_team_messages_team_created(team_id, created_at_ms)` 支持审计。
3. `domain::repositories::TeamRepository` 定义端口并挂到 `Repositories.team`；`SqliteTeamRepository` 仅用 SeaORM 实体/查询构建器/事务，新增实体（`team`/`team_member`/`team_message`）、Mapper 与 baseline 注册。
4. 仓储语义：
   - `ensure_team` 在同一事务校验 lead 会话存在且项目一致，已存在则返回现有团队；
   - `create_member` 在同一事务校验子会话 `parent_session_id == team_id`、成员数上限与名称唯一（`Created`/`LimitReached`/`NameTaken` 原子结果）；
   - `enqueue_messages` 批量入队但保留每条消息独立 `id`；
   - `claim_pending_messages(recipient, limit, now)` 在事务内按时间顺序领取最多 `limit` 条 `delivered_at_ms IS NULL` 消息并写入 `delivered_at_ms`，保证 pending 消息只被消费一次；
   - 成员状态 `running`/`idle`/`failed`/`cancelled` 与消息投递时间持久化，重开数据库后成员/消息/投递状态可读。

### 3. 消息与投递语义

1. 消息先持久化再唤醒：`send_message` 校验发送方属于团队、解析收件人（成员名、`lead`/`team-lead`、`*` 广播），写 `team_messages` 后按收件人类型触发投递；广播发送给 lead（若发送方为 teammate）与其他活跃且 worker 在线的成员，排除发送方本人；向不活跃/无 worker 成员直接发送被拒绝。
2. lead 投递：`delivery.rs` 在后台任务中循环 `TurnRegistry::try_start(lead)`：
   - 获得 turn 守卫后批量 `claim_pending_messages`，以 `<teammate-message id="…" from="…" kind="…" sent_at_ms="…">` 信封合并为一条 harness `User` 消息追加到 lead 会话，再调用 `StateMachineAgentLoop::run_injected_turn` 执行回复 turn；
   - lead 忙碌（`ActiveTurnExists`）时通过新增 `TurnRegistry::wait_idle` 等待当前 turn 结束，保留 pending 消息，不打断进行中的 turn；
   - 多个投递任务并发时由邮箱 claim 去重，只有领取到消息的任务会执行 turn；单批上限 `MAX_TEAM_INBOX_BATCH = 32`。
3. teammate 投递：worker 每轮开始前领取自身 pending 消息，以同一信封注入；空闲时通过 `Notify` 等待 `send_message` 唤醒，或通过 `watch` 接收关闭信号；`check_inbox` 工具允许显式领取/消费当前会话 pending 消息。
4. teammate 每轮结束后自动把最终答复（或失败/取消原因）作为 `kind=result` 回传 lead；内容按 `team.max_message_chars` 截断；取消/失败状态写回成员并结束 worker。
5. worker 生命周期：首轮执行初始任务 prompt（不追加到 lead 上下文），随后进入 idle 等待；每轮复用同一会话消息历史与独立上下文；`shutdown_team`（关闭/测试用途）通过 `watch` 取消 worker 并取消该成员当前 turn，worker 退出时写终态并从进程内登记表移除。

### 4. 工具、策略与隔离

1. 4 个工具归入 `tools/team/{mod,format,spawn,send_message,check_inbox,list}.rs`：
   - `spawn_teammate`（`name`/`role`/`prompt`）：当前顶层会话创建持久队友并立即启动首轮；风险 Medium，默认策略 Ask；
   - `send_message`（`to`/`content`）：向成员/lead/`*` 发送邮箱消息；风险 Low，默认 Allow；
   - `check_inbox`：显式领取当前会话 pending 消息；风险 Low，默认 Allow；
   - `team_list`：返回 lead、成员、状态与角色；风险 Low，默认 Allow。
2. teammate 工具由 `TeamToolRegistry` 过滤：移除 `spawn_teammate`、全部 `subagent*` 与 `cron_*`，保留通用读写/检索/命令/Web/记忆/技能/后台/任务/团队消息工具；禁止 teammate 递归创建团队或启动子代理。`SubagentManager` 子代理白名单同样移除 4 个团队工具，团队与子代理互不嵌套。
3. 共享任务板：`BoardScopedTaskRepository` 把 teammate 的 `task_create`/`task_get`/`task_update`/`task_list` 全部重定向到 lead 会话任务板，避免产生孤立任务板；本批不引入 owner/claim/revision/CAS 认领，留待 s17。
4. teammate 每轮仍走完整 `ToolExecutor` 管线（Schema 校验 → 策略/护栏 → 审批 → `ExecutionEnvironment` → 结果治理/Spill → 事件/遥测）；策略、审批、执行环境与父级共享同一配置，不得放宽权限。审批事件写入 teammate 自己的会话事件流；跨会话审批镜像/权限冒泡留待 s16。
5. teammate 系统提示词 = 当前配置模板 + 团队协作追加段（团队/成员/角色、共享工作区、结果回传、消息工具与禁止递归）+ 实时 roster；每轮模型调用预算取 `min(agent.max_model_calls, team.max_model_calls)` 且至少为 1。

### 5. 配置

4 条配置进入单一 baseline 种子与 `RuntimeConfig`（总数 101）：

| 键 | 类型 | 默认 | 范围 | 说明 |
|---|---|---|---|---|
| `team.enabled` | boolean | `true` | — | 控制 4 个团队工具注册与团队运行；关闭时 spawn/发送返回 `TeamError::Disabled` |
| `team.max_members` | integer | `8` | `1..=16` | 单个团队队友上限（不含 lead）；`spawn` 预检与仓储事务双重校验 |
| `team.max_model_calls` | integer | `16` | `1..=64` | 单个队友每轮模型调用上限，与 `agent.max_model_calls` 取较小值 |
| `team.max_message_chars` | integer | `16000` | `256..=65536` | 单条团队消息与结果回传内容字符上限 |

配置由 `TeamSettings` 承载并在 `HarnessSettings::validate` 做范围校验；配置值进入数据库配置中心，可由 CLI/GUI/Agent Settings 覆盖。

### 6. 范围与后续

- 本批包含：持久团队/成员/邮箱、多轮 worker、lead 空闲自动注入与忙碌延迟投递、`check_inbox` 显式消费、共享 lead 任务板、4 工具、4 配置、仓储/运行时/工具/验证集成测试。
- 不包含：s16 结构化团队协议（shutdown/plan approval/permission 冒泡/消息优先级）、s17 任务 owner/claim/revision/CAS 自动认领、s18 Git worktree 隔离、跨进程/多实例消息总线与租约、跨重启 worker 自动恢复（进程内 worker 重启后不伪造完成）、RPC/UI 管理端点、fork 上下文与续聊。

## 后果与风险

- 正向：团队与消息持久化、可审计；消息先落库再投递，不因进程内唤醒丢失；复用现有 Agent 循环、工具管线、任务板、策略/审批/沙箱/预算与 SQLite 基础设施，无新增第三方依赖；lead/teammate 上下文隔离，避免中间工具输出污染主上下文。
- 风险与缓解：
  1. **重复消费/并发 turn**：`claim_pending_messages` 事务内写 `delivered_at_ms`；`TurnRegistry::try_start` 保证每会话单活 turn，`wait_idle` 处理忙碌 lead。
  2. **进程崩溃/重启**：数据库保留成员与消息，但 worker 是进程内 Tokio 任务，重启后成员显示非活跃/终态不自动重放；后续可引入租约与恢复 worker。
  3. **成本失控**：lead 显式 spawn、成员上限、单轮模型预算、消息字符上限与广播线性成本；不做自动招募。
  4. **文件冲突**：teammate 共享 lead cwd，修改即时可见；prompt 要求先协商写范围，无文件锁；worktree 隔离留 s18。
  5. **审批延迟**：teammate 审批在自身会话事件流产生，需客户端按会话订阅；未被审批的调用按现有策略失败，不绕过审批。

## 关联文档

- 调研与方案：`docs/research/20261228-agent-teams.md`
- 相关设计：`docs/design/harness/05-工具与执行系统.md`、`docs/design/harness/10-多Agent编排与Team.md`、`docs/design/harness/12-重构路线图与验收门槛.md`、`docs/design/harness/14-配置中心与执行环境.md`
- 相关 ADR：`docs/adr/0003-seaorm-ddd-persistence.md`、`docs/adr/0005-subagent-sessions-and-background-delivery.md`、`docs/adr/0006-cron-scheduler.md`
