# ADR-0043：AgentLoop 编排与 Harness 一体化

- 状态：已接受（2026-12-31）
- 关联设计：`docs/design/harness/34-AgentLoop编排与Harness一体化.md`
- 关联调研：`docs/research/20261231-agentloop-orchestration.md`
- 决策者：项目维护者（用户选项工具在 Default 模式不可用，按项目 Skill 规则记录原因并采用推荐方案 A）

## 背景

`oc-core` 已具备 Provider、工具执行、策略/审批、上下文/压缩、记忆、技能、目标、持久 Inbox、检查点、子代理、团队、Cron、后台任务、MCP 等能力，但这些能力通过不同构造路径与不同作用域接入 `AgentLoop`：

- `StateMachineAgentLoop` 持有 38 个端口；`new`/`with_runtime`/`from_harness` 三套构造语义不一致；8 处生产注入 turn/子代理/团队/Cron/后台路径各自拼装 `AgentLoopDeps`。
- `with_runtime` 每次重建 `ToolExecutor`，并把已是 `PolicyPipeline` 的策略再包一层 `PolicyPipeline::builtin`，与 `Harness.executor` 不是同一实例。
- 多个 Hook 分发点构造的 `HookScope` 缺 mode/profile/model/provider/protocol，导致按这些维度匹配的监听器静默不命中。
- 目标自动续跑直接进入下一轮，可能长期推迟 pending Inbox 中的用户消息。
- Turn 阶段缺少统一耗时/span 观测。

## 决策

1. 新增 `AgentLoopFactory` 作为 `oc-core` 内唯一生产 loop 构造入口，持有 `LoopRuntime`、`Repositories`、Provider、策略、审批、设置、Hooks、默认工具表与 `OnceLock` 默认执行器；`Harness` 持有该工厂；`StateMachineAgentLoop::from_harness` 与全部注入 turn/子代理/团队/Cron/后台/问题恢复统一走工厂。默认 loop 复用 `Harness.executor`；作用域 loop 通过同一执行器构造逻辑重新构造并复用策略幂等包裹。
2. 在 `PolicyEvaluator` 增加默认方法 `guardrails_applied() -> bool`（`PolicyPipeline` 返回 `true`），新增 `PolicyPipeline::ensure_builtin`；策略护栏与规则在任意路径恰好评估一次。
3. 新增 `HookScope::for_session`，统一填充 session/run/turn/cwd/mode/profile/model/provider/protocol；`HookRegistry.active_sessions` 保存完整 `HookScope` 供 `SessionEnd` 复用；`ToolExecutionRequest` 增加 Provider/协议身份，工具 Hook 与所有子系统通知/回调统一作用域。
4. 将 Turn 编排收拢到 `driver/pipeline/`，定义 `TurnStage::{Prepare,Start,Loop,Finish}` 与 `StageTimer`，上报 `turn.stage.duration_ms` 与 `turn.stage` span；不改变 `AgentRun` sans-IO 状态机、事件顺序与消息顺序。
5. Goal 自动续跑前检查 `SessionInboxRepository::count_pending`：有 pending 时让出并记录 `goal.continuation.yielded`；查询失败时 fail closed 停止自动续跑。

## 备选方案

- **方案 B（最小修复）**：只修策略双包裹与 HookScope 缺失。未采纳：无法消除构造路径差异与阶段不可观测，Goal 饥饿仍在。
- **方案 C（通用 Turn 中间件）**：引入泛型 `TurnMiddleware` 链/注册表/可配置顺序。未采纳：与现有 Hook 总线/端口体系重叠，增加第二套编排抽象，违背“少而归属明确的扩展边界”与 DeepSeek Harness 的工程经验，并可能破坏事件顺序与 cassette 回放。
- **引入外部 Agent 框架运行时（rig/AgentScope/LangGraph 等）**：未采纳：规则禁止复制第三方源码/引入 Bevy ECS；现有端口与 `AgentRun` 已覆盖核心语义；外部运行时多为 Python/TS，无法嵌入 Rust Core。

## 后果

- 正面：所有 loop 共享同一运行时/执行器/策略/作用域语义；Hook matcher 行为可预测；Turn 阶段可观测；用户在 Goal 运行期间的排队消息优先处理；后续新增子系统只需接入工厂/端口。
- 负面/风险：`AgentLoopFactory` 若持续膨胀会变成第二个 god object——通过保持其“只构造、不执行、不存 turn 状态”边界控制；阶段计时增加少量遥测开销；工厂安装默认执行器必须在 `Harness::new` 完成，独立测试工厂按需懒构建兜底。
- 回退：按 C2–C5 提交粒度独立回退；无协议/数据库/配置变更，回退风险局限于编排层。

## 遵守的规则

- `AGENTS.md` 第 1–10、15–16 节；`docs/rules/reference-research.md`；项目 Skill `technical-selection-research`。
- 依赖方向不变；未新增依赖；未修改协议/数据库/配置；未复制第三方源码。
