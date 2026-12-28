# 10 多 Agent 编排与 Team

> 状态：已审核（2026-12-25，后续阶段，不阻塞 v1 code 切片）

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

- 并行写代码成员应绑定独立 Git worktree（后续实现“基于分支创建 worktree”自动化）；否则写操作按工作区锁串行；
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

2026-12-28 已完成 **s06 子代理切片（方案 A+）**：`SubagentManager` 端口 + `DefaultSubagentManager`、子会话模型（`parent_session_id`/`delegation_depth` + controller 继承）、3 个内置类型（general-purpose/explore/plan）、`subagent`（同步/后台）+ `subagent_list`/`subagent_wait`/`subagent_kill` 工具、后台完成通知注入与空闲父会话自动唤醒、父子事件（`SubagentStarted`/`SubagentCompleted`）、5 条子代理配置与 ADR-0005；详情见 `docs/research/20261228-subagent.md`。团队/编排器、TaskBoard 租约、TeamMessageBus、跨 Agent 预算聚合与 ReviewGate 仍待后续阶段实现（fork 上下文、续聊、worktree 隔离、审批镜像同样延后）。
