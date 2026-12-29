# 03 Agent Loop 与运行时

> 状态：已审核（2026-12-25）

## 1. 目标与非目标

目标：定义可替换的 Agent Loop、Turn 协调、预算、取消、重试、恢复与调度边界；确保所有运行时算法通过接口注入。

非目标：不在本层实现 Provider/工具具体逻辑；不在 v1 引入多代理/团队自动编排（由上层 Orchestrator 调用 `AgentLoop`）。

## 2. 主流实现对比

| 项目 | Loop/Coordinator | 状态与恢复 | 关键模式 | 采用/拒绝 |
|---|---|---|---|---|
| rig | `AgentRun::next_step()` 纯状态机 + driver | run 可序列化，跨版本不保证 | State Machine + Driver + Ticket | 采用状态机与 ticket；定义自己的版本与恢复策略 |
| OpenCode | `SessionRunner` drain/step/attempt，Outcome 驱动 | 快照、队列、重试与溢出恢复 | Outcome ADT + Effect Services | 采用 Outcome 分类与恢复分支；拒绝 Effect 绑定 |
| Pi | `agentLoop` 事件流 + `agent-loop.ts` | 消息/compaction 持久化 | Event Stream + Hook | 采用事件流与钩子；拒绝把存储混入 loop |
| Grok Build | `xai-chat-state` actor 持有会话状态 + `xai-agent-lifecycle` 管理生命周期，采样与工具调用以事件流推进 | `xai-grok-session-events` + crash handler | Actor + Event Stream + Lifecycle | 采用“状态 actor 与生命周期分离”；拒绝把 actor 运行时引入 Core 纯状态机 |
| DeepSeek Harness | `dsh-agent-loop` 可替换；agent 服务独立 | session 数据面独立 | Capability Seam | 采用可替换 loop 与依赖注入 |
| Codex | agent host/control 协调 + turn 状态 | rollout/state | Orchestrator + Policy | 采用 turn/并发控制；拒绝大而全控制面 |

## 3. 理论与行业依据

- ReAct（arXiv:2210.03629）：推理与行动交替，Observation 回灌是 loop 的基础抽象；
- CoALA（arXiv:2309.02427）：把决策循环、工作/情景/语义/程序记忆与动作空间模块化；
- AI Agents That Matter（arXiv:2407.01502）：loop 质量不能只看成功率，必须控制成本、步数与评估口径；
- Anthropic《Building effective agents》：优先简单可组合模式；只有必要时才引入动态自主循环；
- 12-Factor Agents：明确所有权、状态可序列化、错误可恢复、人类可干预。

## 4. 目标架构与接口

```text
TurnCoordinator (lease/队列/并发/恢复)
    └── AgentLoop (port)
          ├── AgentRunStateMachine (domain, 无 IO)
          ├── ContextAssembler (port)
          ├── CompactionEngine (port)
          ├── ChatProvider (port)
          ├── ToolExecutor (port)
          ├── PolicyEvaluator / ApprovalGateway (port)
          ├── EventPublisher / RunSnapshotStore (port)
          └── RetryPolicy / BudgetManager / Clock / IdGenerator (port)
```

```rust
pub trait AgentLoop: Send + Sync {
    fn run(&self, request: LoopRequest, cancel: CancelToken) -> BoxFuture<Result<LoopOutcome, LoopError>>;
}

pub trait TurnCoordinator: Send + Sync {
    fn begin_turn(&self, request: TurnRequest) -> Result<TurnHandle, TurnError>;
    fn cancel_turn(&self, session: &SessionId) -> Result<bool, TurnError>;
    fn recover_turns(&self) -> BoxFuture<Result<RecoveryReport, TurnError>>;
}

pub trait RunStore: Send + Sync {
    fn save_snapshot(&self, snapshot: &RunSnapshot) -> Result<(), StoreError>;
    fn load_snapshot(&self, run: &RunId) -> Result<Option<RunSnapshot>, StoreError>;
}

pub enum LoopOutcome { Completed(TurnResult), Cancelled(TurnResult), NeedsInput(InputRequest), Failed(LoopErrorKind) }
```

所有策略必须接口化：

- `LoopStrategy`（标准循环/规划执行/团队模式适配）——v1 默认标准循环；
- `BudgetManager`（模型步数、工具调用数、token/成本、墙钟时间、最大输出）；
- `RetryPolicy` + `BackoffStrategy`（仅对可重试错误；副作用工具默认不重试）；
- `ToolSchedulingPolicy`（顺序/安全并发/依赖图）；
- `RecoveryPolicy`（未完成 turn 的恢复：安全续跑/要求确认/终止）；
- `RunIdGenerator`、`Clock`、`CancelToken`。

## 5. 核心流程

1. `TurnCoordinator` 校验 controller、创建 `TurnHandle`、持久化 `TurnStarted` 与初始快照；
2. `AgentLoop` 驱动 `AgentRunStateMachine`：
   - `CallModel`：`ContextAssembler.assemble()` → 预算/压缩 → `ChatProvider.stream()` 归一化 → 记录快照；
   - 若响应含 tool calls：生成 `ToolTicket` → `ToolExecutor.execute_batch()`（策略/审批/沙箱/并发控制）→ 工具消息回灌；
   - 若完成：`TurnCompleted`；若取消/失败：对应事件与快照；
3. 每一步落盘 `RunSnapshot` + `Event`（同一事务/Outbox），进程崩溃后 `recover_turns()` 读取未完成 run：
   - 模型请求未落结果：重新请求或标记未知；
   - 工具已开始但结果未落：按幂等/不幂等策略决定重试/人工确认；
4. `Steer/Follow-up`（后续扩展）通过队列在安全边界注入，不打断正在进行的原子工具批。

## 6. 重试、取消与并发

- 错误分类：`Transient`（网络/429/5xx）、`RateLimited`、`ContextOverflow`（触发压缩或明确失败）、`Auth`（不重试）、`Policy/Approval`、`Tool`、`Cancelled`、`Internal`；
- 退避采用指数 + 全抖动 + 上限 + deadline 感知；总尝试次数与耗时都计入预算；
- 取消：`CancelToken` 可克隆，传入 Provider 流、工具进程、审批、压缩；任何等待点必须响应；
- 并发：会话级单活跃 turn；工具批受 `ToolSchedulingPolicy` 约束；不同会话可受全局/Provider 级 semaphore 限制；
- 背压：流式事件与工具输出有界队列，慢客户端断开而不是阻塞 loop；
- 幂等：事件按 `(run_id, step, kind)` 幂等；非幂等工具在恢复时不得自动重放（需重新审批/确认）。

## 7. 可观测与评测

- 每个 turn/step 有 OTel span（`gen_ai.operation.name` 等 GenAI 语义属性），记录模型步数、工具次数、token、耗时、重试原因、压缩次数、成本；
- 评测指标：任务成功率、步数分布、成本、延迟、取消恢复率、审批正确率；
- 测试：纯状态机性质测试、故障注入（429/超时/流中断/工具不幂等）、恢复回放、并发与取消竞态、长期会话压测。

## 8. 当前实现差距

- 尚无 `BudgetManager`（工具/token/成本/墙钟预算）、`ToolSchedulingPolicy` 并发批次与显式 `RecoveryPolicy` 配置；
- 尚无 `LoopStrategy` 多策略与消息级回放基准；`RunSnapshot` 已用于崩溃恢复但跨仓储 `UnitOfWork` 仍待补。

## 9. 重构验收

- `StateMachineAgentLoop` 实现 `AgentLoop` 端口，所有依赖经由仓储/Provider/工具/策略/上下文/压缩/时钟 port 注入；
- 引入 `RunSnapshot` 与恢复测试（模拟中途崩溃后可恢复/安全终止）；
- Provider/工具/审批/压缩/重试策略均可在测试中替换，不修改 loop 代码；
- 通过取消竞态、重试、预算、并发、恢复和性能基准测试；快照使用显式 `RUN_SNAPSHOT_VERSION`，未知或字段缺失格式直接拒绝，不做旧格式兼容。

## 10. 实施进展（2026-12-25）

- 已实现 `AgentLoop` 端口与 `StateMachineAgentLoop`，依赖全部经仓储/Provider/ToolExecutor/ContextAssembler（`TiktokenTokenEstimator`）/CompactionEngine/Clock/IdGenerator/TelemetrySink 注入；
- `TurnRegistry` 实现 `TurnCoordinator`，支持取消与 `recover_turns()`：未完成快照被标记终止并追加 `TurnFailed(recovered_after_crash)`，不自动重放非幂等工具；
- Driver 在每个关键步骤保存 `RunSnapshot`（含 phase、model_calls、pending_tool_calls），完成/取消/失败写入终态；
- 已有 turn/model 级 span 与 token/latency/成本指标；重试由 `RetryingProvider` 承担；`CostRecorder` 在模型步与压缩摘要后累计 `CostLedger` 并上报 `tokens.cost_micros`（来源区分目录估算/未知模型）；
- **预算硬限制（2026-12-25）**：新增 `BudgetManager` 端口与 `InMemoryBudgetManager`，覆盖工具调用、总 token、输出 token、估算成本与墙钟时间；模型步数仍由纯状态机 `AgentRun` 强制。模型调用前检查已用预算并以剩余墙钟作为 Tokio timeout，响应落账后立即扣减并检查，工具批执行前一次性预占额度，工具执行后复查墙钟；任一超限写入稳定失败码并终止 turn。`RunSnapshot` 升级为版本 2，持久化 `tool_calls/total_tokens/output_tokens/cost_micros`；5 条新预算配置进入单一 baseline，由 `RuntimeConfig` 解析并做跨字段校验；
- **持久化账单联动（2026-12-25）**：`CostLedger` 改为异步端口，生产装配 `RepositoryCostLedger` 将每次模型/压缩摘要调用写入 `model_calls` 表；`CostRecorder` 返回估算结果供预算检查，`CoreService::cost_summary(query)` 与 `runtime.cost` RPC 提供持久化查询；
- **每轮 cwd 覆盖（2026-12-28，s18）**：`LoopRequest` 增加 `cwd_override: Option<PathBuf>`；`StateMachineAgentLoop` 每轮校验覆盖目录存在后，将其作为本轮有效 cwd 注入 `ToolExecutionRequest.cwd` 与系统提示词 `{{workspace}}`（不修改会话持久 cwd、不调用进程级 `chdir`，memory/skills 仍绑定会话 cwd）；覆盖目录缺失或非目录时返回 `InvalidWorkingDirectory`（失败码 `invalid_working_directory`）；
- **后台任务完成注入与唤醒（2026-12-29，s13 补全）**：后台任务监视任务在终态持久化后调用 `BackgroundCompletionSink`；默认实现以 `MessageRole::User` 追加 `<background-task-result>` harness 注入消息（声明非用户输入与不可信外部数据、按 `max_tool_output_chars` 截断），空闲会话经 `TurnRegistry::try_start` + `StateMachineAgentLoop::run_injected_turn` 自动开启处理 turn，忙碌会话仅保留消息由当前或下一次 turn 读取（与子代理完成通知一致）；`tools.background_auto_deliver=false` 可关闭；
- **综合 Agent Turn（2026-12-29，s20）**：`StateMachineAgentLoop::new` 改为 `AgentLoopDeps` 显式依赖集合并持有共享 `HookRegistry`；`start_turn` 先执行 `UserPromptSubmit`（阻断则不写消息/事件、失败码 `hook_blocked`；注入上下文进入每步系统提示）；每模型步生成 `ModelTurnPacket`（基础系统提示 + Hook 上下文 + 记忆/技能 + 消息 + 动态工具池）并复用于压缩/token 计数/请求；`Done` 阶段执行 `Stop` Hook，`Block/Inject` 通过 `<stop-hook-feedback>` + `AgentRun::continue_after_stop_hook()` 有界续跑（`stop_hook_active`、`harness.stop_hook_block_cap` 默认 8/1..=100），取消/失败仅观察；`ConversationFragment` 投影保持 assistant tool_calls 与对应 tool 结果相邻，执行期注入通知延后到工具结果之后；
- 待补：`LoopStrategy` 多策略、`ToolSchedulingPolicy` 并发批次、显式 `RecoveryPolicy` 配置与回放基准。
