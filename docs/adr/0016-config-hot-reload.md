# ADR-0016：配置热加载到运行中 Harness

- 状态：已接受（2026-12-29）
- 日期：2026-12-29
- 决策者：OpenCreative 团队（选项工具在 Default 模式不可用，已记录并采用推荐方案 A）
- 取代：无（补全 H5 设计 14 的配置热加载与缓存刷新）

## 背景

`CoreService` 启动时将 `HarnessSettings` 冻结并注入 AgentLoop、ToolExecutor 及各运行时组件；`config.set`/`unset` 已与 `config_history`、`outbox_events(config.changed)` 同事务提交，Outbox dispatcher 与 `ConfigChangeNotifier` 也已落地，但运行中 Harness 仍使用启动快照，配置修改必须重启 Core 才生效。

设计 14 要求“运行中切换配置不改变正在执行的进程，下一次调用生效”，并明确由配置变更订阅端驱动热加载/缓存刷新。需要在不破坏运行中 turn、不引入配置不一致、不假装支持启动期结构变更的前提下，让后续 turn/工具调用读取新配置，并保留 CLI 启动覆盖（如 `--model`）。

## 备选方案

| 方案 | 说明 | 取舍 |
|---|---|---|
| A（推荐） | `SettingsProvider`/`LiveSettings`（`arc-swap` 原子快照）+ Outbox `config.changed` 驱动 `RuntimeSettingsReloader`；turn 开始快照、工具调用/注入 turn 读取当前代际；失败保留 last-good；显式报告需重启项 | 与 Crush/Codex/Grok 快照模式一致；覆盖完整且运行中 turn 一致；需要把各运行时依赖从 `Arc<HarnessSettings>` 改为 `Arc<dyn SettingsProvider>` |
| B | 每个新 turn 直接从配置中心重新解析临时设置 | 改动小但工具、注入 turn、手动压缩、后台/团队/子代理路径仍需各自解析，无法共享一致设置源 |
| C | 配置变更后重建整个 Harness/CoreService | 覆盖最全但会中断运行中 turn、丢失 turn registry/预算/订阅者/MCP 会话等内存态，违反“不改变正在执行的进程” |

## 决策

采用方案 A：

1. **设置端口与实现**：
   - `harness/settings/ports.rs`：`SettingsProvider`（`snapshot() -> Arc<HarnessSettings>`、`generation() -> u64`）；`HarnessSettings` 自身实现静态提供者（测试/固定配置）。
   - `harness/settings/live.rs`：`LiveSettings` 使用 `arc-swap = "=1.9.5"`（MIT OR Apache-2.0；Codex/Grok 已生产使用；旧公告 RUSTSEC-2020-0091 仅影响 `<1.1.0`）存不可变快照；`replace()` 先校验再原子替换并递增 generation，非法配置拒绝且保留旧值。
   - `harness/settings/derived.rs`：`TransformedSettings` 在每次 `snapshot()` 读取基础 provider 后应用纯变换，用于 Agent prompt override、子代理/teammate 预算收敛，派生视图随基础热更新。
   - `harness/settings/overrides.rs`：`SettingsOverrides` 保存启动期覆盖（当前仅 `default_model`），每次重载解析后最后应用，保证运行期覆盖优先级。
2. **重载编排（`runtime_config/reload/`）**：
   - `SettingsReloader` 端口 + `RuntimeSettingsReloader`：串行化（`tokio::sync::Mutex`）解析 `RuntimeConfig::resolve(config_resolver, EffectiveScope::default())`，应用 `SettingsOverrides` 并校验；计算 `RestartRequirements`（`provider`/`mcp`/`outbox`/`tool_registration`/`subagent_concurrency`）；成功后 `LiveSettings::replace`；失败记录 `last_error`、保留旧快照。
   - `ConfigReloadHandler` 实现 `OutboxHandler` 处理 `config.changed`，并在 Outbox 处理器顺序中位于 `ConfigChangeNotifier` 之前（先发布再广播，订阅者收到事件时读取到新代际）；解析/校验失败记录状态与 `config.reload.failed` 指标、告警日志并返回成功，避免 Outbox 重投风暴与重复广播（对齐 DeepSeek HMR 失败收敛、Codex/Qwen 保留旧状态）。
   - `CoreService::build` 创建 reloader 并把 handler 注册进 Outbox（与 `ConfigChangeNotifier` 同主题）；暴露 `reload_settings()`、`settings_reload_status()`、`current_settings()`；CLI `serve` 通过 `with_provider_and_runtime_config` 传入启动 `RuntimeConfig` 与 `SettingsOverrides` 作为重启项基线。
3. **运行时接线**：
   - `Harness.settings: Arc<LiveSettings>`；`Harness::new` 创建并校验，初始快照只用于启动期装配（工具注册开关、MCP/Outbox 固定配置等）。
   - `StateMachineAgentLoop`/`AgentLoopDeps`/`AgentBuildContext`/`ToolExecutorDeps`/`ToolResultPolicy`/`BackgroundRuntime`/`TeamRuntime`/`CronScheduler`/`SubagentManager` 改为 `Arc<dyn SettingsProvider>`。
   - 普通/注入 turn 在 `run_turn_internal` 开始时 `snapshot()` 一次并放入 `LoopState.settings`，本 turn 的模型、提示词、预算、上下文/压缩、记忆/技能、Stop Hook、工具并发全部使用该快照；`auto_compact`/`prompt_cache_enabled` 由快照门控，底层策略默认实现无条件构造，避免“初始关闭后永远无法开启”。
   - `ToolExecutor` 每次执行读取 `settings.snapshot()` 注入 `ToolContext`；结果治理上限读取当前快照；后台/团队/Cron/子代理/Cron 注入 turn 与通知读取当前快照，并保留其 prompt/预算 override 变换。
   - 手动 `session.compact` RPC 使用当前快照渲染压缩策略与计费模型。
4. **热/冷边界**：热重载覆盖 `HarnessSettings` 的运行期字段（见调研 §9 矩阵）；Provider 协议/base URL/凭据引用/弹性参数、MCP 配置、Outbox worker/dispatcher 参数、工具注册开关（`subagent.enabled`/`cron.enabled`/`team.enabled`/`worktree.enabled`/`skills.enabled`）与 `subagent.max_concurrent` 信号量容量属于启动期结构；`RestartRequirements` 相对启动基线计算，检测到变更后持续标记需重启（不因后续无关重载清除），直到进程重启或配置恢复为启动值；不改变这些配置的持久值。
5. **不新增配置键与协议**：配置总数保持 118，内置工具 47，`PROTOCOL_VERSION` 保持 `2026-12-28.1`，不新增表/列。

## 后果

- 收益：配置修改经 Outbox 审计后自动应用到后续 turn/工具调用；运行中 turn 保持旧快照；启动覆盖不丢失；重启项显式可见；无需重启即可调整模型、提示词、预算、压缩/上下文、工具上限、Web/记忆/技能预算、终端超时/shell、后台/团队/子代理/Cron 运行限制等。
- 成本/约束：设置读取从字段访问变为 `snapshot()` 调用（`Arc` 克隆/派生变换时克隆设置结构，量小）；`Harness.settings` 字段类型从 `Arc<HarnessSettings>` 变为 `Arc<LiveSettings>`，所有调用方同步更新；`AgentBuildContext`/`AgentLoopDeps`/`ToolExecutorDeps` 等端口签名破坏性演进（无兼容别名）；新增 `arc-swap` 依赖。
- 后续工作：`UnitOfWork`/`Projection`、按作用域为每会话解析 Harness 设置、Provider/MCP 热重建、工具动态注册/注销、配置 RPC 同步重载触发。

## 验证

- 白盒单元测试（`src/testing/settings_live.rs`）：generation 递增、非法替换保留旧值、静态/派生 provider、overrides 应用。
- 集成测试（`tests/config_hot_reload.rs`）：Outbox `config.changed` 驱动重载、新 turn 使用新模型、阻塞 Provider 验证 in-flight turn 使用旧快照、工具上限热更新、非法配置失败收敛、重启项分类、CLI 覆盖保留。
- 全量门禁：`cargo fmt --all`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`、`cargo xtask schema --check`、`cargo xtask check`。
