# ADR-0024：Harness P1 能力补齐（工具、压缩、子代理、恢复与任务后台）

- 状态：已接受（2026-12-29，用户要求继续完成未覆盖 P1）
- 日期：2026-12-29
- 决策者：OpenCreative 团队
- 取代：无（扩展设计 16 §4 的可落地项）

## 背景

设计 16 P0 完成后，工具层缺少行范围/输出模式/原子多编辑，压缩缺少结构化摘要、独立摘要模型与 Pre/PostCompact Hook，Prompt/Memory 缺少管理 RPC，子代理缺少 fork 上下文与 Profile 模型/预算，错误恢复只有单一 fallback 模型，任务板缺少删除/过滤，后台任务缺少批量终态等待。

## 决策

1. **ToolUse**：`read_file` 支持 `start_line`/`end_line`/`line_numbers`（单次 ≤2000 行）；`grep` 支持 `output_mode`（content/files_with_matches/count）、`multiline`、`type` 与 `head_limit`，复用 ripgrep `ignore::types` 与 `grep-searcher` 多行能力；`edit_file` 支持 `edits` 多编辑，全部成功后在内存合并并调用 `WorkspaceFs::write_atomic`（标准实现用临时文件替换）。
2. **ContextCompact**：摘要生成器在 system prompt 中声明 JSON schema，返回合法 JSON 时归一化为六个 Markdown 分节；转录渲染对工具结果做 2k 字符清理；新增 `harness.compaction_model`（空=复用当前模型），类型化配置与校验；新增 `HookEvent::{PreCompact,PostCompact}`，PreCompact 可 Block/Inject，PostCompact 观察摘要。
3. **Prompt/Memory**：新增 `prompt.list`/`prompt.preview`、`memory.list`/`memory.delete` RPC；只读/管理现有 `PromptRegistry`、`MemoryStore`，不引入第二事实源。
4. **Subagent**：`SubagentRequest.fork_context` 复制父会话最近 200 条消息（保留角色/工具调用/工具结果）；`SubagentProfile` 增加 `model`、`max_model_calls`，通过派生设置提供者生效；保持审批冒泡父会话。
5. **ErrorRecovery**：`recovery.fallback_models` 由单模型改为有序链（最多 8），`RecoveryState` 记录已尝试模型，过载时选择首个未尝试且不同于当前模型的 fallback。
6. **Task/Background**：新增 `task_delete`（被其他任务依赖时拒绝）、`task_list.status` 过滤与 `task.list`/`task.delete` RPC；`BackgroundTaskManager::wait_terminal` + `background_wait` 批量等待工具（最多 16 个 id）。
7. **不变式**：`PROTOCOL_VERSION=0.1.0`；配置种子 137；内置工具 49；无新增第三方依赖；所有新接口均有中文文档与测试。

## 后果

- 收益：常用工具交互更接近 Claude Code/Codex 实践；压缩摘要更稳定、可独立选模型；Prompt/Memory 可被桌面端/CLI 管理；子代理可按 Profile 选模型/预算并 fork 上下文；错误恢复支持多模型链；任务与后台管理更完整。
- 成本：协议新增 RPC DTO 与工具 schema（需重新生成 schema/重录 cassette）；工具数量由 47→49，配置 136→137；仍需维护与主模型兼容。
- 后续：见 `docs/research/20261229-harness-p1-upgrade.md` §3（Provider 多模态/目录刷新、Memory 语义检索、Team/Worktree 恢复、MCP OAuth/sampling/Tasks、命令 Hook 等）。

## 验证

- `crates/oc-core/tests/{tool_use_features,compaction_upgrade,catalog_rpc,subagent_fork,background_wait_tool,task_delete_filter}.rs`；
- 既有 `oc-core` 测试与 Eval cassette 重录回放；fmt/clippy/schema/doc/全量 workspace 测试（排除既有 `oc-sandbox-native` Windows AppContainer 环境用例）。
