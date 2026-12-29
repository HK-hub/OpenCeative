# 10 多 Agent 编排与 Team

> 状态：已审核（2026-12-25，后续阶段）；s15 Agent Teams 已验收、s16 结构化团队协议已验收、s17 自治任务认领已实施待验收（2026-12-28）、s18 Worktree 隔离已验收（2026-12-29）

## 1. 目标与非目标

目标：定义单人类用户 + 多智能体成员的本地团队编排：角色、消息总线、任务板、调度、预算、审查/验收、人类否决与审计。保留多人类协作扩展边界。

非目标：v1 不实现真实多人类账号/云端同步/RBAC；不做无限自主招募或无限外部调用。

## 2. 主流对比

| 项目 | 多 Agent 结构 | 关键机制 | 启示 |
|---|---|---|---|
| Codex | `agent/control`、roles、message board host/client、spawn/residency | 受控 spawn、消息邮箱、角色、预算、可中断 | 成员是受控实体；消息与生命周期有边界 |
| OpenCode | CLI/TUI subagents、session/runner 多会话 | 子代理会话、父会话关联、事件流 | 子代理应共享 Runner/事件/存储模型 |
| Grok Build | `xai-grok-subagent-resolution` 独立 crate | 子代理解析与父会话上下文隔离 | 把“子代理选择/解析”从 loop 与工具体中拆出，作为独立可替换策略 |
| DeepSeek Harness | `subagent`（provider registry + delegation tools）、`team`（shared task board + tools）、`plan` | 任务板共享、委派、计划协作 | 任务板与消息/委派分离；capability seam |
| Anthropic multi-agent 实践 | orchestrator-workers / 并行研究子代理 | 并行探索/压缩结果，成本显著更高 | 仅在可并行、可分解任务使用；必须预算控制 |
| rig | native subagents（task cwd/worktree） | 每个子代理可绑定 worktree | 工作区隔离与并行开发结合 |

## 3. 理论与依据

- CoALA（arXiv:2309.02427）：决策/记忆/动作空间模块化，适合定义成员角色与共享状态；
- AI Agents That Matter（arXiv:2407.01502）：多代理通常提升 token 成本，必须按成本/正确率评估；
- 最小权限与职责分离：交付者/审查者/验收者分离，人类保留否决权；
- 12-Factor Agents：任务/会话状态可持久化、可恢复、人类可介入；
- OpenAI/Anthropic Agent 指南：优先简单工作流；多代理只在并行探索或角色专业化显著增值时使用。

## 4. 目标架构与接口

```text
TeamOrchestrator (port)
  ├── AgentDirectory / TeamMemberRegistry (角色、能力、权限、状态)
  ├── TeamMessageBus (room/thread/mention/structured cards)
  ├── TaskBoard (任务、依赖、负责人、验收标准、状态、预算)
  ├── Scheduler (DAG/动态领取、并发、优先级、死锁检测)
  ├── BudgetManager (模型步数/token/成本/工具/人数/时间)
  ├── SubagentSpawner / AgentLoop（每个成员运行）
  ├── ReviewGate (maker-checker；审查/验收分离)
  └── PolicyEvaluator / ApprovalCoordinator / AuditSink
```

```rust
pub trait TeamOrchestrator: Send + Sync {
    fn start(&self, plan: TeamPlan, cancel: CancelToken) -> BoxFuture<Result<TeamRun, TeamError>>;
    fn pause(&self, team: &TeamId) -> Result<(), TeamError>;
    fn veto(&self, team: &TeamId, action: &ActionId, reason: String) -> Result<(), TeamError>;
}
pub trait TaskBoard: Send + Sync {
    fn create_task(&self, tx: &mut dyn UnitOfWork, task: NewTask) -> Result<Task, TeamError>;
    fn claim(&self, task: &TaskId, agent: &AgentId, epoch: LeaseEpoch) -> Result<TaskClaim, TeamError>;
    fn complete(&self, task: &TaskId, result: TaskResult) -> Result<(), TeamError>;
}
pub trait TeamMessageBus: Send + Sync {
    fn publish(&self, tx: &mut dyn UnitOfWork, message: NewTeamMessage) -> Result<MessageId, TeamError>;
    fn subscribe(&self, room: &RoomId) -> BoxStream<TeamMessage>;
}
pub trait BudgetManager: Send + Sync {
    fn reserve(&self, scope: &BudgetScope, estimate: BudgetAmount) -> Result<BudgetReservation, BudgetError>;
    fn consume(&self, reservation: &BudgetReservation, actual: BudgetAmount) -> Result<(), BudgetError>;
}
```

## 5. 编排算法与流程

1. 用户目标 → 协调者生成结构化计划（子任务、依赖、角色、验收标准、预算），人类确认或按策略自动；
2. 任务板按依赖/能力/预算调度；任务领取使用租约/epoch，防止重复执行；
3. 成员通过 `AgentLoop` 执行，产出/进度以结构化卡片发布到消息总线与任务板；
4. 审查角色按清单审查 → 不通过打回（带缺陷项/新任务）→ 修改再审查；
5. 验收者独立验收 → 通过/有条件/不通过，产物与消息/任务/决策链接；
6. 人类可随时暂停/取消/否决/改派/调整预算或验收标准；
7. 超预算/循环/无进展/依赖死锁 → 自动暂停并要求批准；
8. 失败处理：重试（幂等）、重指派、降级到单 Agent、人工接管；保留接力链。

自主参与策略：仅 @、重要事项主动、全量参与三档；默认保守；每成员有发言/调用频率与预算上限。

## 6. 工作区与隔离

- 并行写代码成员绑定独立 Git worktree（s18 已实现：lead 通过 `create_worktree` 创建 `<repo_root>/.opencreative/worktrees/<name>` 与 `oc-wt/<name>` 分支并绑定 pending 任务，队友认领后通过 `LoopRequest.cwd_override` 在该 worktree 目录执行工具，删除默认保护 in-progress 任务与脏树/领先提交，`keep_worktree` 标记保留）；未绑定 worktree 的成员仍共享主工作区，写操作按工作区锁串行（锁留后续）；
- 共享任务板/消息在 SQLite 事务内；日志与 token 级事件不进入用户聊天流，仅投影为结构化卡片；
- 角色模板与验收标准版本化；团队资产可复用。

## 7. 测试与验收

- 调度器：DAG 依赖、循环依赖拒绝、任务租约冲突、超时回收、死锁检测、预算阻断；
- 角色/审查/验收职责分离测试；人类否决即时生效；
- 多成员并行（含 worktree 冲突/锁）与故障恢复测试；
- 审计：从任一产物反查消息、任务、执行、审查、验收；
- 评测：与单 Agent 基线对比成功率、成本、延迟，验证多代理确有收益；
- 团队成员只依赖 `AgentLoop`/ports，不硬编码具体模式或 Provider。

## 8. 当前差距与实施时机

2026-12-28 已完成 **s06 子代理切片（方案 A+）**：`SubagentManager` 端口 + `DefaultSubagentManager`、子会话模型（`parent_session_id`/`delegation_depth` + controller 继承）、3 个内置类型（general-purpose/explore/plan）、`subagent`（同步/后台）+ `subagent_list`/`subagent_wait`/`subagent_kill` 工具、后台完成通知注入与空闲父会话自动唤醒、父子事件（`SubagentStarted`/`SubagentCompleted`）、5 条子代理配置与 ADR-0005；详情见 `docs/research/20261228-subagent.md`。

2026-12-28 已完成 **s15 Agent Teams（方案 A）**：`harness/team/` 提供 `TeamManager` 端口 + `DefaultTeamManager` + `TeamRuntime` + `TeamSettings`；SQLite baseline 新增 `teams`/`team_members`/`team_messages`（SeaORM 实体、Mapper、`TeamRepository`/`SqliteTeamRepository`），以 lead 会话为团队根、teammate 为独立子会话（复用 `create_subagent_session`）；消息先写 SQLite 邮箱再唤醒，`claim_pending_messages` 事务内写入 `delivered_at_ms` 保证只消费一次；teammate worker 首轮执行初始任务，完成后进入 idle，收到 `send_message` 后继续多轮，每轮结果以 `kind=result` 自动回传 lead；lead 空闲时后台投递任务注入 `<teammate-message>` 并运行 `run_injected_turn`，忙碌时通过 `TurnRegistry::wait_idle` 等待当前 turn 结束，不打断进行中的 turn；`check_inbox` 支持显式消费 pending 消息；teammate 的 `task_*` 工具经 `BoardScopedTaskRepository` 共享 lead 任务板；新增 `spawn_teammate`（Medium→Ask）/`send_message`/`check_inbox`/`team_list`（Low→Allow）工具，teammate 白名单移除 `spawn_teammate`、`subagent*`、`cron_*`；4 条 `team.*` 配置进入 baseline（配置总数 101）；研究记录见 `docs/research/20261228-agent-teams.md`、ADR-0007。

2026-12-28 已完成 **s16 结构化团队协议（方案 A，待用户验收）**：`team_messages.priority` 分层（`Control > Lead > Peer`，最高层优先且层内 FIFO）与 `shutdown_request`/`plan_approval_request` 控制消息、信封标签转义；新增 `team_requests` 表与 `TeamRequestRepository`（唯一 pending、原子 `pending→approved/rejected/expired/cancelled`、过期 fail closed、团队关闭取消 pending）；`TeamManager` 新增阻塞式 `request_shutdown`/`respond_shutdown`/`submit_plan`/`resolve_plan`，批准关闭后 teammate 进入 `Stopped` 终态、拒绝必须带原因继续工作、超时强制取消，计划审批批准/拒绝带 feedback、超时/取消 fail closed；新增 4 个工具 `shutdown_teammate`/`shutdown_response`/`submit_plan`/`plan_approval_response`（内置工具 34 → 38）；`ApprovalGateway::approval_scope` + `TeamApprovalGateway` 将 teammate 审批冒泡到 lead 的人类审批通道，记录 `origin_session_id`/`origin_label` 并继续校验 lead controller epoch；新增 3 条 `team.*` 配置（配置总数 104）；不改变对外协议 DTO/schema；研究记录见 `docs/research/20261228-team-protocol.md`、ADR-0008。

2026-12-28 已完成 **s17 自治任务认领（方案 A，待用户验收）**：`tasks` 增加 `owner_session_id`/`owner_name`/`revision`（CAS 版本，初始 1、每次变更 +1）与状态索引；纯规则 `harness/tasks/rules.rs`（依赖阻塞、单 owner 单活跃任务、owner/lead 权限、状态机）；`TaskRepository` 提供 `claim`（指定任务或 `claim_next` 自动扫描 pending+无 owner+依赖全部完成的最早任务）、强制 `expected_revision` 的 `update_status` 与 `release_owned_by`，全部在 SQLite 事务内用条件更新完成；新增 `task_claim` 工具（内置工具 39 个），`task_update` 必填 `expected_revision`，`task_list/task_get` 展示 owner/revision；`BoardScopedTaskRepository` 将 teammate 的任务操作绑定到 lead 任务板并注入 actor 名称；teammate worker 空闲时按“inbox/协议消息优先 → 自动认领任务板 → `team.idle_poll_ms` 轮询”运行，认领后以任务提示进入 `StateMachineAgentLoop`，完成后可继续认领下一个，退出时释放名下 in_progress 任务；新增 `team.auto_claim_tasks`（true）与 `team.idle_poll_ms`（5000）2 条配置（配置总数 106）；研究记录见 `docs/research/20261228-autonomous-task-claim.md`、ADR-0009。

2026-12-28 已完成 **s18 Worktree 隔离（方案 A，已验收）**：新增 `harness/worktree/`（`WorktreeGit` 端口 + `GitCliWorktree`、`WorktreeManager` 端口 + `DefaultWorktreeManager`、名称校验）与 SQLite `worktree_records` 注册表（唯一 `(repo_root,name)`）、`tasks.worktree` 绑定列；worktree 位于 `<repo_root>/.opencreative/worktrees/<name>`、分支 `oc-wt/<name>`、记录创建时 `base_commit`；新增 3 个 lead-only 工具 `create_worktree`（Medium→Ask，可选绑定 pending 任务且不改状态，绑定 CAS revision+1）/`remove_worktree`（Medium→Ask，任务 in_progress 拒绝、未提交文件或领先提交默认拒绝并返回计数、`discard_changes=true` 强制删除并清除 pending 任务绑定）/`keep_worktree`（Low→Allow）；`LoopRequest.cwd_override` 使 `StateMachineAgentLoop` 本轮工具执行 cwd 与系统提示词 `{{workspace}}` 指向 worktree（不修改会话持久 cwd、不调用进程级 `chdir`）；teammate worker 自动认领或 `task_claim` 中途认领带 worktree 任务后切换 cwd，worktree 缺失时 fail closed 不回退主目录；teammate/subagent 工具白名单排除 3 个管理工具；新增 `worktree.enabled` 配置（默认 true，配置总数 107，内置工具 42），无协议 DTO 变更；研究记录见 `docs/research/20261228-worktree-isolation.md`、ADR-0010。

仍待后续阶段：跨 Agent 预算聚合与 ReviewGate、跨进程/多实例消息总线与租约、跨重启 worker 恢复、fork 上下文/续聊/审批镜像与 RPC/UI 管理端点、worktree 自动合并/PR/清理与子代理 isolation。
