# 参考 Agent 项目清单

`references/` 是本机只读参考目录，已被 Git 忽略。实际仓库与提交号在同步后补充到下表；更新参考集请修改 `scripts/agent-references.json` 并运行 `scripts/sync-agent-references.ps1`。

## 同步命令

```powershell
pwsh ./scripts/sync-agent-references.ps1
pwsh ./scripts/sync-agent-references.ps1 -Update
```

## 参考集变更记录

| 日期 | 变更 | 理由 |
|---|---|---|
| 2026-12-28 | 移出 `goose`（`aaif-goose/goose`） | 不属于主流 Agent 生态；按维护者判断降低调研权重，避免占用全量调研成本 |
| 2026-12-28 | 新增 `grok-build`（`xai-org/grok-build`，`2bdd1d6a6369`） | Rust 全栈 Agent，权限规则/沙箱/egress/PTY/MCP/ACP 分 crate，与本项目技术栈直接可比 |
| 2026-12-28 | 新增 `minimax-code`（`MiniMax-AI/minimax-code`，`83d6ef829e74`） | TS Agentic Harness，TUI/CLI/SDK/ACP 多端、SQLite 工作状态、上下文压缩与 QuickJS 工具编排 |

历史调研文档（`docs/research/2026MMDD-*.md`）中出现的 `references/goose` 证据属于当时的快照记录，仅作历史留存；再次使用前必须重新核对现行 `references/` 中对应项目或外部最新源码，不得直接把旧 Goose 结论套用到新方案。

`references/goose` 若仍存在于本机，只是历史残留目录，不再由 `scripts/sync-agent-references.ps1` 管理，也不参与任何“全量参考调研”。需要清理时可手工执行：`Remove-Item -LiteralPath .\references\goose -Recurse -Force`。

## 项目快照

快照日期：2026-12-24；2026-12-28 移出 `goose`（非主流，已从参考集合移除）、新增 `grok-build` 与 `minimax-code`。各目录为 `--depth 1` 浅克隆；提交号仅代表该次调研快照，使用前可运行 `-Update` 获取最新提交并同步更新本表。

| 本地目录 | 仓库 | 快照提交 | 重点研究 |
|---|---|---|---|
| `references/codex` | `openai/codex` | `c38deaad7415` | app-server 协议、Agent 循环、sandbox/execpolicy、会话恢复、SDK |
| `references/opencode` | `anomalyco/opencode` | `b12e47f12dbd` | 本地服务与事件流、会话/压缩、worktree、TUI/桌面、权限 |
| `references/openclaude` | `Twigpine/openclaude` | `02223d95c6c8` | 终端 Agent 交互、Provider/插件/会话设计 |
| `references/deepseek-harness` | `deepseek-ai/deepseek-harness` | `e018ed8b99ec` | Harness 架构、插件、上下文与 Agent 循环 |
| `references/rig` | `0xPlaygrounds/rig` | `96958b725c2c` | AgentRun 状态机、Provider 目录、ticket、插件与回放 |
| `references/grok-build` | `xai-org/grok-build` | `2bdd1d6a6369` | Rust CLI/TUI、Agent 运行时、沙箱与权限规则、MCP、ACP、PTY 与终端 |
| `references/minimax-code` | `MiniMax-AI/minimax-code` | `83d6ef829e74` | TS Agentic Harness、TUI/CLI/SDK/ACP、SQLite 工作状态、上下文压缩与 QuickJS 工具编排 |
| `references/pi` | `earendil-works/pi` | `a6f957f279b5` | 最小 Harness、TUI、RPC、扩展、会话树与压缩 |
| `references/gemini-cli` | `google-gemini/gemini-cli` | `65067659da4d` | CLI/TUI、扩展、MCP、配置与认证 |
| `references/aider` | `Aider-AI/aider` | `5dc9490bb35f` | Repo map、编辑格式、Git 集成与终端体验 |
| `references/cline` | `cline/cline` | `9989d14323e8` | IDE Agent、工具审批、任务状态、检查点 |
| `references/openhands` | `All-Hands-AI/OpenHands` | `d013c64a6b05` | 运行时/沙箱、事件流、多 Agent、工作区 |
| `references/claude-code` | `anthropics/claude-code` | `ff48a07d3757` | 官方插件/Hook/Skill/交互与诊断模式（仓库可能仅含文档与集成） |
| `references/qwen-code` | `QwenLM/qwen-code` | `b41dd7011df8` | CLI/TUI、Provider、扩展与中文用户场景 |
| `references/crush` | `charmbracelet/crush` | `815e0190c71d` | Go TUI 架构、会话、Provider、工具与 LSP 集成 |

## 网络扩展调研池（非本地克隆）

本地 `references/` 是每次调研的必查基线，但不是全部来源。每次技术选型还必须通过网络检索核对以下同类 Agent 框架的最新源码、release、文档与论文；不得只凭本表或历史记忆判断：

| 项目/框架 | 主要资料 | 重点核对 |
|---|---|---|
| AgentScope | `agentscope-ai/agentscope`；arXiv:2402.14034、2508.16279 | 多 Agent 消息、工具/记忆、沙箱、可观测与分布式运行时 |
| Rig / rig-core | `0xPlaygrounds/rig`；本地 `references/rig` | Provider 目录、Agent 状态机、流式归一化、RAG、工具与回放 |
| LangGraph / LangChain | 官方文档与 GitHub releases | 图式工作流、检查点/恢复、human-in-the-loop、持久化 |
| AutoGen / Microsoft Agent Framework | 官方文档与 GitHub releases | 多 Agent 会话、工具调用、事件驱动运行时 |
| Semantic Kernel | 官方文档与 GitHub releases | 插件/函数调用、规划、过滤与可观测 |
| OpenAI Agents SDK | 官方文档与 GitHub releases | Agent handoff、tracing、guardrails、会话状态 |
| PydanticAI | 官方文档与 GitHub releases | 类型化 Agent、工具校验、依赖注入、结构化输出 |
| Mastra | 官方文档与 GitHub releases | TypeScript Agent、工作流、记忆、评测 |
| CrewAI | 官方文档与 GitHub releases | 角色协作、任务编排、流程控制 |
| LlamaIndex / Haystack | 官方文档与 GitHub releases | 检索、工具、评测与工作流 |

理论基线按主题检索最新论文，至少包括 ReAct（arXiv:2210.03629）、CoALA（arXiv:2309.02427）、AI Agents That Matter（arXiv:2407.01502）、SWE-bench（arXiv:2310.06770）、SWE-agent（arXiv:2405.15793）及对应领域近年前沿工作。
