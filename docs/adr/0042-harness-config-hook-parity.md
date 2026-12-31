# ADR-0042：Harness 配置抽取与 Hook 事件补齐

- 状态：已接受（2026-12-31，已实施）
- 日期：2026-12-31
- 决策者：OpenCreative 团队
- 调研：`docs/research/20261231-harness-config-hook-parity.md`
- 设计：`docs/design/harness/33-Harness配置与Hook事件补齐.md`
- 关联：扩展 ADR-0041 的 Hook 事件总线；补充配置中心与工具级 Hook 端口

## 背景

`ec08e5e` 已完成 Hook 事件总线（26 事件）、监听器异步/后台执行与 Hook 配置中心基础，但对照 Claude Code 2026-12-28 官方 Hook 目录、OpenClaude/Codex/Crush/PydanticAI/AgentScope/OpenAI Agents SDK 等实现仍存在三类明显差距：

1. 缺少权限拒绝、指令加载、文件变更、通知、配置变更、模型切换、任务创建/完成、worktree 创建/移除等关键生命周期 Hook；
2. Hook 注册表缺少总开关、阻塞监听器并行/串行策略与后台任务并发上限，资源边界不可配置；
3. 项目指令加载限制与 Todo 限制仍是代码常量，未进入数据库配置中心，无法通过 CLI/GUI/Agent Settings 调整。

## 备选方案

1. **方案 A（采用）**：只扩展有真实触发链路的 11 个事件并全部接入运行时；新增 3 个 Hook 策略配置与 8 个 Instructions/Todo 配置；通过 `ToolContext` 可选 Hook 端口让任务/Worktree 工具实现副作用前阻断；不新增依赖、不改协议。
2. **方案 B**：复制 Claude Code 全量 39+ 事件（含 Elicitation、MessageDisplay、UserPromptExpansion、PreSkillShellCommand 等）。多个事件当前无运行链路，只能空触发/假实现，违反“组件必须真实接线”的规则，拒绝。
3. **方案 C**：引入外部事件总线或独立 Hook 服务。会引入新依赖/进程与运维复杂度，破坏当前本地单进程组合根和审计边界，拒绝（保留为后续可选适配器）。

## 决策

1. 新增 11 个 Hook 事件并接入真实生命周期：`PermissionDenied`、`InstructionsLoaded`、`FileChanged`、`Notification`、`ConfigChange`、`PreModelSwitch`、`PostModelSwitch`、`TaskCreated`、`TaskCompleted`、`WorktreeCreate`、`WorktreeRemove`；新增事件全部补齐类型化 payload、命令 Hook JSON 映射、matcher 值、审计指标与测试。
2. 明确阻断语义：`PreModelSwitch`、`TaskCreated`、`TaskCompleted`、`WorktreeCreate`、`WorktreeRemove` 在副作用前可阻断；`InstructionsLoaded` 可阻断模型步；`PermissionDenied`/`FileChanged`/`Notification`/`PostModelSwitch`/`ConfigChange` 为观察/反馈事件，不伪造回滚保证。`FileChanged` 明确为工具驱动事件，不是文件系统 watcher。
3. 新增配置 `hooks.enabled`（默认 true）、`hooks.parallel_listeners`（默认 true）、`hooks.max_background_tasks`（默认 16，1..=256）；后台任务使用 `AtomicUsize` 有界 CAS 槽位与 RAII guard，超限丢弃并记录 `hook.background.dropped`，支持热更新且不跨 await 持锁。
4. `ToolContext` 增加可选的 Hook 端口字段与 `with_hooks`/`dispatch_hook` 方法，由 `DefaultToolExecutor` 注入；`ToolError` 增加 `HookBlocked(String)`；任务/Worktree 工具在写库/Git 副作用前触发可阻断事件。
5. 抽取 `InstructionSettings`（`instructions.max_dirs/max_file_bytes/max_total_bytes/max_cached_workspaces/max_tracked_dirs`）与 `TodoSettings`（`todo.max_items/max_content_chars/max_active_form_chars`）进入 `HarnessSettings` 与数据库配置中心；默认值与原常量一致；`FileProjectInstructionsLoader` 通过 `SettingsProvider` 每轮读取限量，支持热更新；`todo_write` 读取当前设置。
6. `ConfigChange` 在配置热重载成功发布后观察触发，不改变重载结果；`runtime_config.reload` 通过组合根注入 HookRegistry。
7. 本轮不实现 Elicitation/ElicitationResult、MessageDisplay、UserPromptExpansion、PreSkillShellCommand、TeammateIdle；不实现文件系统 watcher、持久 Hook 执行记录表或 Hook 管理 RPC；协议/Schema/`PROTOCOL_VERSION` 不变；配置总数 191→199。

## 后果

- Hook 目录从 26 扩至 37，覆盖权限、指令、文件、通知、配置、模型切换、任务与 worktree 生命周期；命令 Hook 可通过配置订阅这些事件。
- Hook 行为可按用户/项目作用域关闭、切换并行策略、限制后台任务并发，避免无界任务风暴。
- 工具级 Hook 端口建立，后续文件/技能/团队工具可复用同一阻断机制；`ToolContext` 独立性保持（无 Hook 时为 no-op）。
- Instructions/Todo 限制可配置且热更新，加载器缓存容量与 turn 目录追踪上限不再写死。
- 新增配置键/种子与解析校验；全量测试与文档同步；`ConfigChange`/`FileChanged` 的观察语义与 Claude 原语义存在已文档化差异。

## 验证

- `tests/hook_config.rs`：8 条 hooks 种子、新标量默认/覆盖/非法值拒绝、enabled/parallel/background 行为；
- `tests/instructions_todo_config.rs`：8 条 instructions/todo 种子、默认/覆盖/范围校验；
- `tests/hook_event_wiring.rs`：新增事件真实接线、阻断/观察语义与 payload JSON；
- `tests/tasks.rs`/`tests/worktree_tools.rs` 或新增测试：Task/Worktree 事件阻断无副作用；
- `src/testing/hooks.rs` 全事件覆盖与审计计数；`cargo xtask check` 全部通过。
