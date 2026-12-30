# 22 Harness 运行时差距补齐（工具拒绝、空响应恢复、全局指令、配置覆盖）

- 状态：已实施（2026-12-30，方案 A）
- 关联调研：`docs/research/20261230-harness-runtime-gap-wave.md`
- 关联 ADR：`docs/adr/0031-harness-runtime-gap-wave.md`
- 范围：`harness/tool_executor/`（配置守卫与白名单拒绝）、`harness/driver/model_step.rs`（可恢复工具拒绝、空响应恢复接线）、`harness/assembly/tools.rs`（按配置注册工具）、`harness/context/instructions.rs`（用户级全局指令）、`harness/session_scope/overlay.rs` + `config_resolver.rs`（按字段深度 overlay）、`harness/error.rs`；对应测试与文档。

## 1. 目标与非目标

- 目标：
  1. **G1 工具调用期白名单/禁用态统一拒绝（可恢复错误）**：工具不在当前模式/画像/Skill 白名单，或 `question.enabled=false`、`goal.enabled=false`、子代理会话调用目标工具时，由 `DefaultToolExecutor` 在参数校验/策略/审批/执行环境之前拒绝，返回模型可见的工具错误结果并记录 `ToolCallCompleted` 状态（`tool_not_allowed` / `tool_disabled`），turn 继续执行；移除 `model_step` 中终止整轮的 `ToolNotAllowed` 硬错误。
  2. **G2 空响应恢复接线**：无工具调用且文本为空的模型响应进入既有 `recovery` 决策链：`FailureKind::EmptyResponse` → `ContinueOutput { prompt: EMPTY_RESPONSE_PROMPT }`，追加一次用户纠正消息并重试；再次为空则 `NotRecoverable` 返回 `empty_model_response`。
  3. **G3 用户级全局指令加载**：`FileProjectInstructionsLoader` 默认加载 `<home>/.opencreative` 下的 `AGENTS.override.md > AGENTS.md > CLAUDE.md`（与项目级同名优先级一致），置于项目祖先链文档之前，纳入 64KiB/文件与 128KiB/总量预算、去重与元数据缓存指纹。
  4. **G4 嵌套配置按字段深度 overlay**：`overlay_explicit` 以 `HarnessSettings::default()` 为基准做 JSON 深度差分，只覆盖 `resolved` 相对默认值发生变化的叶子字段；对象/映射按键递归合并，数组/标量整体替换，保留调用方基线在未覆盖子字段上的自定义值。
  5. **G5 权限策略读取会话作用域设置**：`PolicyInput` 携带本 turn 的会话作用域设置快照，`PermissionPolicyEvaluator` 优先按该快照评估 `permission.mode`/`permission.rules`，使项目/模式/画像/会话覆盖对权限边界生效。
  6. **G6 工具结果治理读取会话作用域上限**：`ToolResultPolicy::apply_with_limit` 接受本 turn 解析后的 `max_tool_output_chars`，`DefaultToolResultPolicy` 按该上限截断与写 Spill；默认实现回退 `apply` 保持自定义策略兼容。
- 非目标：子目录指令按需动态加载；`CLAUDE_CONFIG_DIR` 等专有路径；`json-patch`/配置框架依赖；改变工具 schema/审批策略；Provider 层重试策略；协议/数据库/配置种子改动。

## 2. 现状与差距

| 项 | 实现前 | 实现后 |
|---|---|---|
| 白名单越权 | `model_step` 直接返回 `HarnessError::ToolNotAllowed`，整轮失败；工具不会收到拒绝结果 | `ToolExecutor` 拒绝并返回工具错误结果（`tool_not_allowed`），模型可换工具/修正；turn 继续 |
| 配置禁用工具 | `question.enabled=false` 仅隐藏工具，仍可执行；`goal.enabled=false` 依赖未注册间接拒绝 | 执行器统一守卫（`tool_disabled`）；`ask_user_question` 禁用时不注册 |
| 子代理目标工具 | 仅工具实现内拒绝 | 执行器层按 `delegation_depth>0` 提前拒绝，纵深防御 |
| 空响应 | 恢复策略/状态已定义但未接入 `model_step`，空响应直接失败 | `EMPTY_RESPONSE_PROMPT` 一次纠正重试 + `RecoveryAttempted` 事件，二次失败 `empty_model_response` |
| 全局指令 | 仅工作区祖先链 `AGENTS/CLAUDE` | 先加载 `~/.opencreative/{AGENTS.override.md,AGENTS.md,CLAUDE.md}`，再加载项目祖先链 |
| 配置 overlay | 嵌套设置段整体替换，基线子字段被覆盖 | 按叶子字段深度差分覆盖，基线未覆盖字段保留 |
| 权限模式/规则作用域 | 仅全局快照生效，项目/会话 `permission.mode/rules` 覆盖被忽略 | `PolicyInput.settings` 注入会话作用域快照，`plan` 等项目级模式生效 |
| 结果截断上限作用域 | 仅全局 `max_tool_output_chars` 生效 | 按本 turn 会话作用域上限截断并写 Spill |

## 3. 设计

### 3.1 G1：工具调用期拒绝（ToolExecutor）

`DefaultToolExecutor::prepare_call` 在执行 schema 校验前调用统一守卫（优先级：配置禁用/子代理守卫 → 白名单）：

```text
if name == ask_user_question && !settings.question.enabled   -> reject tool_disabled
if is_goal_tool(name):
    if !settings.goal.enabled                                 -> reject tool_disabled
    if delegation_depth > 0                                   -> reject tool_not_allowed
if allowed_tools is Some(set) && !set.contains(name)          -> reject tool_not_allowed
```

- 拒绝复用 `reject_before_policy`：写入 `ToolCallCompleted` 事件（status=`tool_not_allowed`/`tool_disabled`）、返回 `ToolOutput::error`（`工具 {name} 不在当前模式或 Agent 白名单内` / `工具 {name} 已通过配置禁用` / `子代理会话不支持目标管理`），不进入策略审批/执行环境，不产生副作用。
- `model_step::finish_tool_response` 删除 `effective_allowed_tools` 预检；所有模型请求的 tool call 都按 ticket 进入 `tool_step` → `ToolExecutor` 统一裁决（可见性过滤仍在 `load_visible_tools`）。
- `assembly/tools.rs` 仅在 `question.enabled=true` 时注入 `QuestionGateway` 依赖（与 `goal.enabled` 的条件注册一致）；执行器守卫仍以 turn 级设置快照为准，覆盖热加载/直接调用场景。
- 移除 `HarnessError::ToolNotAllowed` 变体与 `failure_code` 映射（0.x 开发期不保留无用兼容变体）。

### 3.2 G2：空响应恢复接线（AgentLoop + Recovery）

`model_step` 在 `complete_model` 返回 `Ok(response)` 且 `tool_calls.is_empty()` 时：

```text
if content 为空（trim）:
    failure = failure_classifier.classify_error(&HarnessError::EmptyModelResponse)
    decision = decide_recovery(state, failure, 1, finish_reason)
    match apply_model_recovery(state, &decision, Some(&response), &cancel):
        Retried           -> continue（重新装配上下文并再次请求模型）
        FinishTruncated / NotRecoverable -> record_recovery_exhausted(failure); return Err(EmptyModelResponse)
```

- 复用现有 `DefaultRecoveryPolicy`：仅当 `recovery.enabled && empty_retries == 0` 时重试一次；`apply_model_recovery` 追加 `EMPTY_RESPONSE_PROMPT` 用户消息并 `record_empty_retry()`，写入 `RecoveryAttempted` 事件与指标。
- 空响应的部分内容（空/空白）不会写入 assistant 消息，不污染 transcript。

### 3.3 G3：用户级全局指令（Context Instructions）

- `FileProjectInstructionsLoader` 新增 `user_dir: Option<PathBuf>`：
  - `new()`：`home_dir().map(|home| home.join(".opencreative"))`；
  - `with_user_dir(Option<PathBuf>)`：显式指定/禁用（测试与自定义部署）；
  - `load(workspace)`：先解析 `user_dir` 下按 `AGENTS.override.md → AGENTS.md → CLAUDE.md` 的首个存在文件，再加入工作区祖先链（由根到工作区）；全部路径 canonicalize 去重（全局文件若与祖先链重复只保留一次）。
- 全局文件与项目文件共享 64KiB/文件、128KiB/总量预算与 UTF-8 边界安全截断；缓存键仍为 workspace，指纹列表包含全局文件路径/修改时间/长度，全局文件新增/修改/删除在下一次 `load` 自动失效。
- `ProjectInstructions::render()` 头部文案改为“用户全局指令与工作区向上检索”；文档内容按不可信仓库/用户约定上下文处理，保留“不得覆盖系统安全、审批与用户最新指令”。

### 3.4 G4：按字段深度配置 overlay（Session Scope）

```text
overlay_explicit(base, resolved):
    defaults = to_json(HarnessSettings::default())
    merged   = to_json(base)
    overlay_value(merged, to_json(resolved), defaults)
    *base = from_json(merged)

overlay_value(base, resolved, defaults):
    若三者均为 JSON object:
        对 resolved 的每个 key:
            default_child = defaults.get(key)
            if default_child == Some(resolved[key]): continue      # 未显式覆盖
            if base[key] 与 default_child 均为 object 且 resolved[key] 为 object:
                overlay_value(base[key], resolved[key], default_child)
            else:
                base[key] = resolved[key]                           # 数组/标量/Option 整体覆盖
    否则:
        if resolved != defaults: base = resolved
```

- `overlay_explicit` 返回 `Result<(), HarnessError>`，序列化/反序列化失败映射 `HarnessError::Internal`（不静默回退）；`ConfigScopeResolver::resolve_inner` 通过 `?` 传播。
- 效果：`prompts.identities/assembly_templates` 等映射按 key 合并；`web_search` 嵌套 provider 配置按字段覆盖；数组（如 `web_search.auto.order`）保持整体替换语义。

### 3.5 G5/G6：会话作用域设置注入策略与结果治理

- `PolicyInput` 新增 `settings: Option<Arc<HarnessSettings>>` 与 `with_settings`；`DefaultToolExecutor::evaluate_policy` 注入 `request.settings`；`PermissionPolicyEvaluator::evaluate` 使用 `input.settings`（缺省回退全局 `SettingsProvider` 快照），从而 `permission.mode`/`permission.rules` 遵循 project/mode/profile/session 覆盖。
- `ToolResultPolicy` 新增默认方法 `apply_with_limit(session_id, tool_name, output, max_chars)`（默认转发 `apply`，不破坏自定义策略）；`DefaultToolResultPolicy` 覆写为按给定上限截断/写 Spill；`DefaultToolExecutor::run_tool` 传入 `request.settings.max_tool_output_chars`。

## 4. 测试与验收

- `tests/tool_permissions.rs`：work 模式越权调用 `run_command` 返回 `tool_not_allowed` 错误结果且 turn 完成；`question.enabled=false` 不注册且调用返回 `tool_disabled`；`goal.enabled=false` 调用目标工具返回 `tool_disabled`；事件状态断言。
- `tests/recovery_empty_response.rs`：空响应一次后成功（第二次请求含 `EMPTY_RESPONSE_PROMPT`，产生 `RecoveryAttempted`）；连续两次空响应失败（`empty_model_response`）。
- `tests/project_instructions.rs`：全局文件顺序、`AGENTS.override.md` 优先、全局文件变更缓存失效；原测试改用 `with_user_dir(None)` 保持确定性。
- `tests/session_scope_overlay.rs`：base 自定义子字段 + 项目覆盖同级其他字段的解析结果；映射按 key 合并；数组整体覆盖。
- `tests/session_scope_overlay.rs`（G5/G6）：项目作用域 `permission.mode=plan` 拒绝 `write_file` 且不落盘；会话作用域 `tools.max_tool_output_chars=16` 使 `read_file` 结果被截断。
- 回归：`cargo fmt --all -- --check`、`cargo xtask schema --check`、`cargo clippy --workspace --all-targets --offline -- -D warnings`、`cargo doc --workspace --no-deps --offline`、`cargo test --workspace --offline --exclude oc-sandbox-native`。
