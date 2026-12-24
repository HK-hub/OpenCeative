# 参考 Agent 项目清单

`references/` 是本机只读参考目录，已被 Git 忽略。实际仓库与提交号在同步后补充到下表；更新参考集请修改 `scripts/agent-references.json` 并运行 `scripts/sync-agent-references.ps1`。

## 同步命令

```powershell
pwsh ./scripts/sync-agent-references.ps1
pwsh ./scripts/sync-agent-references.ps1 -Update
```

## 项目快照

快照日期：2026-12-24。各目录为 `--depth 1` 浅克隆；提交号仅代表该次调研快照，使用前可运行 `-Update` 获取最新提交并同步更新本表。

| 本地目录 | 仓库 | 快照提交 | 重点研究 |
|---|---|---|---|
| `references/codex` | `openai/codex` | `c38deaad7415` | app-server 协议、Agent 循环、sandbox/execpolicy、会话恢复、SDK |
| `references/opencode` | `anomalyco/opencode` | `b12e47f12dbd` | 本地服务与事件流、会话/压缩、worktree、TUI/桌面、权限 |
| `references/openclaude` | `Twigpine/openclaude` | `02223d95c6c8` | 终端 Agent 交互、Provider/插件/会话设计 |
| `references/deepseek-harness` | `deepseek-ai/deepseek-harness` | `e018ed8b99ec` | Harness 架构、插件、上下文与 Agent 循环 |
| `references/rig` | `0xPlaygrounds/rig` | `96958b725c2c` | AgentRun 状态机、Provider 目录、ticket、插件与回放 |
| `references/pi` | `earendil-works/pi` | `a6f957f279b5` | 最小 Harness、TUI、RPC、扩展、会话树与压缩 |
| `references/goose` | `aaif-goose/goose` | `bdaead165409` | Rust 核心、MCP/ACP、权限、桌面端协作 |
| `references/gemini-cli` | `google-gemini/gemini-cli` | `65067659da4d` | CLI/TUI、扩展、MCP、配置与认证 |
| `references/aider` | `Aider-AI/aider` | `5dc9490bb35f` | Repo map、编辑格式、Git 集成与终端体验 |
| `references/cline` | `cline/cline` | `9989d14323e8` | IDE Agent、工具审批、任务状态、检查点 |
| `references/openhands` | `All-Hands-AI/OpenHands` | `d013c64a6b05` | 运行时/沙箱、事件流、多 Agent、工作区 |
| `references/claude-code` | `anthropics/claude-code` | `ff48a07d3757` | 官方插件/Hook/Skill/交互与诊断模式（仓库可能仅含文档与集成） |
| `references/qwen-code` | `QwenLM/qwen-code` | `b41dd7011df8` | CLI/TUI、Provider、扩展与中文用户场景 |
| `references/crush` | `charmbracelet/crush` | `815e0190c71d` | Go TUI 架构、会话、Provider、工具与 LSP 集成 |
