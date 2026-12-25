# 调研：服务端 Harness 与 Agent Loop 首批实施

- 日期：2026-12-24
- 关联需求/ADR：`docs/design/v3/04-alpha范围与验收.md`、`docs/design/v3/05-rig设计影响映射.md`
- 参考快照：`docs/references/agent-projects.md`

## 问题与约束

在已有 `oc-protocol`、`oc-agent::AgentRun`、SQLite 单写者存储与本地 IPC 的基础上，服务端第一批 Harness 需要确定：

1. Agent Loop 如何由纯状态机驱动真实模型与工具；
2. Provider、工具、审批、事件、消息持久化如何分层；
3. 在保持安全边界与可测试性的前提下，首批实现到哪一步。

约束：Rust Core；v1 无 OS 沙箱；单 active controller；工具高风险操作必须审批；新增领域字符串/阈值必须常量化或配置化；不得复制参考项目代码。

## 参考项目

| 项目 | 提交号 | 证据类型 | 重点文件 |
|---|---|---|---|
| rig | `96958b725c2c` | 源码 + Agent 文档 | `references/rig/crates/rig-agent/README.md`、`src/run/*` |
| Codex | `c38deaad7415` | 源码 | `references/codex/codex-rs/core/src/agent/*`、`tools/{registry,orchestrator,approvals}`、`context_manager` |
| Pi | `a6f957f279b5` | 源码 | `references/pi/packages/agent/src/agent-loop.ts`、`packages/coding-agent/src/core/agent-session.ts` |
| OpenCode | `b12e47f12dbd` | 源码 | `references/opencode/packages/core/src/session/runner/{index,step,retry}.ts` |
| DeepSeek Harness | `e018ed8b99ec` | 包架构文档 | `references/deepseek-harness/packages/README.md` 及 core/llm/fs/shell/compaction/interaction/mcp 包 |
| Goose | `bdaead165409` | 源码 | `references/goose/crates/oi-kit-agent/src/{machine,inference,tool,tool_approval}.rs` |

## 对比表

| 项目 | 循环驱动方式 | Provider/工具边界 | 审批/安全 | 持久化与事件 | 对 OpenCreative 的启示 |
|---|---|---|---|---|---|
| rig | 纯 `AgentRun` + driver，步骤 `CallModel/CallTools/Done` | catalog 与 wire adapter 分离；ticket 式外部回答 | 审批由宿主回答工具调用 | 状态机可序列化；driver 负责 IO | 沿用已有 `AgentRun`，新增 Driver 与 ticket 执行 |
| Codex | agent host/control 编排 turn，工具 orchestrator 并发 | 工具 registry/router + 能力元数据 | approvals 与 sandboxing 分层 | rollout/state/context manager 独立 | 采用 registry + policy/approval，不引入其复杂度 |
| Pi | `agentLoop` 事件流，LLM 边界转换消息 | 工具参数先 validation；SessionManager 独立 | 无内置权限系统，依赖扩展/容器 | 消息与 compaction 事件持久化 | 循环与持久化解耦；工具结果作为标准消息回灌 |
| OpenCode | `SessionRunner` 的 drain/step/attempt，含重试/恢复/并发工具 | `prepared.executeTool` 端口 | 权限与 saved permission 独立 | receiver 事件发布与快照 | 取消、工具状态和事件记录必须一等处理 |
| DeepSeek Harness | 可替换 loop；core spine 组合 | Service Definition/Provider/Consumer 分层，LLM/fs/shell 独立 | guard/interaction/sandbox 独立 | session 数据面独立 | Provider/Tool/Policy/Driver 端口化 |
| Goose | `Machine/Operation/Inference`，显式 effects | 工具与 Provider 操作分离 | tool_approval 状态机 | 会话加载与事件独立 | 最大轮次、审批与事件属于核心状态 |

## 方案选项与决策

原计划需要用户通过选项确认，但当前 Default 模式下交互提问工具不可用。按建议默认项执行“垂直闭环首批”，作为本轮 Ruling：

- 采用：`StateMachineAgentLoop` + `ChatProvider` 端口 + `MockProvider` + `OpenAiChatProvider`（SSE 合并）；`ToolRegistry` 首批本地工具；`RulePolicyEvaluator` 与 `ApprovalBroker`；`turn.start` / `turn.cancel` / `approval.respond` RPC；消息、工具结果与生命周期事件持久化。
- 首批工具：`read_file`、`write_file`、`edit_file`、`delete_file`、`move_file`、`list_dir`、`run_command`（无 shell 直启 + 超时/取消）、`todo_write`。
- 默认决策若与后续期望不符，可停止扩展并在下一批调整；当前实现保持端口化，不影响替换 Provider、工具或策略。

## 实现边界与不采纳项

本轮不纳入：

- `anthropic_messages` / `openai_responses` 适配器（端口与目录已允许后续接入）；
- `glob`、`grep`、`web_fetch`、`web_search`、PTY 交互式终端；
- MCP client、上下文自动压缩、子代理/team 编排；
- OS 沙箱后端（继续在健康检查与策略中暴露未沙箱化）；
- 精细参数前缀/路径规则（初始实现仅按工具名 + 风险回退，后续扩展为规则表达式）。

## 关键证据

- `references/rig/crates/rig-agent/README.md`：无 IO 状态机 + `CallModel/CallTools/Done` 驱动协议；
- `references/opencode/packages/core/src/session/runner/step.ts`：步骤内工具并发、取消与恢复；
- `references/pi/packages/agent/src/agent-loop.ts`：事件流与仅在 LLM 边界转换消息；
- `references/goose/crates/oi-kit-agent/src/machine.rs`：状态机 + effects 边界；
- `references/deepseek-harness/packages/README.md`：能力分组与 Service Definition/Provider 分离。

## 用户确认

待用户后续确认或调整；当前按“垂直闭环首批”默认项实施，结果记录于本文件。下一批扩展前应重新确认 Provider/工具/MCP 优先级。
