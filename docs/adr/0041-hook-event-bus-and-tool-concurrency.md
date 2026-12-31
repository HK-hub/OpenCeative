# ADR-0041：Hook 事件总线补齐与参数级工具并发安全

- 状态：已接受（2026-12-31，已实施）
- 日期：2026-12-31
- 决策者：OpenCreative 团队
- 调研：`docs/research/20261231-hook-config-concurrency.md`
- 设计：`docs/design/harness/32-hook事件总线与工具并发安全.md`
- 关联：扩展 ADR-0013/ADR-0025 的 Hook 体系，取代 `ToolSchedulingPolicy::allows_concurrent(&ToolSpec)` 的静态能力判定

## 背景

`e2eeb1a` 已将 Hook 升级为 26 事件、`EventListener` 同步/异步/后台监听器与命令 Hook 的命令总线，但仍存在三个落地断点：

1. `HooksSettings` 的 `max_context_chars`、`listener_timeout_ms`、`listener_failure_mode`、`stop_feedback_max_chars` 仅存在代码默认值，未进入数据库配置中心；`hooks.commands` resolver 仍把整个 JSON 值反序列化为 `HooksSettings`，与数组种子不一致；
2. `SessionEnd` 与 `HookRegistry::end_active_sessions` 未接入 Core/CLI 关闭流程；
3. 工具并发仅依据 `read_only && !mutating` 静态能力，`run_command` 即使执行 `grep`/`cat`/`tail` 也永远独占，自定义工具无法声明参数级并发安全。

同时需要重新评估缺口清单中提到的 `toolInit`/`step` 事件：本地与外部 Agent 证据（Claude Code、Codex、OpenClaude、Crush、OpenAI Agents SDK、PydanticAI、AgentScope、Rig）表明，事件应表达可操作的生命周期边界，而不是为每个内部步骤制造重复通知。

## 备选方案

1. **方案 A（采用）**：保留 26 事件总线；补齐 4 个 Hook 标量配置与种子，`hooks.commands` 直接解析 `Vec<HookCommandConfig>`；`CoreService::shutdown_hooks()` 接入 CLI 退出；`Tool` 增加 `concurrency_safe(&Value)`，`ToolSchedulingPolicy` 改为 `allows_concurrent(&dyn Tool, &Value)`；`run_command` 使用保守只读 allowlist。
2. **方案 B**：Hook 配置继续只用代码默认值；工具并发采用静态 `supports_parallel_tool_calls()`（Codex 风格）。改动小，但无法满足配置中心与 Bash 只读参数并发需求，拒绝。
3. **方案 C**：引入完整 shell AST（`tree-sitter-bash`）与 Rig `Touches` 资源脚印并发引擎。能力最强，但新增依赖、跨平台解析差异与全工具路径提取成本超出本轮，且当前策略/审批/沙箱仍是安全主边界；作为后续演进，不本轮采用。

## 决策

1. 保留 `e2eeb1a` 的 26 个 `HookEvent` 与 `EventListener` 模型；不新增 `ToolInit`/`StepStart`/`StepEnd`：工具就绪由 `SessionReady(tool_count)` 表达，模型/工具步骤由 `ModelResolved`/`Pre/PostModelRequest`/`Pre/PostToolUse`/`PostToolBatch` 表达，turn 终止由 `Stop`/`StopFailure`/`Interrupt` 表达。
2. 新增配置键 `hooks.max_context_chars`（默认 16000，1..=1_000_000）、`hooks.listener_timeout_ms`（默认 10000，1..=600_000）、`hooks.listener_failure_mode`（`continue` 默认/`block`）、`hooks.stop_feedback_max_chars`（默认 4000，1..=100_000）；种子写入单一 baseline；`resolve_hooks_settings` 直接解析 `Vec<HookCommandConfig>` 并读取标量，`HooksSettings::validate()` 负责边界校验。
3. `HooksSettings` 与命令 Hook 支持 `mode=blocking|background`；后台命令/监听器不参与决策，失败/超时只记录日志与指标；阻塞监听器超时按 `listener_failure_mode` 处理。
4. 新增 `HOOK_SESSION_END_REASON_SHUTDOWN` 与 `CoreService::shutdown_hooks()`；CLI 关闭顺序为停止 server/worker → `shutdown_mcp()` → `shutdown_hooks()` → `shutdown_telemetry()`；`SessionEnd` 为 best-effort 并按当前超时设置执行。
5. `Tool` 增加纯函数 `fn concurrency_safe(&self, arguments: &Value) -> bool`，默认返回 `capabilities.read_only && !capabilities.mutating`；`ToolSchedulingPolicy::allows_concurrent` 改为接收 `&dyn Tool` 与 `&Value`；Driver 参数 JSON 解析失败按独占处理；策略端口保留，未来可接入 Rig `Touches` 风格策略。
6. `RunCommandTool` 覆写参数级分类：`program` 模式仅允许裸 allowlist 可执行名；`command` 模式仅接受无引号/变量/操作符的简单只读命令；`pty`/`stdin`/未知语法/危险 flag 一律返回 `false`；静态风险/能力与策略审批不变，分类器不承担授权职责。
7. 不新增运行期外部依赖；继续使用现有 `tokio`/`futures-util`/`regex`/`serde_json`；不引入 `shell-words`/`shlex`/`tree-sitter-bash`；不保留旧调度接口/旧配置形状兼容。

## 后果

- Hook 配置可经数据库配置中心查询、覆盖与热重载；非法值在启动/重载时失败并保留上一代设置。
- 服务退出能够触发 `SessionEnd`，且不会阻塞 Telemetry 刷出；无活跃会话时为空操作。
- 连续只读工具（含 `run_command` 的 `grep`/`cat`/`tail` 等简单命令）可与相邻只读调用并发，写/命令/未知参数继续独占，结果和事件顺序保持请求顺序。
- `ToolSchedulingPolicy` 与 `Tool` trait 为内部破坏性变更，需同步所有调用方/测试；无协议/schema 变化。
- 本轮不覆盖复杂 shell 管道/脚本与路径级读写冲突；后续若需求增长，按 ADR 评估 `tree-sitter-bash` 与 `Touches` 策略。

## 验证

- 配置：`tests/hook_config.rs` 覆盖 5 条 hooks 种子、默认值、标量覆盖、`hooks.commands` 数组解析、非法 failure mode/超时拒绝与热重载。
- Hook：`src/testing/hooks.rs` 覆盖 `end_active_sessions` 与后台/超时语义；`tests/core_shutdown_hooks.rs` 通过命令 Hook 验证 Core 关闭触发 `SessionEnd`。
- 并发：`src/testing/tool_scheduling.rs` 覆盖默认/覆写策略；`tests/tool_concurrency.rs` 覆盖 `run_command` 正反例与无效参数；既有 `tests/tool_scheduling.rs` 回归。
- 门禁：fmt、clippy `-D warnings`、相关/全量测试、`cargo xtask schema --check`、`cargo xtask check`。
