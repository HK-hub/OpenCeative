# 子代理 Worktree 隔离（`isolation: worktree`）调研与选型

- 日期：2026-12-31
- 范围：`subagent` 工具、`SubagentManager`（前台/后台/续聊）、子代理并发、Git worktree 生命周期、事件元数据与测试。
- 关联设计：`docs/design/harness/40-子代理Worktree隔离.md`
- 关联 ADR：`docs/adr/0049-subagent-worktree-isolation.md`

## 1. 问题与目标

多个子代理并行修改同一工作区时会产生冲突（同时写同一文件、分支/工作区状态互相污染）。成熟 Agent 提供 VCS 级隔离：Claude Code `Agent` 工具的 `isolation: "worktree"`、Grok Build `task` 工具的 `isolation: none|worktree`、Qwen Code `agent` 工具 `isolation: worktree`。本项目已有：

- `WorktreeManager` 端口与 `DefaultWorktreeManager`：创建/保留/移除/合并/清理、脏工作区保护、`tasks.worktree` 绑定与 `worktree_records` 持久化；
- `LoopRequest.cwd_override` 与 `StateMachineAgentLoop` 的生效 cwd（工具执行、系统提示词 `{{workspace}}`、环境事件）；
- 子代理系统（前台同步、后台登记与完成回灌、续聊、模型继承、审批冒泡）。

目标：为 `subagent` 工具增加按需 worktree 隔离，让子代理在 `<repo_root>/.opencreative/worktrees/<name>`、分支 `oc-wt/<name>` 中运行；无改动自动清理，有改动保留并返回路径/分支；续聊沿用原隔离语义；主会话工作区不被污染。

非目标：自动 merge/PR；`EnterWorktree/ExitWorktree` 会话级切换；跨进程 worktree lock；子代理自动清理扫描；当前会话主工作区切换。

## 2. 本地参考项目全量扫描（references/，2026-12-31）

| 项目 | 提交/证据 | 结论 |
|---|---|---|
| claude-code | `ff48a07`；`references/system-prompts-leaks/Anthropic/claude-code/*.md`（`isolation: "worktree"`：无改动自动清理、有改动返回路径/分支；`claude-code.d.ts` Agent 工具 `isolation?: 'worktree' \| 'remote'`） | **采用**：`isolation: worktree` 语义、无改动自动清理/有改动保留并返回路径与分支；不采用 `remote`、自动清理扫描 |
| openclaude | `02223d9`；`src/utils/worktree.ts`（`createAgentWorktree`/`removeAgentWorktree`/`cleanupStaleAgentWorktrees`）、`src/tools/AgentTool/*` | **采用**：临时 worktree 路径/分支生成、主 repo root 执行 remove、dirty 保护、cwd override 不改全局会话；不采用 tmux/stale 30 天 sweep |
| grok-build | `2bdd1d6`；`crates/common/xai-tool-types/src/task.rs`（`isolation: none\|worktree`、`resume_from` 继承 cwd/worktree） | **采用**：`isolation` 枚举形态、续聊继承原 worktree/隔离模式的语义；不采用 FUSE overlay |
| qwen-code | `b41dd701`；`packages/core/src/tools/agent/agent.ts`（`isolation: worktree`，无改动清理、有改动保留并回传 path/branch）；`docs/e2e-tests/worktree.md` | **采用**：验收矩阵（非法名/脏目录/自动清理条件）；不采用会话级 Enter/Exit 状态 |
| codex | `c38deaa`；`codex-rs/worktree/src/{lib,git,metadata,paths,settings}.rs`、`tests/worktree.rs` | **采用**：Git 环境净化、显式 base 解析、清理/保留思想；不采用 `--detach` 无命名分支与 metadata 文件格式 |
| opencode | `b12e47f1`；`packages/core/src/worktree{,.ts}`、`packages/core/test/worktree.test.ts` | **采用**：SQLite 注册表 + 唯一性 + dirty 拒绝删除；不采用 Effect/Drizzle 策略体系 |
| cline | `9989d14`；`apps/cli/src/utils/worktree.ts`、`docs/usage/kanban.mdx` | **采用**：任务↔worktree 绑定与非法 ID 校验；不采用 `--detach` 与用户目录全局路径 |
| rig | `96958b7`；`plugins/rig-basics/src/subagents.rs`（子代理 `cwd` 分配） | **采用**：每子代理独立 cwd 执行模型；worktree 创建/删除由本项目管理器负责 |
| openhands | `references/openhands`（`src/utils/workspace-mode.ts`、`src/constants/child-conversation.ts`） | 无 git worktree 隔离实现；确认其使用 workspace/sandbox 模式，不采用 |
| pi | `references/pi`（workspace-environment、v1-data） | 无子代理 worktree 隔离；排除 |
| deepseek-harness | `references/deepseek-harness`（仅桌面/web worktree opt-in 测试、vitest 配置） | 无子代理 worktree 隔离实现；排除 |
| aider | `references/aider`（无 worktree 匹配） | 无子代理体系与 worktree 隔离；排除 |
| crush | `references/crush`（仅提示词/测试中提及 worktree） | 无子代理 worktree 隔离；排除 |
| gemini-cli | `references/gemini-cli`（仅异步 PR review skill 提及 worktree 概念） | 无子代理 worktree 隔离实现；排除 |
| goose | `references/goose`（桌面 UI 仅提到 worktree 单词） | 无子代理 worktree 隔离；排除 |
| minimax-code | `references/minimax-code`（文档/tail 测试提及 worktree） | 无子代理 worktree 隔离；排除 |
| system-prompts-leaks | Grok `grok-4.7-cli.md`、Claude 各版本快照（`isolation: "worktree"` 语义） | 只作为提示词/语义证据，无实现；不作为源码依据 |

## 3. 网络检索记录（2026-12-31）

`web_search` 工具因后端 schema 错误不可用（`Invalid schema for function 'web_search'`）。改用直接 HTTP 抓取（curl.exe）记录如下：

| 来源 | URL | 状态 | 用途 |
|---|---|---|---|
| Claude Code Worktrees 官方文档 | `https://code.claude.com/docs/en/worktrees` | HTTP 200（198KB） | 官方包含 "Isolate subagents with worktrees"、"Clean up subagent and background-session worktrees" 章节；确认 `isolation: worktree` 与 worktree 生命周期参考 |
| Git worktree 官方手册 | `https://git-scm.com/docs/git-worktree` | HTTP 200 | `git worktree` 语义与限制（共享仓库历史、独立检出） |
| AgentScope Workspace 文档 | `https://docs.agentscope.io/latest/en/building-blocks/workspace/overview` | HTTP 200 | 仅提供 local/Docker/Apple Container/Bubblewrap/E2B/OpenSandbox/Daytona/K8s 等工作区沙箱；无 git worktree 语义 |
| OpenAI Agents SDK Running agents | `https://openai.github.io/openai-agents-python/running_agents/` | HTTP 200 | 子代理=独立 agent/run；无 worktree 隔离，依赖沙箱/宿主机隔离 |
| PydanticAI Multi-agent Applications | `https://ai.pydantic.dev/multi-agent-applications/` | HTTP 200 | 子代理为 agent delegation，无 VCS 级隔离 |
| LangGraph Multi-agent | `https://docs.langchain.com/oss/python/langgraph/multi-agent` | HTTP 200 | 多代理编排，无 git worktree 隔离；隔离依赖运行环境/沙箱 |
| Mastra Agents Overview | `https://mastra.ai/docs/agents/overview` | HTTP 200 | 多代理/子代理无 git worktree 隔离 |

**外部框架结论**：候选池（AgentScope、OpenAI Agents SDK、PydanticAI、LangGraph、Mastra）均无内建 git worktree 子代理隔离；它们通过沙箱/进程/容器做隔离。本项目已具备 `WorktreeManager` 与 `LoopRequest.cwd_override`，采用 Claude Code/Grok/Qwen 已验证的 `isolation: worktree` 语义最贴合本地 Agent 与 VCS 工作流。

## 4. 理论/规范来源映射

1. **Claude Code Worktrees 官方文档（2026-12-31 抓取）**：`isolation: worktree` 让子代理在独立 worktree 运行；无改动自动清理，有改动返回路径与分支。映射：本项目采用相同清理/保留策略并通过 `SubagentStarted/Completed` 事件携带结果。
2. **Git `git worktree` 官方手册（2026-12-31 抓取）**：worktree 是共享仓库历史与 remote 的独立检出目录与分支。映射：复用既有 `DefaultWorktreeManager` 的 `.opencreative/worktrees/<name>` 与 `oc-wt/<name>` 布局，不重复造 Git 逻辑。

## 5. 方案对比

| 方案 | 描述 | 结论 |
|---|---|---|
| A（推荐） | `subagent` 工具新增 `isolation: "none" \| "worktree"`（默认 `none`）；仅 `worktree` 时创建临时 worktree 并传 `cwd_override`；完成后无改动自动移除、有改动 `keep` 并返回路径/分支；续聊读取 `SubagentStarted` 元数据复用原 worktree（若已清理则新建） | **采用** |
| B | 所有子代理默认 worktree 隔离 | 成本高（每次子代理创建 git worktree 约百毫秒+磁盘），只读探索型子代理无需隔离；不采用 |
| C | 不实现子代理隔离，仅由用户手动 create_worktree + 绑定任务 | 不能覆盖子代理并行修改主工作区的真实冲突；与 Claude Code/Grok/Qwen 差距持续存在；不采用 |

## 6. 用户确认

- Default 模式无选项式 ask-user-question 工具；按项目规则记录原因并采用推荐方案 A（与此前同类决策一致）。

## 7. 自我否定批评

1. **是否应为 worktree 新建子表/绑定任务？** 不应。现有 `worktree_records` 已支持 `task_id=NULL` 的临时记录，复用 `board_session_id` 记父会话即可；新增表/字段会扩大迁移与回滚面。
2. **是否所有工具都能在 worktree 中运行？** worktree 只改变 `cwd_override`，文件/检索/命令工具均经 `resolve_workspace_path` 与执行环境在生效 cwd 内工作；`create_worktree` 等管理工具仍被子代理白名单排除，避免越权。
3. **自动清理是否会误删用户改动？** 复用 `DefaultWorktreeManager::remove(discard_changes=false)`：任何未提交文件/领先提交都会返回 `Dirty`，此时改为 `keep` 标记保留并回传路径/分支，不强制删除。
4. **续聊如何处理已清理/已保留的 worktree？** `SubagentStarted` 记录 `isolation` 与 worktree 名/路径/分支；续聊优先复用仍可用记录，若已被自动清理则新建临时 worktree，保持隔离语义且 fail closed（无法创建则拒绝续聊）。
5. **是否需要新配置/新协议？** 不需要协议 DTO/RPC 变更（工具参数由 tool schema 描述，模型可见）；复用 `worktree.enabled` 作为总开关，关闭时请求 `isolation=worktree` 必须 fail closed（不静默退回主工作区）。
6. **是否重复造轮子？** 不新增依赖；复用 `WorktreeManager`/`DefaultWorktreeManager`、`LoopRequest.cwd_override`、`SubagentRuntime` 与既有 `subagent_resume` 元数据扫描。

## 8. 影响矩阵与验收

- 代码：`harness/subagent/{types,ports,runtime,child,manager/*}`、`tools/subagent/mod.rs`、`harness/assembly/tools.rs`、`harness/worktree`（如需查询记录辅助）、测试与文档。
- 测试：新增 `tests/subagent_worktree.rs` 覆盖创建隔离/无改动清理/有改动保留/关闭开关 fail closed/续聊复用或新建；更新 `subagent` 相关测试快照字段；全量门禁。
- 文档：40 号方案、ADR-0049、README、`agent-verified-components.md` 第 13 节。
