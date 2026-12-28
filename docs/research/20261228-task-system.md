# 调研与决策：Task System（s12 任务系统）

- 日期：2026-12-28
- 关联设计：`docs/design/harness/03-AgentLoop与运行时.md`（任务/计划）、`docs/design/harness/05-工具与执行系统.md`（工具管线）
- 关联规则：`AGENTS.md` 第 9、10 节
- 调研结论：新增会话级**共享任务板**（SQLite `tasks` 表）与 4 个工具 `task_create` / `task_get` / `task_update` / `task_list`（对齐 Claude Code 的 TaskCreate/TaskGet/TaskUpdate/TaskList），支持 `blocked_by` 依赖与状态机约束（阻塞未清时不能开始/完成）；作为后续 s15/s16 Teams 与 s06 Subagent 的共同底座（届时扩展 owner/claim/revision）。

## 1. 本地参考 Agent 实现

| 项目 | 提交号 | 证据路径 | 机制 | 借鉴 / 不采纳 |
|---|---|---|---|---|
| deepseek-harness | `e018ed8b99ec` | `packages/team/tool-agent-team/src/index.ts:1-90`（`team_task_create/list/get/update`；`TeamTaskView`；"use task dependencies when work must be ordered"；"list, get, claim with current revision, perform work, then complete"） | 共享任务板 + 依赖 + owner + revision 认领 | **采用** 共享任务板、依赖阻塞、状态流转（list→claim→complete）；**本批不采用** owner/claim/revision（单 Agent 场景，留待 Teams） |
| claude-code | `ff48a07d3757` | `references/system-prompts-leaks/Anthropic/claude-code/*` 多个版本存在 TaskCreate/TaskUpdate/TaskList/TaskGet 工具 | 模型自主维护任务清单（区别于 `todo_write` 的一次性覆盖） | 采用「任务」独立于「待办」：可持久、有依赖、可跨 turn 查询 |
| opencode | `b12e47f12dbd` | `packages/core/src` 无持久任务板（使用 todo/plan 工具） | — | 已检查，无对应实现 |
| codex | `c38deaad7415` | `codex-rs` 无任务板，仅 `update_plan` | — | 已检查，无对应实现（计划为内存态） |
| 其余 11 个参考 | — | 无任务板实现 | — | 已检查排除 |

## 2. 外部框架对比

| 框架 | 任务抽象 | 结论 |
|---|---|---|
| CrewAI | `Task`（description/expected_output/agent/context 依赖） | 采用「任务间显式依赖」概念；不采用其角色绑定 |
| LangGraph | 图节点即任务，状态经 checkpointer 持久化 | 借鉴「任务状态持久化、可恢复」；不采用图编排 |
| AutoGen/Microsoft Agent Framework | 团队任务/群聊消息 | 留待 Teams 批次参考 |
| AgentScope | 无独立任务板 | 排除 |

## 3. 理论基础

| 来源 | 结论 | 落地 |
|---|---|---|
| ReAct（arXiv:2210.03629） | 任务分解与执行需外部化状态 | 任务状态落库，跨 turn 可见 |
| LLMCompiler（arXiv:2312.04511） | 显式依赖可并行/有序调度 | `blocked_by` 依赖约束开始与完成 |

## 4. 组件与方案

- 存储：复用现有 SQLite/SeaORM（零新增依赖）；`tasks` 表 + 实体/Mapper/仓储（DDD 分层）。
- 方案 A（推荐）：会话级任务板 + `blocked_by` 依赖 + 严格状态机；工具 3 个（create/update/list），风险等级 Low（与 `todo_write` 同权，写操作仅影响本地任务表）。
- 方案 B：把任务并入 `todo_write`（内存态）→ 不采用：不可持久、无依赖、不能跨 turn。
- 方案 C：完整 Teams 任务板（owner/claim/revision）→ 留待 s15/s16。

**用户确认记录**：选项询问工具在 Default 模式不可用；按 `docs/rules/reference-research.md` 第 7 条记录并按方案 A 实施。

## 5. 落地清单与验收

1. 领域：`TaskStatus{pending,in_progress,completed}`、`TaskItem`、`TaskDraft`、`TaskStatusUpdate`；校验：依赖必须存在且同会话；进入 `in_progress`/`completed` 前所有依赖必须 `completed`。
2. 持久化：`tasks` 表（`blocked_by_json`）、实体、mapper、`SqliteTaskRepository`、`Repositories.tasks`。
3. 工具：`task_create` / `task_get` / `task_update` / `task_list`，按类别集中在 `tools/tasks/{create,get,update,list}.rs`（`mod.rs` 仅 re-export），注册进 `BuiltinToolDeps`（`tasks` 为 `Some` 时）；同步把 `remember/forget` 归入 `tools/memory/`、`web_fetch/web_search` 归入 `tools/web/`，并在 `AGENTS.md` 固化「类别目录 + 一工具一文件」规则。
4. 测试：`src/testing/tasks.rs`（状态机与依赖校验）+ `tests/tasks.rs`（仓储持久化、工具创建/更新/阻塞拒绝、driver 工具注册）。
