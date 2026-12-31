# 32 Hook 事件总线、配置化与工具并发安全

- 状态：已审核并实施（2026-12-31，方案 A；用户明确要求继续剩余任务并按推荐方案落地，记录见调研文档）
- 关联调研：`docs/research/20261231-hook-config-concurrency.md`
- 关联 ADR：`docs/adr/0041-hook-event-bus-and-tool-concurrency.md`（已接受）
- 覆盖范围：`oc-core::harness::hooks`（事件/负载/监听器/注册表/命令 Hook/设置）、`harness::tools`（`Tool` 并发声明与 `run_command` 分类）、`harness::tool_executor`（调度策略）、`harness::driver`（事件接线与参数解析）、`config_system`/`runtime_config`/`migrations::seeds`、`rpc::service`、`oc-cli` 关闭流程、测试与文档。

## 1. 目标与非目标

### 目标

1. 保留 `e2eeb1a` 建立的 26 个 `HookEvent` 事件总线与 `EventListener` 端口，明确每个用户关心生命周期点的映射，避免重复事件；
2. 将 Hook 的 4 个可调标量参数纳入数据库配置中心（定义/种子/解析/校验/热重载），修正 `hooks.commands` 为 `Vec<HookCommandConfig>` 的解析契约并支持 `mode=blocking|background`；
3. 将 `SessionEnd` 接入 Core/CLI 关闭路径，使服务器退出时为活跃会话触发 Hook；
4. 为 `Tool` 增加参数感知的 `concurrency_safe(&Value)`，让 `ToolSchedulingPolicy` 基于工具与真实参数决定并发；为 `run_command` 提供保守只读命令分类；
5. 保持策略/审批/沙箱为安全主边界，工具并发分类不改变权限、审批与执行环境选择；
6. 保持 0.x 无内部兼容：直接替换调度接口与调用方，不保留旧 `allows_concurrent(&ToolSpec)` 或旧 Hook 设置形状。

### 非目标

- 不新增 `ToolInit`/`StepStart`/`StepEnd` 等重复事件（映射见第 3 节）；
- 不实现钩子执行记录持久化表、Hook 管理 RPC 或 UI 配置页面；
- 不实现 Rig `Touches` 级别的读/写路径脚印并发调度；
- 不引入完整 shell AST 解析（`tree-sitter-bash`）或将 `shell-words`/`shlex` 当作安全解析器；
- 不修改 `oc-protocol` DTO、`PROTOCOL_VERSION`（保持 `0.1.0`）或 Schema/TS 生成物。

## 2. 现状与差距

| 项 | 现状（`e2eeb1a`） | 本轮方案 |
|---|---|---|
| Hook 事件 | 26 个事件、类型化 payload、`EventListener` 同步/异步/后台、超时与失败策略已落地 | 保留事件集合；补齐事件映射文档与 `SessionEnd` 实际接线 |
| Hook 配置 | `HooksSettings` 仅 `commands` 进入种子；4 个标量仅有代码默认值；`hooks.commands` 按整个 `HooksSettings` 反序列化 | 新增 4 个配置键/种子/解析/校验；`hooks.commands` 直接解析 `Vec<HookCommandConfig>` |
| 会话结束 | `end_active_sessions` 存在但无生产调用方 | `CoreService::shutdown_hooks()` + CLI 退出顺序接入 |
| 工具并发 | `ToolSchedulingPolicy::allows_concurrent(&ToolSpec)` 仅看静态能力；`run_command` 永远独占 | `Tool::concurrency_safe(&Value)` + 策略接收 `&dyn Tool + &Value`；`run_command` 只读命令 allowlist |
| 事件粒度 | 可能被误认为缺少 `toolInit`/`step` 事件 | 明确映射：`SessionReady.tool_count`/`ModelResolved`+`Pre/PostModelRequest`+`Pre/PostToolUse`+`PostToolBatch`+`Stop*`；不制造重复事件 |

## 3. Hook 事件矩阵与语义映射

26 个事件分组如下（事件名、payload、触发点与结果语义以 `harness/hooks` 代码为准）：

| 生命周期 | 事件 | 关键 payload | 触发点/语义 |
|---|---|---|---|
| 会话 | `SessionStart`、`SessionReady`、`SessionEnd` | `SessionPayload`（source/reason/model/template/platform/shell/git_branch/git_dirty/tool_count） | 首个 turn 开始前、首次 turn 持久化后、服务关闭/会话结束时；`SessionReady.tool_count` 覆盖工具初始化就绪信息 |
| 环境/工作区 | `EnvironmentResolved`、`CwdChanged` | `EnvironmentPayload`（platform/shell/workspace/date/git_branch/git_dirty）、`CwdPayload` | 每个 turn 首次模型上下文准备时发一次环境快照；turn cwd 覆盖且不同于会话 cwd 时发 `CwdChanged` |
| 用户输入/turn | `UserPromptSubmit`、`TurnStart`、`Stop`、`StopFailure`、`Interrupt` | `UserPromptPayload`、`TurnPayload`、`StopPayload` | 提交前可阻断/注入；turn 持久化后发 `TurnStart`；正常结束/失败/取消分别触发三类终止事件 |
| 提示词/上下文 | `PromptAssemble`、`PromptAssembled`、`ContextReady` | `PromptPayload`、`ContextPayload` | 装配前后各一次，装配前可注入、装配后可观察/阻断；投影与必要压缩完成后发 `ContextReady` |
| 模型 | `ModelResolved`、`PreModelRequest`、`PostModelRequest`、`ModelRequestFailed` | `ModelPayload` | 每模型步解析 Provider/协议/模型/选择来源；请求前后与失败均可观察（前两事件可阻断） |
| 工具/权限 | `PreToolUse`、`PostToolUse`、`PostToolUseFailure`、`PostToolBatch`、`PermissionRequest` | `ToolPayload`、`ToolBatchPayload`、`PermissionPayload` | 工具参数校验后、策略前发 `PreToolUse`（可改写输入/允许/阻断）；执行后按成功/失败发 Post；一批全部完成后发一次 `PostToolBatch`；策略 Ask 时审批前发 `PermissionRequest` |
| 压缩 | `PreCompact`、`PostCompact` | `CompactPayload` | 自动/手动压缩前后；Pre 可阻断/注入，Post 携带 token/摘要/用量 |
| 子代理 | `SubagentStart`、`SubagentStop` | `SubagentPayload` | 子代理创建前与结束后；Start 可阻断/注入，Stop 可观察 |

### 3.1 为什么不新增 `ToolInit` 与 `Step*`

- **工具初始化**：内置工具在 `Harness` 装配期注册，动态 MCP 工具由 `ToolRegistry` 增量同步；当前没有“单个工具初始化需要用户 Hook 决策”的场景。`SessionReady` 已给出 `tool_count` 并处于首个模型步前，足以覆盖初始化就绪观察；未来若需要监听 MCP 目录变化，新增独立 `ToolsCatalogChanged` 事件优于伪造 `ToolInit`。
- **step/turn 事件**：`TurnStart` + `Stop/StopFailure/Interrupt` 已精确表达 turn 起止；模型步由 `ModelResolved`/`PreModelRequest`/`PostModelRequest`/`ModelRequestFailed` 表达，工具阶段由 `Pre/PostToolUse` 与 `PostToolBatch` 表达。新增 `StepStart/StepEnd` 会与已有事件重复触发，造成监听器重复副作用与不确定顺序，违反“事件必须可操作、可验证、不可重复通知”的原则。

### 3.2 执行与结果合并规则

- 阻塞监听器并发执行，注册顺序作为确定性聚合顺序；后台监听器在 Tokio 任务执行且结果不参与决策；
- 超时/失败策略来自 `HooksSettings.listener_failure_mode`（`continue` 默认 / `block` fail-closed）；
- 聚合规则：首个 `Block` 生效、否则 `Allow`、否则 `Continue`；附加上下文按 `[name]` 前缀合并并在 `max_context_chars` 截断；`updated_input`/`updated_output` 取最后一个非空值；
- 命令 Hook 复用同一结果合并规则；`mode=background` 的命令在后台任务执行，不阻塞主流程；
- `PostToolBatch` 只在一批工具全部完成并完成结果落库后触发一次；单工具的 `PostToolUse` 与并发批次的顺序由结果回放顺序保证可观测一致。

## 4. Hook 配置中心设计

### 4.1 配置键

| 配置键 | 类型 | 默认值 | 校验范围 | 说明 |
|---|---|---|---|---|
| `hooks.commands` | json (`Vec<HookCommandConfig>`) | `[]` | 数量 `<=32`、id 唯一/合法、事件合法、matcher 正则合法、argv 非空/上限、cwd 相对安全、env 键安全、timeout/output 上限 | 每个元素含 `mode: blocking|background`（默认 `blocking`） |
| `hooks.max_context_chars` | integer | `16000` | `1..=1_000_000` | 单条 Hook 附加上下文截断字符上限 |
| `hooks.listener_timeout_ms` | duration_ms | `10000` | `1..=600_000` | 单个进程内监听器/后台监听器单次事件超时 |
| `hooks.listener_failure_mode` | enum | `continue` | `continue` / `block` | 阻塞监听器超时后的策略；`block` 表示 fail-closed |
| `hooks.stop_feedback_max_chars` | integer | `4000` | `1..=100_000` | Stop Hook 反馈写入续跑消息前最大字符数 |

### 4.2 解析与热重载

`RuntimeConfig::resolve` 的 `resolve_hooks_settings` 执行：

1. 读取 `hooks.commands` 并直接反序列化为 `Vec<HookCommandConfig>`（不再把整个对象当成 `HooksSettings`）；
2. 读取 4 个标量配置并映射到 `HooksSettings`；
3. 调用 `HooksSettings::validate()`，失败返回 `RuntimeConfigError::InvalidValue`（带具体 key/原因）；
4. `LiveSettings` 原子替换 Snapshot；`HookRegistry` 每次 `evaluate_async` 读取当前 `HooksSettings` 快照，因此超时/失败模式/上下文字符上限对下一次事件即时生效。

启动时 `Harness::new` 已有 `settings.validate()`；配置中心种子在单一 baseline `seeds/hooks.rs` 中声明，保证 CLI/GUI/Agent Settings 可查询和覆盖。

## 5. SessionEnd 关闭生命周期

- `HookRegistry` 在每次事件分发时记录 `active_sessions: BTreeMap<session_id, cwd>`；
- 新增 `pub const HOOK_SESSION_END_REASON_SHUTDOWN: &str = "shutdown"`（`harness::hooks` 导出）与 `CoreService::shutdown_hooks()`，内部调用 `self.harness.hooks.end_active_sessions(HOOK_SESSION_END_REASON_SHUTDOWN).await`；
- CLI `serve` 收尾顺序：停止 server → 停止 Cron/Outbox worker → `shutdown_mcp()` → `shutdown_hooks()` → `shutdown_telemetry()`。Hook 在 Telemetry 关闭前执行，保证审计计数可被导出；
- `SessionEnd` 为 best-effort：每个事件仍受 `listener_timeout_ms`/命令 `timeout_ms` 限制；结束后清空 `active_sessions`，避免重复触发；没有活跃会话/无监听器时为空操作。

## 6. 工具并发安全设计

### 6.1 端口签名

```rust
pub trait Tool: Send + Sync {
    // ...现有方法...
    /// 当前参数下是否可与同批其他工具并发执行。
    /// 默认仅当静态能力为 read_only 且非 mutating 时为 true；
    /// 参数敏感工具（如 run_command）必须覆写并 fail-closed。
    fn concurrency_safe(&self, arguments: &serde_json::Value) -> bool {
        let capabilities = self.capabilities();
        capabilities.read_only && !capabilities.mutating
    }
}

pub trait ToolSchedulingPolicy: Send + Sync {
    fn max_concurrency(&self) -> usize;
    fn allows_concurrent(&self, tool: &dyn Tool, arguments: &serde_json::Value) -> bool;
}

impl ToolSchedulingPolicy for DefaultToolSchedulingPolicy {
    fn allows_concurrent(&self, tool: &dyn Tool, arguments: &serde_json::Value) -> bool {
        self.enabled && tool.concurrency_safe(arguments)
    }
}
```

- `Driver::allows_concurrency` 仅在工具调用参数可解析为 JSON 时调用策略；参数解析失败、工具不存在或策略返回 `false` 均按独占批次执行；
- 工具并发声明是纯函数，不得做 IO/加锁/读取环境变量；不得绕过 `ToolExecutor` 管线；
- 保留 `ToolSchedulingPolicy` 端口，后续接入 Rig 风格 `Touches` 路径脚印时可扩展新的策略实现，而不修改 Driver。

### 6.2 `run_command` 保守只读分类

`RunCommandTool::concurrency_safe(&Value)` 仅根据参数结构分类，不调用 `which`/文件系统：

1. 只接受 `mode` 缺省或 `pipe`；`pty` 返回 `false`；`stdin` 只要出现（无论内容）返回 `false`；
2. `program` 与 `command` 必须恰有一个；同时出现或都缺失返回 `false`；
3. `program` 模式：`program` 必须是**裸可执行名**（不含 `/`/`\`），去除大小写无关 `.exe` 后必须在只读命令 allowlist；`args` 必须是字符串数组；拒绝命令特定危险 flag；
4. `command` 模式：必须是简单单命令——不含控制字符、不含 shell 操作符/重定向/管道/变量/命令替换/引号/反斜杠/通配符/大括号/注释等字符（`|&;<>()$`、反引号、`'"\\*?[]{}~#!^%`），按 ASCII 空白切分后首 token 必须是裸 allowlist 命令；任何解析歧义返回 `false`；
5. 当前 allowlist：`grep`、`rg`、`cat`、`head`、`tail`、`wc`、`ls`、`pwd`、`which`、`file`、`stat`、`du`、`df`；
6. 命令特定拒绝：`rg` 拒绝 `--pre`/`--pre-glob`/`--hostname-bin`/`-z`/`--search-zip` 及其 `=` 形式；`git`/`find`/`xargs`/`sed`/`awk`/`python`/`node` 等不在 allowlist（默认拒绝）；
7. `RunCommandTool` 的静态 `risk=High`、`mutating/process` 能力保持不变；并发分类**不影响**策略 allow/ask/deny、审批与 Sandbox 解析。

### 6.3 平台与安全不变量

- 分类器对未知/非法参数一律返回 `false`，不尝试验证 cwd 路径（路径越界由 `ToolExecutor` 路径校验拒绝）；
- `command` 模式不解析引号与变量，避免 shell 分词差异；若未来需要支持复杂只读管道，先引入并审计 AST 解析器，不在本分类器上叠加正则；
- 并发批次结果严格按请求顺序回放，数据库单写者事务与事件顺序不因并发改变。

## 7. 并发、取消、恢复与可观测

- Hook 阻塞监听器并发受 `listener_timeout_ms` 限制；后台监听器不阻塞主流程，只记录完成/超时指标；
- `HookRegistry::evaluate_async` 每次读取当前设置快照，热重载不会撕裂单次事件；
- `SessionEnd` 触发使用当前配置的监听器超时/命令超时，进程退出不被无限阻塞；
- 工具并发批次在每批开始前检查取消令牌；`buffered` 保证并发上限和结果顺序；失败路径仍按 `apply_tool_result` 顺序落库；
- 指标：保留 `hook.*` 审计计数、`hook.listener.timeout`、`hook.background.completed`/`timeout`；不新增无消费方指标。

## 8. 扩展点与配置

- 新增 Hook 事件：在 `HookEvent` + `HookPayload` + `HookContext` 构造器 + 审计映射 + 测试上下文构造器中同步添加，禁止只加枚举不接线；
- 新增只读命令：只修改集中分类模块的 allowlist/危险 flag 表，并补充正反例测试；不把命令判断散落到 Driver；
- 后续 `Touches` 策略：可实现新的 `ToolSchedulingPolicy`，利用 `&dyn Tool` 获取更细的资源脚印；本轮不改变端口签名；
- 配置中心：新增 Hook 配置必须同步 `config_system/constants.rs`、`config_system/mod.rs`、`runtime_config/resolver`、`migrations/seeds/hooks.rs` 与配置测试。

## 9. 测试与验收

- 白盒：
  - `src/testing/hooks.rs`：`SessionEnd` 触发与清空、事件覆盖、超时/后台执行；
  - `src/testing/tool_scheduling.rs`：默认策略基于 `concurrency_safe`、覆写参数级声明、禁并发配置。
- 集成：
  - `tests/hook_config.rs`：5 条 hooks 种子、默认解析、标量覆盖、`hooks.commands` 数组、非法 failure mode/timeout 拒绝、热重载；
  - `tests/tool_concurrency.rs`：`Tool::concurrency_safe` 默认/覆写、`RunCommandTool` 只读命令正反例、无效 JSON/PTY/stdin/危险 flag 拒绝；
  - `tests/s20_hooks_lifecycle.rs` 或独立 `tests/core_shutdown_hooks.rs`：活跃会话退出触发 `SessionEnd`（通过命令 Hook 写标记文件，跨平台）；
  - 既有 `tests/tool_scheduling.rs`、`tests/s20_hooks_lifecycle.rs`、`tests/runtime_p2.rs`、`tests/config_center.rs`、`tests/runtime_config.rs` 回归。
- 门禁：`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --offline -- -D warnings`、相关测试、`cargo xtask schema --check`、`cargo xtask check`。

## 10. 影响范围与迁移

- `ToolSchedulingPolicy` 与 `Tool` trait 为内部 API，直接更新全部实现/测试，不保留旧签名；
- `HooksSettings` 现有 JSON 不再是 `hooks.commands` 的配置值形状；0.x 配置种子/文档统一为数组，测试覆盖直接解析；
- 配置项由 187 增至 191；无协议/schema 变更；
- 文档同步：`docs/design/harness/README.md`、`docs/standards/agent-verified-components.md`、ADR-0041 与本调研记录。
