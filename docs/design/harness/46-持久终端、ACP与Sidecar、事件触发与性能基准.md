# 46 持久终端、ACP 与 Sidecar、事件触发与性能基准

- 状态：已实施并验证（2027-01-01，方案 A；选项工具不可用，按规则记录后采用推荐方案）
- 关联调研：`docs/research/20270101-pty-acp-sidecar-event-trigger-perf.md`；关联 ADR：`docs/adr/0055-pty-acp-sidecar-event-trigger-perf.md`

## 1. 目标与非目标

补齐非客户端长尾项：

1. 持久终端会话：`harness/terminal_session/`（`TerminalSessionSupervisor` 端口、`InProcessTerminalSessionSupervisor`、`OutputRing`、`DaemonTerminalSessionSupervisor`、`TerminalDaemon`、`oc-pty-daemon` 二进制）+ `terminal.*` RPC；
2. ACP v1 适配器：`rpc/acp/` 基于官方 `agent-client-protocol 3.6`，CLI `opencreative-core acp` 通过 stdio 服务；
3. Sidecar 监督器：`harness/sidecar/`（配置/状态/错误、`SidecarSupervisor` 端口、`ProcessSidecarSupervisor`、`sidecar.*` 4 项配置中心种子）；
4. 事件触发：`harness/event_trigger/` + `event_triggers` 表 + `event_trigger.*` RPC + `WakeSource::Event`；
5. 性能基准：Criterion 扩展（终端环形缓冲、cassette 规范化、模型词表选择）、`memory_peak` 基准（Sysinfo RSS 采样）、`.github/workflows/nightly-perf.yml` 三平台夜间作业。

非目标：TUI/桌面 UI；ACP load_session、客户端 MCP 注入、audio；Sidecar 插件市场；精确分配器峰值。

## 2. 架构与依赖

- `oc-protocol`：新增终端会话与事件触发 RPC DTO/方法常量；`PROTOCOL_VERSION` 保持 `0.1.0`。
- `oc-core`：
  - `harness/terminal_session/`：会话 DTO/端口/环形缓冲/进程内监督器/守护协议/守护服务器/客户端；仅复用 `portable-pty`、`vt100`、`tokio-util::LinesCodec`、`base64`；
  - `rpc/acp/`：ACP server builder + 内容转换 + Core 后端；
  - `harness/sidecar/`：监督器端口、子进程实现、设置；
  - `harness/event_trigger/`：领域类型、服务端口、默认服务、Hook 后台监听器；
  - 持久化：`event_triggers` 表（baseline）、实体/Mapper/`EventTriggerRepository`/SQLite 实现，接入 `Repositories`。
- `oc-cli`：新增 `acp` 子命令与 `--pty-daemon-endpoint`（`OPENCREATIVE_PTY_DAEMON`）。
- 依赖：`agent-client-protocol = "3.6"`（oc-core）；`sysinfo = "0.37"`（仅 dev）。

## 3. 行为要点

### 3.1 持久终端

- `InProcessTerminalSessionSupervisor`：`MAX_TERMINAL_SESSIONS=16`，滚动缓冲取 `tools.command_pty_max_capture_bytes` 并钳制；输入队列满立即失败；默认 shell 经 `SystemShellResolver`；输出以绝对字节游标增量读取（`after_cursor`），游标早于缓冲起点标记 `truncated`；终止优先 Unix 进程组，Windows 关闭伪控制台。
- `TerminalDaemon`：独立进程持有监督器，本地端点仅当前用户可用（Unix socket `0600`、Windows 命名管道）；`oc-pty-daemon --endpoint` 入口；`DaemonTerminalSessionSupervisor::connect_or_spawn` 在 Core 重启后连接同一端点即可重附着存活会话。
- RPC：`terminal.list/spawn/write/read/resize/kill/remove`；写入单次上限 1MiB；输出 base64 编码。

### 3.2 ACP

- `run_acp_stdio(service)`：官方 `Agent.builder()` + `Stdio::new()`；`initialize`（协议版本回显 + `PromptCapabilities{image, embeddedContext}` + agentInfo）、`session/new`（创建/复用项目并创建 Core 会话，cwd 必须绝对路径且存在）、`session/prompt`（文本/资源链接/内嵌文本/图片/二进制资源转换；使用 `TurnRegistry` 获取取消信号并运行 `run_turn_with_attachments`；完成后发 `AgentMessageChunk` 通知；取消返回 `StopReason::Cancelled`）、`session/cancel`（调用 `TurnRegistry::cancel`）。
- 不支持项显式返回 `invalid_params`：客户端 MCP 服务器、additionalDirectories、audio；不声明 `load_session`。
- CLI `acp --database <path> [--model] [--base-url]` 装配 Provider 与 `CoreService` 后运行 ACP stdio。

### 3.3 Sidecar

- 握手：启动后发送 `initialize {protocolVersion:"0.1.0", clientInfo}`；超时/失败杀死进程并标记 `Failed`。
- 请求：行分隔 JSON-RPC 2.0，按 id 关联；超时不重试副作用请求；管道关闭（写失败）视为进程死亡，按 `sidecar.max_restarts` 与 `restart_backoff_ms` 重启并重试一次。
- 关闭：发送 `shutdown`、关闭 stdin、等待 3s 优雅退出后强杀。
- 配置中心：`sidecar.handshake_timeout_ms`(10000)、`sidecar.request_timeout_ms`(30000)、`sidecar.max_restarts`(3)、`sidecar.restart_backoff_ms`(250)，总数 228→232。

### 3.4 事件触发

- 表 `event_triggers(id, session_id→sessions cascade, name, event_name, prompt, cooldown_ms, enabled, last_fired_at_ms, created_at_ms, updated_at_ms)` + `(session_id,event_name)` 索引。
- `DefaultEventTriggerService`：校验内置 Hook 事件名（`HookEvent::parse` 规范化）、提示词/名称/冷却；单会话上限 32；Hook 后台监听器 `EventTriggerListener`（`ListenerMode::Background`）将事件交给服务；`claim_fire` 以 SQL 条件 CAS 推进 `last_fired_at_ms` 实现冷却去重；命中后追加 `<event-trigger ...>` 用户消息、写入 `WakeSource::Event` doorbell 并 `SessionRunner.request_wake`；`WakeSource::Event` 等待空闲后运行注入 turn。
- RPC：`event_trigger.list/create/delete`。

### 3.5 性能基准

- `benches/harness_hot_paths.rs` 新增 `terminal/ring_push_4kib`、`terminal/ring_read_cursor`、`cassette/canonicalize_request`、`tokenizer/model_encoding_for_model`。
- `benches/memory_peak.rs`：用 `sysinfo` 采样当前进程 RSS，输出 `baseline_bytes/peak_bytes/delta_bytes`，覆盖终端缓冲、分词器大文本、上下文预算规划。
- `.github/workflows/nightly-perf.yml`：每日 UTC 18:00 + 手动触发，Ubuntu/Windows/macOS 矩阵编译并运行两组基准，上传日志 30 天。

## 4. 测试与验收

- `tests/terminal_session.rs`：环形缓冲游标/截断、进程内后台 PTY、交互输入/缩放/终止、会话上限、终端 RPC、守护进程跨客户端重附着。
- `tests/sidecar_supervisor.rs`：配置校验、握手/请求/远程错误/关闭、崩溃后自动重启；`oc-sidecar-echo` 夹具二进制。
- `tests/event_trigger.rs`：规则校验、冷却去重、Hook 后台监听注入消息与唤醒。
- `oc-cli/tests/acp_stdio.rs`：真实二进制 ACP stdio initialize + session/new + 不存在会话错误。
- 既有全量门禁：`cargo xtask check`（schema/check、fmt、clippy、test、doc）与 `cargo test --workspace`。
