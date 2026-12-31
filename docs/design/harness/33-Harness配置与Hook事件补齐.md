# 33 Harness 配置抽取与 Hook 事件补齐

- 状态：已审核并实施（2026-12-31，方案 A；用户 `/goal` 明确要求继续补齐，记录见调研文档）
- 关联调研：`docs/research/20261231-harness-config-hook-parity.md`
- 关联 ADR：`docs/adr/0042-harness-config-hook-parity.md`（已接受）
- 覆盖范围：`oc-core::harness::hooks`（事件/负载/注册表/策略）、`harness::tool_executor`（权限拒绝/文件变更事件）、`harness::tools/{tasks,worktree}`、`harness::driver`（指令/模型切换/通知）、`runtime_config/reload`、`harness::context::instructions`、`harness::todo`、`config_system`/`migrations::seeds`、`runtime_config` 解析、测试与文档。

## 1. 目标与非目标

### 目标

1. 将 Hook 事件从 26 个扩展到 37 个，新增事件全部有真实生产触发点、类型化 payload、命令 Hook JSON 字段与审计指标；
2. 新增 3 个 Hook 策略配置：`hooks.enabled`、`hooks.parallel_listeners`、`hooks.max_background_tasks`；
3. 将项目指令加载限制抽取为 `instructions.*` 配置组，将 Todo 限制抽取为 `todo.*` 配置组，将 Worktree Git/gh 超时抽取为 `worktree.git_timeout_ms` / `worktree.gh_timeout_ms`，支持配置中心查询、作用域覆盖、校验与热重载；
4. 为 `ToolContext` 增加可选 Hook 端口（依赖注入，不直接构造），让任务/Worktree 等工具在副作用前触发可阻断事件；
5. 保持 0.x 无兼容债：不保留旧事件别名/旧配置键/旧硬编码常量兼容，全部调用方同步更新。

### 非目标

- 不实现 Elicitation/ElicitationResult（等待桌面/UI 交互闭环）、MessageDisplay（等待 TUI/桌面渲染链路）、UserPromptExpansion/PreSkillShellCommand（无斜杠命令/skill shell 执行）、TeammateIdle（需要完整团队质量门控语义）；
- 不实现文件系统 watcher；`FileChanged` 明确为工具驱动事件；
- 不实现 `ConfigChange` 阻止重载（当前重载已生效，仅观察）；
- 不实现持久 Hook 执行记录表或 Hook 管理 RPC/UI；
- 不改协议 DTO/Schema，不新增依赖。

## 2. 当前差距

| 项 | 现状（`ec08e5e`） | 方案 |
|---|---|---|
| Hook 事件 | 26 个：会话/环境/turn/prompt/context/model/tool/permission/compact/stop/subagent | 新增 11 个：PermissionDenied、InstructionsLoaded、FileChanged、Notification、ConfigChange、PreModelSwitch、PostModelSwitch、TaskCreated、TaskCompleted、WorktreeCreate、WorktreeRemove |
| Hook 策略 | 全部监听器始终执行、阻塞监听器始终并发、后台任务无上限 | `hooks.enabled`、`hooks.parallel_listeners`、`hooks.max_background_tasks` 配置化 |
| 工具级 Hook | 工具无法在副作用前触发领域事件 | `ToolContext` 注入 `Option<Arc<HookRegistry>>` + `dispatch_hook` 辅助；任务/Worktree 工具接入 |
| 指令限制 | `MAX_INSTRUCTION_DIRS` 等 4 个常量硬编码在加载器，`MAX_TRACKED_INSTRUCTION_DIRS` 硬编码在 Driver | `InstructionSettings` + 5 个配置键，加载器读取可热更新设置 |
| Todo 限制 | `MAX_TODO_ITEMS`/内容/active form 长度硬编码 | `TodoSettings` + 3 个配置键 |
| 事件质量 | 缺乏权限拒绝、文件变化、通知、配置变更等可观测点 | 新增事件全部接入生产链路并配审计/测试；无触发点事件明确不造壳 |

## 3. Hook 事件扩展矩阵

新增事件与现有事件的顺序边界：

| 事件 | 触发位置 | payload | 触发前/后 | 阻断行为 |
|---|---|---|---|---|
| `PermissionDenied` | 策略 Deny、审批 Hook 阻断、用户拒绝/过期 | `PermissionPayload`（含 `reason`） | 权限阶段拒绝后、工具未执行 | 观察 + 附加上下文；不改变已有拒绝 |
| `InstructionsLoaded` | 每 turn 第一次看到某指令文件时 | `InstructionsPayload { file_path, memory_type, load_reason }` | 指令进入模型上下文前 | 可阻断模型步（按 HookOutcome 处理） |
| `FileChanged` | `write_file`/`edit_file`/`delete_file`/`move_file` 成功后 | `FileChangedPayload { path, previous_path, operation, tool, tool_use_id }` | 工具成功执行后 | 观察 + 附加上下文（不回滚副作用） |
| `Notification` | 后台任务/子代理/团队消息/Cron 通知投递前 | `NotificationPayload { kind, message, session_id }` | 写入注入消息前 | 观察 + 附加上下文（message 已由业务生成） |
| `PreModelSwitch` | 恢复策略自动 fallback 切换模型前 | `ModelSwitchPayload { from_model, to_model, reason, source }` | 切换前 | 可阻断：拒绝切换并保留原错误 |
| `PostModelSwitch` | 模型切换成功后 | 同上 | 切换后 | 观察 + 附加上下文 |
| `TaskCreated` | `task_create` 写库前 | `TaskPayload { task_id, subject, description, blocked_by }` | 创建前 | 可阻断，返回工具错误且不写库 |
| `TaskCompleted` | `task_update` 更新为 completed 前（CAS 校验后/更新前） | `TaskPayload`（含 task_id/subject/status/revision） | 完成前 | 可阻断，任务保持原状态 |
| `WorktreeCreate` | `create_worktree` 创建前 | `WorktreePayload { name, path, branch, task_id, discard_changes }` | 创建前 | 可阻断，不创建目录/分支 |
| `WorktreeRemove` | `remove_worktree` 删除前 | `WorktreePayload` | 删除前 | 可阻断，不删除 |
| `ConfigChange` | 配置热重载成功发布后 | `ConfigChangePayload { source, generation, restart_required }` | 发布后 | 观察 + 附加上下文（不宣称可回滚） |

### 3.1 顺序与语义约束

- `TaskCreated`/`TaskCompleted`/`WorktreeCreate`/`WorktreeRemove` 在副作用前执行：Hook 返回阻断时工具返回 `ToolError::HookBlocked(reason)`，不写数据库/不修改 Git；
- `PreModelSwitch` 阻断时恢复结果改为 `NotRecoverable`，模型不切换，原始错误继续向上返回；
- `FileChanged`/`ConfigChange`/`Notification` 不阻止已发生的副作用，仅观察/附加上下文；`ConfigChange` 不承诺回滚配置；
- `InstructionsLoaded` 以 turn 内 `emitted_instruction_paths: BTreeSet<String>` 去重；首次为 `session_start`，后续新目录为 `nested_traversal`；压缩恢复使用 `compact` 原因；
- 所有新增事件加入 `HookEvent::ALL`、`parse`/`as_str`、`HookPayload::match_value`、命令 Hook JSON 映射与 `AuditHook` 指标映射；
- `PermissionDenied` 复用 `PermissionPayload` 并新增 `reason` 字段；`is_tool_scoped` 包含该事件，matcher 匹配工具名。

## 4. Hook 策略配置与注册表行为

### 4.1 新配置键（hooks 分类共 8 条）

| 配置键 | 类型 | 默认值 | 校验范围 | 语义 |
|---|---|---|---|---|
| `hooks.enabled` | boolean | `true` | — | 总开关；`false` 时 `evaluate_async` 直接返回 `Continue`，不执行监听器/命令 Hook（含审计） |
| `hooks.parallel_listeners` | boolean | `true` | — | `true` 时阻塞监听器并发执行后按注册顺序聚合；`false` 时按注册顺序串行执行 |
| `hooks.max_background_tasks` | integer | `16` | `1..=256` | 同时运行的后台监听器/命令 Hook 任务上限；超限丢弃并记录 `hook.background.dropped` |

### 4.2 注册表实现

- `HookRegistry` 增加 `background_in_flight: Arc<AtomicUsize>`；`reserve_background_slot(max)` 使用 `fetch_update` CAS，成功后返回 RAII `BackgroundSlot`（Drop 递减），不持有跨 await 锁；
- `evaluate_async` 首先读取当前 `HooksSettings` 快照并检查 `enabled`；
- 阻塞监听器：`parallel_listeners=true` 使用 `join_all`；否则按注册顺序逐个 `dispatch_blocking`；两者都保持超时与 `listener_failure_mode`；
- 命令 Hook 的 `mode=background` 也受 `max_background_tasks` 约束（共享槽位计数）；
- 新增指标 `hook.background.dropped`；超限日志包含事件名与 listener 名称，不包含 payload 敏感内容。

## 5. 工具级 Hook 端口

为了避免领域工具直接构造 Hook 基础设施，在 `ToolContext` 增加可选端口：

```rust
pub struct ToolContext {
    // ...现有字段...
    /// 可选的 Hook 端口；由 ToolExecutor 注入，独立使用工具上下文时为 None。
    pub hooks: Option<Arc<HookRegistry>>,
}

impl ToolContext {
    pub fn with_hooks(mut self, hooks: Arc<HookRegistry>) -> Self { ... }
    pub async fn dispatch_hook(&self, event: HookEvent, payload: HookPayload) -> HookOutcome { ... }
}
```

- `DefaultToolExecutor::build_tool_context` 从 `deps.hooks` 注入；
- `dispatch_hook` 在 `hooks=None` 时返回 `HookOutcome::continue_()`，保证工具单元测试无需构造 HookRegistry；
- `ToolError` 新增 `HookBlocked(String)`，映射到工具错误结果（可恢复），不产生副作用；
- 任务/Worktree 工具在写库或 Git 操作前调用 `dispatch_hook`；只有显式 `Block` 才拒绝。

## 6. 配置抽取：Instructions 与 Todo

### 6.1 `InstructionSettings`（`instructions.*`）

| 配置键 | 类型 | 默认值 | 范围 | 原常量/用途 |
|---|---|---|---|---|
| `instructions.max_dirs` | integer | `8` | `1..=64` | `MAX_INSTRUCTION_DIRS`，向上目录检索上限 |
| `instructions.max_file_bytes` | integer | `65536` | `1024..=1048576` | `MAX_INSTRUCTION_FILE_BYTES` |
| `instructions.max_total_bytes` | integer | `131072` | `1024..=4194304` | `MAX_INSTRUCTION_TOTAL_BYTES` |
| `instructions.max_cached_workspaces` | integer | `16` | `1..=256` | `MAX_CACHED_WORKSPACES`，加载器 LRU 缓存容量 |
| `instructions.max_tracked_dirs` | integer | `16` | `1..=64` | `MAX_TRACKED_INSTRUCTION_DIRS`，turn 内按需目录上限 |

### 6.3 `WorktreeSettings`（`worktree.*`）

| 配置键 | 类型 | 默认值 | 范围 | 原常量/用途 |
|---|---|---|---|---|
| `worktree.git_timeout_ms` | duration_ms | `60000` | `1000..=600000` | `GitCliWorktree` 外部 git 命令超时 |
| `worktree.gh_timeout_ms` | duration_ms | `60000` | `1000..=600000` | `GhCliPullRequestProvider` 外部 gh 命令超时 |

实现要点：

- `InstructionSettings` 放在 `harness/context/settings.rs` 并通过 `HarnessSettings.instructions` 注入；`validate()` 校验范围；
- `FileProjectInstructionsLoader` 持有 `Option<Arc<dyn SettingsProvider>>`，每次 `load_inner` 读取当前快照（支持热重载）；`with_limits` 供无设置环境使用默认值；
- `Harness::new` 构建 `LoopRuntime` 时将 `settings` provider 注入默认加载器；
- `tool_step` 使用 `state.settings.instructions.max_tracked_dirs` 替代硬编码 `MAX_TRACKED_INSTRUCTION_DIRS`。

### 6.2 `TodoSettings`（`todo.*`）

| 配置键 | 类型 | 默认值 | 范围 | 原常量/用途 |
|---|---|---|---|---|
| `todo.max_items` | integer | `100` | `1..=1000` | `MAX_TODO_ITEMS` |
| `todo.max_content_chars` | usize | `500` | `1..=10000` | `MAX_TODO_CONTENT_CHARS` |
| `todo.max_active_form_chars` | usize | `200` | `1..=200` | `MAX_TODO_ACTIVE_FORM_CHARS`（与既有工具 schema 保持一致） |

实现要点：

- `TodoSettings` 放入 `harness/todo/settings.rs` 并通过 `HarnessSettings.todo` 注入；`todo_write` 工具从 `context.settings.todo` 读取限制；
- 默认值与原常量一致，确保现有会话/测试行为不变。

## 7. 事件接线明细

### 7.1 `PermissionDenied`

- `prepare.rs`：策略 `Deny` 生成拒绝记录前派发，`reason = decision.reason`；
- `approve.rs`：`PermissionRequest` Hook 阻断、用户 `Deny`、审批过期时派发；
- 观察结果不改变既有拒绝；`PermissionPayload.reason` 写入命令 JSON `reason`。

### 7.2 `FileChanged`

- `execute.rs::run_with_hooks` 成功路径后根据工具名与参数构造 payload：
  - `write_file` → operation `add/overwrite`? 统一 `write`（payload `operation="write"`，具体是否覆盖以工具输出为准；本轮不额外读文件系统）；
  - `edit_file` → `edit`；`delete_file` → `delete`；`move_file` → `move` + `previous_path=from`；
- 只对内置文件工具触发；外部自定义工具不猜测其文件语义；路径为工具参数中的原始工作区相对路径；
- 派发在 `PostToolUse` 后，结果只保留 `additional_context`，不回滚文件。

### 7.3 `InstructionsLoaded`

- `prepare_model_context` 在 `load_model_context` 后调用 `emit_instructions_loaded(state, &context.instructions, reason)`；
- `LoopState` 增加 `emitted_instruction_paths: BTreeSet<String>`；
- 每个新文件一次事件；`memory_type`：路径位于用户 `.opencreative` 目录返回 `User`，否则 `Project`；`load_reason`：`session_start`（首次）/`nested_traversal`/`compact`；
- `HookOutcome` 的附加上下文合并入 `state.hook_context`；阻断返回 `HarnessError::HookBlocked`。

### 7.4 `Notification`

- `background/notification.rs::deliver`：后台任务终态消息写入前派发 `kind="background_task"`；
- `subagent/notification.rs::deliver`：后台子代理完成消息写入前派发 `kind="subagent"`；
- `team/delivery.rs::append_lead_prompt`：团队消息写入前派发 `kind="team_message"`；
- `cron/scheduler/execution.rs`：Cron 注入 turn 前派发 `kind="cron"`；
- Notification 只观察，不阻止已生成的业务通知（message 内容由现有业务决定），附加上下文进入 `HookOutcome` 但当前这些注入路径不消费 Hook 上下文（记录日志/可观测；后续 UI 可订阅命令 Hook 输出）。

### 7.5 `PreModelSwitch` / `PostModelSwitch`

- `driver/recovery_step.rs` 的 `RecoveryAction::SwitchModel` 分支：
  1. 读取 `from_model` 与目标模型；
  2. 派发 `PreModelSwitch`；若 Block 则返回 `RecoveryOutcome::NotRecoverable`（不切换）；
  3. `state.recovery.switch_model(model.clone())`；
  4. 派发 `PostModelSwitch`（忽略 Block，仅观察）。

### 7.6 `TaskCreated` / `TaskCompleted` / `WorktreeCreate` / `WorktreeRemove`

- 通过 `ToolContext::dispatch_hook` 在工具副作用前派发；
- `TaskCreateTool`：校验参数与依赖后、`tasks.create` 前派发 `TaskCreated`（`task_id=None`）；
- `TaskUpdateTool`：解析 status=completed 后、`update_status` 前用 `tasks.get` 读取 subject/description（找不到则由 CAS 报错）并派发 `TaskCompleted`；
- `CreateWorktreeTool`：校验 name 后、`manager.create` 前派发 `WorktreeCreate`；
- `RemoveWorktreeTool`：校验 name 后、`manager.remove` 前派发 `WorktreeRemove`（`path=None`，因删除前未读取记录；若需要路径可先 list，但会增加额外 IO，保持轻量）；
- 任一返回 Block 时映射 `ToolError::HookBlocked`，不执行后续副作用。

### 7.7 `ConfigChange`

- `RuntimeSettingsReloader` 持有 `Arc<HookRegistry>`（由 `CoreService` 组合根注入）；
- 在 `self.settings.replace(settings)` 成功后、`finish_success` 前派发 `ConfigChange`，payload `source="reload"`、`generation`、`restart_required` 布尔；
- 观察事件；派发失败不阻止重载（记录 warn），避免配置热更新被 Hook 故障拖垮。

## 8. 配置键与种子总览

- hooks 分类：原有 5 条 + 新增 3 条 = 8 条；
- instructions 分类：5 条；
- todo 分类：3 条；
- 配置总数：191 → 201；
- 所有新 key 在 `config_system/constants.rs` 定义并 re-export，`seeds/{hooks,instructions,todo}.rs` 提供类型/默认值/约束，`runtime_config/resolver` 读取并校验，`HarnessSettings::validate()` 双重校验；`LiveSettings` 热替换后下一次读取生效。

## 9. 测试与验收

- 白盒：`src/testing/hooks.rs`（全部 37 事件上下文构造、enabled/parallel/background 上限、end_active_sessions）、`src/testing/tool_scheduling.rs`；
- 配置：`tests/hook_config.rs`（8 条种子/默认/覆盖/非法值）、新增 `tests/instructions_todo_config.rs`（8 条种子/默认/覆盖/范围）；
- 事件接线：
  - `tests/hook_event_wiring.rs`：PermissionDenied（策略拒绝/审批拒绝）、InstructionsLoaded（首次/嵌套）、FileChanged（write/move，成功才触发）、Notification（后台完成）、PreModelSwitch（阻断/放行）、ConfigChange（reload）及 payload JSON 字段；
  - `tests/tasks.rs`/`tests/worktree_tools.rs` 或新测试：TaskCreated/TaskCompleted/WorktreeCreate/WorktreeRemove 阻断不产生副作用；
  - `tests/hook_config.rs`：`parallel_listeners=false` 顺序、`max_background_tasks=1` 丢弃第二个、`enabled=false` 跳过；
- 回归：全量 `cargo xtask check` 通过；无 schema 变更（`cargo xtask schema --check`）。

## 10. 影响范围与迁移

- 修改 `HookEvent::ALL` 长度与所有 `match`（`event.rs`、`context.rs`、`payload/mod.rs`、`payload/json.rs`、`registry.rs` AuditHook、测试工具）；
- `HooksSettings` 新增 3 个字段；`HooksSettings` JSON 结构与 seeds 同步更新；
- `HarnessSettings` 新增 `instructions`、`todo` 子结构；所有构造 `HarnessSettings { ... }` 的测试已使用 `..Default::default()`，若无则同步修复；
- `ToolContext` 新增 `hooks` 字段与 `dispatch_hook` 方法；`ToolContext::new` 默认 `None`，不破坏独立工具测试；
- 配置总数 199；无协议/数据库 schema 变更；不回填旧配置（0.x 直接使用默认值/新键）。
