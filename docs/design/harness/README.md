# OpenCreative Harness 技术方案包

> 状态：**已审核（2026-12-25）· H1–H5 核心运行时已实施，H6/H7 与扩展协议推进中**
> 日期：2026-12-24  
> 审核记录见 [REVIEW.md](./REVIEW.md)；按路线图 H1 开始实施，其他阶段逐阶段验收

## 说明

本目录是对 Harness 工程所有组件、流程与算法的目标技术方案，不代表当前代码已经达到目标。当前 `oc-core` 中的实现视为“可运行参考实现”，审核前不继续扩展或重构。

## 实施快照（2026-12-25）

- **持久化**：全面迁移 SeaORM 2 + DDD（`domain::repositories` → `infrastructure::persistence::{entities,mappers,repositories,migrations}`），见 ADR-0003；配置/历史/Outbox、压缩/事件、会话/事件均事务原子写入；新增运行快照、Spill、审批持久化。
- **Provider**：统一 `ProviderEvent` 流；`openai_chat`、`openai_responses`、`anthropic_messages` 三适配器；`HttpTransport` + SSE 解码器；`ProviderRegistry/Factory`、`ModelCatalog`、`RetryPolicy`/`RetryingProvider`（CLI 已装配）。
- **工具与执行环境**：`ToolRegistry` 端口 + 10 个内置工具（新增 `glob`/`grep`）；`ToolExecutor` 管线（JSON Schema → 策略/护栏 → 审批 → 执行环境 → 结果治理）；所有工具经 `ExecutionEnvironmentResolver` 解析，`sandboxed` 不可用时 fail closed；工具输出溢出写入 Spill。
- **策略/审批/凭据**：声明式规则（工具/路径前缀/命令前缀/作用域/优先级/义务）、`PolicyPipeline` + 路径/危险命令护栏；审批绑定 call_index/参数摘要/controller epoch/过期时间；`CredentialProvider`（env/file/composite）与脱敏。
- **上下文/压缩**：`TokenEstimator`、`ContextFragmentProvider`、`ContextAssembler`、`CutPointSelector`（保护工具调用/结果对）、`SummaryGenerator`、`CompactionEngine`，Driver 与 `session.compact` 共用。
- **运行时**：`AgentLoop`/`StateMachineAgentLoop`、`TurnCoordinator`、`RunSnapshot` 全流程保存与启动恢复；`TelemetrySink`（内存实现）已埋入 turn/model/tool；数据库配置中心已驱动 CLI 启动参数与 Provider/模型配置，`config.*` RPC 已提供。
- **MCP 扩展**：基于官方 `rmcp` 3.17.0 实现 `McpSession`/`McpSessionFactory` 与 `DefaultMcpClientManager`；同时支持 Legacy（≤ 2025-11-25）与 Stateless（2026-07-28）双代协议、stdio 子进程与 Streamable HTTP、凭据注入、MRTR 多轮输入、工具分页缓存与错误映射；`McpToolAdapter` 将 MCP 工具以 `mcp__<server>__<tool>` 注册进 `ToolRegistry`，自动经过策略/审批/输出治理；`mcp.servers` 配置已接入 `RuntimeConfig` 与 CLI 启动；研究记录见 `docs/research/20261225-mcp-dual-era.md`。
- **尚待后续阶段**：真实 OS 沙箱后端、PTY、ACP/Skills/Sidecar、`web_fetch/web_search`、并行工具调度、`UnitOfWork`/Projection、Outbox dispatcher、OTel/评测回放、子代理/Team。

## 方案清单

| 序号 | 文档 | 覆盖范围 | 状态 |
|---|---|---|---|
| 00 | [现状审计与重构目标](./00-现状审计与重构目标.md) | 当前实现抽象泄漏、差距与风险 | 已审核（2026-12-25） |
| 01 | [总体架构与接口目录](./01-总体架构与接口目录.md) | Ports & Adapters、设计模式、接口全景 | 已审核（2026-12-25） |
| 02 | [主流 Agent 深度对比](./02-主流Agent深度对比.md) | Codex/OpenCode/Pi/rig/Goose/DeepSeek Harness 等 | 已审核（2026-12-25） |
| 03 | [Agent Loop 与运行时](./03-AgentLoop与运行时.md) | Driver、状态机、调度、取消、重试、恢复 | 已审核（2026-12-25） |
| 04 | [Provider 与模型系统](./04-Provider与模型系统.md) | 适配器、目录、流式、结构化、限流与降级 | 已审核（2026-12-25） |
| 05 | [工具与执行系统](./05-工具与执行系统.md) | 注册、校验、执行、PTY、沙箱、溢出 | 已审核（2026-12-25） |
| 06 | [上下文、压缩与记忆](./06-上下文压缩与记忆.md) | Context Assembler、Token 预算、压缩、Memory/RAG | 已审核（2026-12-25） |
| 07 | [策略、审批与安全](./07-策略审批与安全.md) | 规则、审批、凭据、护栏、审计 | 已审核（2026-12-25） |
| 08 | [事件、持久化与恢复](./08-事件持久化与恢复.md) | Event Store、投影、租约、快照、幂等与迁移 | 已审核（2026-12-25） |
| 09 | [扩展协议 MCP 与 ACP](./09-扩展协议MCP与ACP.md) | MCP/ACP、Skills、插件、sidecar 生命周期 | 已审核（2026-12-25） |
| 10 | [多 Agent 编排与 Team](./10-多Agent编排与Team.md) | 子代理、调度器、消息总线、预算与验收 | 已审核（2026-12-25，后续阶段） |
| 11 | [可观测性、评测与测试](./11-可观测性评测与测试.md) | OTel GenAI、回放、Eval、Cost/Accuracy、并发与安全测试 | 已审核（2026-12-25） |
| 12 | [重构路线图与验收门槛](./12-重构路线图与验收门槛.md) | 分阶段重构、兼容策略、退出标准 | 已审核（2026-12-25） |
| 13 | [论文与行业依据](./13-论文与行业依据.md) | 论文、规范、工程实践与引用 | 参考资料 |
| 14 | [配置中心与执行环境](./14-配置中心与执行环境.md) | ExecutionEnvironment 双实现、数据库配置模型与 CLI/GUI 契约 | 已审核（2026-12-25，H1 已落地） |

## 统一方案模板

每个组件方案都必须包含：问题域与目标/非目标、主流实现对比、理论与工程依据、目标架构与依赖方向、trait/port 接口、核心算法与流程、扩展点与配置、并发/取消/恢复、安全与可观测、测试与验收、当前实现差距与迁移影响。

## 审核与变更

- 审核时逐项标记：`通过 / 修改后通过 / 拒绝`，并记录待决问题。
- 审核通过后更新本文件与对应方案状态，形成 ADR/RFC（涉及公共接口或持久化不变量时）。
- 规则见 `docs/rules/harness-design-gate.md`。
