# 34 AgentLoop 编排与 Harness 一体化

- 状态：已按推荐方案 A 实施（2026-12-31；`message_user__request_user_input` 在 Default 模式不可用，按项目 Skill 规则记录后实施）
- 关联调研：`docs/research/20261231-agentloop-orchestration.md`
- 关联 ADR：`docs/adr/0043-agentloop-orchestration.md`
- 覆盖范围：`oc-core::harness::driver`（装配、Turn 流水线、阶段遥测、Hook 作用域、Goal/Inbox 衔接）、`harness::policy`（策略管道幂等）、`harness::hooks`（统一作用域与会话注册）、`harness::tool_executor`（工具 Hook 作用域）、`harness::background`、`harness::cron`、`harness::team`、`harness::subagent`、`harness::agent`、`rpc/handlers/compact.rs`、`harness/assembly`。

## 1. 目标与非目标

### 1.1 目标

1. **唯一组合根**：新增 `AgentLoopFactory`，统一持有 `LoopRuntime`、`Repositories`、Provider、策略、审批、设置、Hooks、默认工具表与默认执行器；普通 turn、注入 turn、子代理、团队成员、Cron、后台通知、问题恢复续跑全部通过工厂构造 `StateMachineAgentLoop`，消除 8 处构造差异。
2. **共享执行器**：默认 loop 复用 `Harness.executor` 同一实例；作用域 loop（子代理/团队成员/自定义 Agent）通过同一 `build_loop_executor` 逻辑构造，且 `PolicyPipeline::ensure_builtin` 保证护栏与规则只包裹一次。
3. **统一 HookScope**：新增 `HookScope::for_session`，所有会话/子代理/团队/后台/Cron/压缩/工具 Hook 分发点构造完整作用域（session/run/turn/cwd/mode/profile/model/provider/protocol）；`HookRegistry` 记住会话首个完整 scope 供 `SessionEnd` 使用。
4. **显式 Turn 阶段与观测**：把 `run_turn_internal`/`run_single_turn`/`execute_turn`/`run_loop` 的编排收拢到 `driver/pipeline/`，定义 `TurnStage::{Prepare,Start,Loop,Finish}` 并以 `turn.stage.duration_ms`（`stage` 属性）+ `turn.stage` span 上报；成功/取消/失败路径都必须结束计时。
5. **Goal 与 Inbox 联动**：Goal 自动续跑前检查 `SessionInboxRepository::count_pending`；存在 pending 用户消息时让出控制权并记录指标，让 Inbox dispatcher 优先处理；查询失败时 fail closed 停止自动续跑。

### 1.2 非目标

- 不新增通用 `TurnMiddleware`/插件注册表、不做可配置阶段顺序、不引入新依赖。
- 不修改 `oc-protocol`、事件枚举、工具 schema、系统提示词装配顺序、消息/事件追加顺序。
- 不修改 `AgentRun` 纯状态机（`oc-agent` 仍为 sans-IO、可序列化、可恢复）。
- 不新增数据库表/迁移/配置键。
- 不实现其他“尚待后续阶段”能力（多模态、持久 PTY、MCP OAuth、microVM 等）。

## 2. 当前差距（基线 `431f19b`）

| 差距 | 现状 | 本方案 |
|---|---|---|
| 构造路径 | `new` / `with_runtime` / `from_harness` 三套；8 处生产调用各自拼 `AgentLoopDeps` | `AgentLoopFactory` 统一构造；`from_harness` 直接使用工厂默认 loop |
| 执行器 | `assembly/builders.rs::build_executor` 与 `driver/assembly.rs::assemble_executor` 两套实现 | 保留两处薄包装但共享 `build_loop_executor` 语义；默认 loop 复用 `Harness.executor` |
| 策略管道 | `harness.policy` 已是 `PolicyPipeline`，`with_runtime` 再包一层 | `PolicyEvaluator::guardrails_applied` + `PolicyPipeline::ensure_builtin` 幂等 |
| HookScope | 多处只带 cwd 或部分字段，模式/模型/Provider matcher 静默不命中 | `HookScope::for_session` + 统一工具请求 scope 构造；`SessionEnd` 复用完整 scope |
| 阶段观测 | 只有 `turn`/`model.call` span；阶段无统一耗时 | `pipeline` 阶段计时 + span + 指标 |
| Goal/Inbox | 目标续跑直接进入下一轮，可能长期推迟用户排队消息 | 续跑前检查 pending，存在则让出 |

## 3. 目标架构

```
Harness（唯一组合根）
  ├─ LoopRuntime（25 个共享端口）
  ├─ AgentLoopFactory ── 默认工具表 / 默认执行器(OnceLock) / 策略 / 审批 / 设置 / Hooks
  │    ├─ build_default() ───────────────► 普通 turn / 注入 turn / 后台通知 / Cron / Team lead / 问题恢复
  │    └─ build_scoped(tools,settings,approvals) ─► 子代理 / 团队成员 / ReActCore
  ├─ ToolRegistry（含 MCP 动态同步）
  ├─ TurnRegistry
  └─ 子系统（Subagent/Team/Cron/Background/Inbox/Checkpoint/Eval）

StateMachineAgentLoop::run_turn_internal
  └─ TurnPipeline
       ├─ Prepare：会话/设置/模式画像/cwd 解析
       ├─ Start：SessionStart → UserPromptSubmit → 自动检查点 → TurnStarted 原子持久化 → TurnStart
       ├─ Loop（AgentRun 状态机）
       │    ├─ CallModel：steer 边界 → 上下文装配/压缩 → Provider/恢复 → 落库
       │    ├─ CallTools：批次并发/独占 → 工具执行管线 → 结果落库 → PostToolBatch
       │    └─ Done：Stop Hook 续跑 → 记忆提炼 → TurnCompleted 原子持久化
       └─ Finish：成功/取消/失败事件 + 快照 + Inbox 暂停 + 目标记账/续跑（让位 pending Inbox）
```

依赖方向不变：`pipeline`/`factory` 均位于 `oc-core`，只依赖端口；`oc-agent` 与 `oc-protocol` 不感知编排实现。

## 4. 接口与数据结构

### 4.1 `AgentLoopFactory`

```rust
/// AgentLoop 统一组合根：所有生产循环共用同一运行时、策略、审批、Hooks 与默认执行器。
pub struct AgentLoopFactory {
    runtime: Arc<LoopRuntime>,
    repositories: Repositories,
    provider: Arc<dyn ChatProvider>,
    policy: Arc<dyn PolicyEvaluator>,
    approvals: Arc<dyn ApprovalGateway>,
    settings: Arc<dyn SettingsProvider>,
    hooks: Arc<HookRegistry>,
    tools: Arc<dyn ToolRegistry>,
    default_executor: OnceLock<Arc<dyn ToolExecutor>>,
}

impl AgentLoopFactory {
    /// 默认 loop：使用共享默认工具表与已安装执行器（缺失时按需构建并缓存）。
    pub fn build_default(&self) -> StateMachineAgentLoop;
    /// 作用域 loop：替换工具表/设置/审批，执行器经共享逻辑重新构造且策略幂等。
    pub fn build_scoped(
        &self,
        tools: Arc<dyn ToolRegistry>,
        settings: Arc<dyn SettingsProvider>,
        approvals: Arc<dyn ApprovalGateway>,
    ) -> StateMachineAgentLoop;
    /// 安装组合根构建的默认执行器；只允许安装一次，重复安装忽略。
    pub fn install_default_executor(&self, executor: Arc<dyn ToolExecutor>);
    /// 当前 Provider（供 HookScope 构造）。
    pub fn provider(&self) -> &Arc<dyn ChatProvider>;
    /// 当前设置提供者。
    pub fn settings(&self) -> &Arc<dyn SettingsProvider>;
}
```

不变量：
- `build_default` 与 `Harness.executor` 使用同一 `Arc<dyn ToolExecutor>`（由 `Harness::new` 安装）。
- `build_scoped` 不修改工厂状态；作用域工具表/设置/审批只影响该 loop。
- 工厂不保存 turn 状态、不做 IO 编排、不缓存模型响应。

### 4.2 `PolicyPipeline::ensure_builtin`

```rust
pub trait PolicyEvaluator: Send + Sync {
    fn evaluate(&self, input: &PolicyInput) -> PolicyDecision;
    /// 是否已经应用内置护栏；默认 false，`PolicyPipeline` 返回 true。
    fn guardrails_applied(&self) -> bool { false }
}

impl PolicyPipeline {
    /// 未包裹时包一层内置护栏；已包裹直接返回，避免重复评估。
    pub fn ensure_builtin(policy: Arc<dyn PolicyEvaluator>) -> Arc<dyn PolicyEvaluator>;
}
```

`build_policy` 保持返回 `PolicyPipeline::builtin(PermissionPolicyEvaluator)`，供 RPC 审批与测试直接使用；`build_executor`/`build_loop_executor` 统一调用 `ensure_builtin`。

### 4.3 `HookScope::for_session` 与注册表

```rust
impl HookScope {
    /// 由会话、Provider 与 turn 上下文构造完整 Hook 作用域。
    pub fn for_session(
        session: &Session,
        provider: &dyn ChatProvider,
        run_id: impl Into<String>,
        turn_id: impl Into<String>,
        cwd: &Path,
        model: Option<&str>,
    ) -> Self;
}
```

- 填充 `session_id/run_id/turn_id/cwd/mode/agent_profile/model/provider/protocol`；空值不写入（保持 `Option` 语义）。
- `HookRegistry.active_sessions` 从 `BTreeMap<String, String>`（cwd）改为 `BTreeMap<String, HookScope>`；`note_session` 首次记录完整 scope（不覆盖）；`end_active_sessions` 用保存的 scope 触发 `SessionEnd`。
- 工具执行器：`ToolExecutionRequest` 增加 `provider: Option<String>`、`protocol: Option<String>`，`hook_scope_for_request` 统一填充 cwd/mode/profile/model/provider/protocol，`PreToolUse`/`PostToolUse`/`PostToolUseFailure`/`PermissionRequest`/`PermissionDenied`/`FileChanged` 共用。
- `stop_hooks.rs` 使用 `hook_scope(state)`；`observe_interrupt`/`observe_stop_failure` 接收由 `finish_turn` 传入的完整 scope。
- `turn_lifecycle/start_hooks.rs` 接收 `TurnPipeline` 构造的 scope，不再自建缺字段 scope。
- 子代理/团队/后台/Cron/压缩 RPC 取会话后使用 `for_session`；配置热重载 `ConfigChange` 为全局事件，保持无会话 scope。

### 4.4 Turn 阶段

```rust
pub(super) enum TurnStage { Prepare, Start, Loop, Finish }

pub(super) struct StageTimer<'a> { /* agent, stage, started, span */ }
impl StageTimer<'_> {
    pub(super) fn start(agent: &StateMachineAgentLoop, stage: TurnStage) -> StageTimer<'_>;
    pub(super) fn finish_ok(self);
    pub(super) fn finish_error(self, failure_code: &str);
}
```

- 指标：`turn.stage.duration_ms`，属性 `stage=prepare|start|loop|finish`；span：`turn.stage` 同名属性；错误路径状态 `SpanStatus::Error(failure_code)`。
- `TurnStage::Prepare` 覆盖会话加载、作用域设置解析、设置校验、cwd 解析；`Start` 覆盖 `start_turn`；`Loop` 覆盖 `run_loop`；`Finish` 覆盖 `finish_turn`。
- 取消/失败时 `finish_error("cancelled" | failure_code)`，保证指标与 span 都收尾。

## 5. 流程与算法

### 5.1 Turn 执行顺序（保持现有可观测顺序）

1. **Prepare**：校验附件 → 读取会话 → 解析作用域设置并校验 → 解析生效 cwd → 构造 `TurnScope`（会话/Provider/turn/模型）。
2. **开始循环**：对 `run_single_turn`：
   - `init_run` 创建/复用 `run_id/turn_id` 与 `AgentRun`；
   - `budget.begin_run`；
   - `Start` 阶段：`start_turn`（SessionStart Hook、UserPromptSubmit Hook/附件校验、自动检查点、消息/Inbox 投递/TurnStarted/快照原子提交、TurnStart/SessionReady Hook）；
   - 构造 `LoopState`；
   - `Loop` 阶段：`run_loop`（`AgentRun::next_step` 驱动模型步/工具步/Done；steer 安全边界；Stop Hook；记忆提炼；TurnCompleted 原子提交）；
   - `Finish` 阶段：`finish_turn`（成功直接返回；取消/失败写事件+快照+暂停 Inbox+Hook 观察）；
   - 记录 turn 延迟/预算/清理。
3. **Goal 外层**：`account_goal_turn` 记账后检查 `inbox.count_pending(session_id)`：
   - `Ok(0)` → 按 `goal_continuation.should_continue` 决定下一轮提示；
   - `Ok(>0)` → 记录 `goal.continuation.yielded{reason=inbox_pending}` 指标并返回本轮结果，由 Inbox dispatcher 处理用户消息；
   - `Err` → 记录告警并停止自动续跑（fail closed）。

### 5.2 装配顺序（`Harness::new`）

1. `build_loop_subsystem` 构造 `LoopRuntime`、`TurnRegistry`、`CheckpointManager`。
2. 构造 `QuestionBroker`、`ExecutionEnvironmentResolver`、`PolicyPipeline`、`WorktreeManager`、`HookRegistry`。
3. 创建 `InMemoryToolRegistry` 与 `default_tools`，构造 `AgentLoopFactory`（含运行时/仓储/Provider/策略/审批/设置/Hooks/默认工具）。
4. `assemble_tools` 使用工厂构造 Background/Cron/Team/Subagent 运行时并注册内置/可选工具。
5. `build_executor` 构造默认执行器并 `factory.install_default_executor(executor)`。
6. `Harness` 持有 `loop_factory`；`from_harness` = `harness.loop_factory.build_default()`；注入 turn/子代理/团队/Cron/后台/恢复续跑全部使用工厂。

## 6. 扩展点与配置

- 不新增配置键。可调参数继续来自 `HarnessSettings`/配置中心；阶段名与指标名是常量，避免魔法字符串。
- 新增扩展仍走现有端口：
  - 需要新生命周期观察 → 注册 `EventListener`（阻塞/后台）到 `HookRegistry`；
  - 需要新工具执行策略 → 实现 `PolicyEvaluator`/`Guardrail`/`ApprovalGateway`/`ExecutionEnvironment`；
  - 需要新模型/上下文/压缩行为 → 实现 `ChatProvider`/`ContextAssembler`/`CompactionEngine` 等端口；
  - 需要新的外层自治策略 → 在 Turn 外层（类似 Goal）实现，不改 `AgentRun` 内核。
- 禁止将阶段顺序做成配置；安全/恢复语义必须确定。

## 7. 并发、取消、恢复与安全

- **并发**：`AgentLoopFactory` 仅含 `Arc`/`OnceLock` 不可变状态，`Clone` 共享；无新增锁；`HookRegistry.active_sessions` 临界区仅一次 BTreeMap 操作。
- **取消**：阶段计时不改变取消语义；`finish_error("cancelled")` 上报；`run_loop` 顶部与工具批次的取消检查保持原样。
- **恢复**：不修改 `RunSnapshot`/事件格式；`Goal` 让出 Inbox 不改变目标持久状态；`Inbox` 仍由 `TurnRegistry` 单活保护与 dispatcher 驱动。
- **安全**：策略护栏恰好一次；HookScope 仅含非敏感元数据；错误信息不包含密钥/消息正文；工具作用域 loop 使用作用域工具表，避免越权工具暴露。
- **失败语义**：Inbox pending 查询失败停止自动续跑并告警；工厂在无默认执行器时按需构建而非使用错误实例；`HookScope` 缺失字段时保持 `None`（不伪造）。

## 8. 可观测性

| 指标/Span | 类型 | 属性 | 语义 |
|---|---|---|---|
| `turn.stage.duration_ms` | histogram | `stage` | 阶段耗时（prepare/start/loop/finish） |
| `turn.stage` | span | `stage` | 阶段跨度；状态 Ok/Error(code) |
| `goal.continuation.yielded` | counter | `reason` | 目标续跑因 pending Inbox（或查询失败）让出 |
| 既有 `turn`/`turn.latency_ms`/`model.call`/`model.latency_ms` | 不变 | 不变 | 兼容现有看板 |

## 9. 影响矩阵

| 领域 | 文件/符号 | 变更 |
|---|---|---|
| 策略 | `harness/policy/ports.rs`、`pipeline.rs` | `guardrails_applied`、`ensure_builtin` |
| 组合根 | `driver/factory.rs`（新增）、`harness/assembly/{harness,tools,parts}.rs` | 工厂持有与装配顺序；运行时不重复持有 loop 构造字段 |
| Driver | `driver/{mod,assembly,runtime,state_machine}.rs` | `from_harness` 走工厂；`AgentLoopDeps` 保留为测试/嵌入入口但内部走工厂 |
| Turn 流水线 | `driver/pipeline/{mod,stage}.rs`（新增）、`driver/loop_runner.rs`（保留 `LoopState`）、`driver/turn_lifecycle/mod.rs` | 收拢运行流程；阶段计时 |
| Hooks | `hooks/scope.rs`、`hooks/registry.rs`、`driver/hook_events.rs`、`driver/stop_hooks.rs`、`turn_lifecycle/start_hooks.rs`、`tool_executor/*` | 统一完整作用域；SessionEnd 复用 scope |
| 子系统 | `background/{notification,runtime}`、`cron/{runtime,scheduler/execution}`、`team/{runtime,delivery,worker}`、`subagent/{runtime,child,notification,manager/mod}`、`agent/{ports,core}` | 改用工厂构造 loop；通知/Stop Hook 作用域补全 |
| RPC | `rpc/handlers/compact.rs` | 手动压缩 Hook scope 补全 |
| 测试 | `src/testing/{policy,hooks}.rs`、`tests/hook_scope_unification.rs`（新增）、`tests/goal_continuation.rs`、`tests/common/{team,cron}_support.rs`、`tests/agent_abstraction.rs` | 幂等策略、scope 完整性、goal 让出、工厂装配回归 |
| 文档 | `docs/research/20261231-agentloop-orchestration.md`、本文件、`docs/adr/0043-*`、`docs/design/harness/README.md`、`docs/standards/agent-verified-components.md` | 调研/设计/ADR/进度/实证同步 |

不涉及：`oc-protocol` schema、数据库 baseline/种子、配置总数、工具注册数量、`evals/cassettes`。

## 10. 当前差距与实施拆分

| 提交 | 内容 | 验收 |
|---|---|---|
| C1（文档） | 调研、设计、ADR、README/实证同步 | 文档完整、规则同步 |
| C2（策略+工厂） | `ensure_builtin`、`AgentLoopFactory`、运行时/子系统迁移、共享执行器 | 普通/注入 turn 使用同一执行器；策略不重复；现有 loop 测试通过 |
| C3（HookScope） | `for_session`、注册表保存 scope、全部分发点接入、工具请求身份字段 | Hook scope 测试固定完整字段；既有 Hook 测试通过 |
| C4（Turn 流水线） | `pipeline` 显式阶段 + `StageTimer` + 指标/span | 阶段指标在成功/取消/失败均上报；eval/loop 回归通过 |
| C5（Goal/Inbox） | 续跑前 pending 检查、让出指标、fail-closed | 有 pending 不续跑；无 pending 行为不变 |

## 11. 测试与验收

- 单元测试（`src/testing/`）：
  - `PolicyPipeline::ensure_builtin`：已包裹不再包裹（计数评估器仅调用一次）、裸评估器仍套护栏（危险命令被拦）。
  - `HookScope::for_session`：字段完整；空模型/空 Provider 不写入。
  - `HookRegistry::end_active_sessions`：`SessionEnd` 复用首个完整 scope（含 mode/model）。
- 集成测试：
  - `tests/hook_scope_unification.rs`：真实 turn 中 `SessionStart`/`UserPromptSubmit`/`TurnStart`/`Stop`/`Interrupt`/`StopFailure` scope 含 mode/model/provider；工具 Hook scope 含 mode/profile/model/provider。
  - `tests/goal_continuation.rs`：新增“pending inbox 时让出”用例；保留无 pending 续跑用例。
  - 现有 `harness_flow`、`s20_hooks_lifecycle`、`hook_event_wiring`、`subagent*`、`team*`、`cron*`、`background*`、`eval_command` 全量回归。
- 门禁：`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --offline -- -D warnings`、`cargo test --workspace --offline`、`cargo xtask schema --check`、`cargo xtask check`。
