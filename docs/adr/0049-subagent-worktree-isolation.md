# ADR-0049：子代理 Worktree 隔离（`isolation: worktree`）

- 状态：已接受（2026-12-31）
- 关联调研：`docs/research/20261231-subagent-worktree-isolation.md`
- 关联设计：`docs/design/harness/40-子代理Worktree隔离.md`

## 背景

父子代理与子代理并行修改同一工作区会互相污染；Claude Code `Agent`、Grok Build `task`、Qwen Code `agent` 均提供 `isolation: "worktree"` 语义：子代理在独立 Git worktree 中运行，无改动自动清理，有改动保留并返回路径/分支。本项目已有 `WorktreeManager`、`LoopRequest.cwd_override`、子代理前台/后台/续聊与 `SubagentStarted/Completed` 事件，缺少按需隔离。

## 决策

1. `subagent` 工具新增 `isolation: "none" | "worktree"`（默认 `none`），由 `SubagentRequest.isolation: SubagentIsolation` 承载。
2. `isolation=worktree` 时在 `SubagentStart` Hook 通过后经 `WorktreeManager::create` 创建 `subagent-<uuid>` 临时 worktree（无任务绑定），子会话通过 `LoopRequest.cwd_override` 在 worktree 内执行；提示词 `{{workspace}}` 使用 worktree 路径。
3. 子循环结束（成功/失败/取消/后台）统一结算：`remove(discard_changes=false)` 成功即自动清理；`Dirty` 或其他非致命错误调用 `keep` 保留并回报；绝不默认强制删除。
4. `SubagentSnapshot`/`SubagentOutcome` 增加 `worktree: Option<SubagentWorktree>`；`SubagentStarted/Completed` 事件记录隔离与 worktree 结果，后台通知携带保留路径信息。
5. 续聊从最新 `SubagentStarted` 读取 `isolation`/`worktree`：仍可用则复用，已清理则新建；`worktree.enabled=false` 或管理器缺失时 fail closed（`IsolationUnavailable`）。
6. 不新增协议 DTO/RPC/schema/表/配置/依赖；`PROTOCOL_VERSION` 保持 `0.1.0`。

## 备选方案

- 所有子代理默认隔离：只读探索型子代理承担不必要的 Git/磁盘成本，不采用。
- 仅手动 create_worktree 绑定任务：无法覆盖子代理并行修改主工作区的冲突，不采用。

## 后果

- 正面：子代理并行修改不再污染主工作区；与 Claude Code/Grok/Qwen 语义对齐；复用现有 WorktreeManager 与 cwd_override，风险可控。
- 风险：worktree 创建/清理失败路径需 fail closed 并避免误删；后台/续聊元数据需保证最新事件优先；测试需覆盖无改动/有改动/关闭开关/续聊复用与重建。
- 回退：整体回退本提交即可恢复默认单工作区行为；不保留旧事件格式兼容（开发阶段按单一实现演进）。
