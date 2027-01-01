# ADR-0055：持久终端、ACP/Sidecar、事件触发与性能基准

- 状态：已接受（2027-01-01）
- 关联调研：`docs/research/20270101-pty-acp-sidecar-event-trigger-perf.md`
- 关联设计：`docs/design/harness/46-持久终端、ACP与Sidecar、事件触发与性能基准.md`

## 背景

`docs/design/harness/README.md` 尚待的非客户端长尾项为：持久 PTY 跨重启 supervisor/后台 PTY/多会话终端、ACP/Sidecar、Cron 事件触发、跨平台/内存峰值基准与夜间作业。此前大多数 Agent 能力已落地，但这些属于独立端口/进程/协议边界，需要新增依赖与持久化模型。

## 决策

1. **持久终端**：新增 `TerminalSessionSupervisor` 端口与 `InProcessTerminalSessionSupervisor`；`OutputRing` 提供绝对游标有界缓冲；`TerminalDaemon`/`oc-pty-daemon` 独立持有会话，`DaemonTerminalSessionSupervisor` 支持 Core 重启后重连；`terminal.*` RPC 暴露管理面；CLI `--pty-daemon-endpoint` 启用守护模式。
2. **ACP**：采用官方 `agent-client-protocol = "3.6"`（features `stdio`），实现 v1 `initialize`/`session/new`/`session/prompt`/`session/cancel`；`oc-core` 提供 `run_acp_stdio`，`oc-cli acp` 子命令暴露给编辑器；不支持能力返回明确错误。
3. **Sidecar**：新增 `SidecarSupervisor` 端口与 `ProcessSidecarSupervisor`，行分隔 JSON-RPC 2.0、握手/请求超时、有界自动重启与优雅关闭；`sidecar.*` 4 项配置进入配置中心（配置总数 228→232）；`oc-sidecar-echo` 作为测试夹具。
4. **事件触发**：新增 `event_triggers` 表与仓储，`DefaultEventTriggerService` + `EventTriggerListener`（后台监听器）接入 Hook 事件；冷却 CAS 去重；命中后追加 `<event-trigger>` 用户消息并以 `WakeSource::Event` 唤醒会话；`event_trigger.list/create/delete` RPC 管理。
5. **性能基准**：扩展 Criterion 覆盖终端缓冲/cassette/词表选择；新增 Sysinfo 采样 RSS 的 `memory_peak` 基准；新增 `.github/workflows/nightly-perf.yml` 三平台夜间作业。

## 备选方案

- 自写 ACP 协议：官方 Rust SDK 已被 rig/grok/goose 采用，自写会重复协议栈，不采用。
- 全局分配器统计内存峰值：需要 `unsafe` GlobalAlloc 实现并受仓库 `forbid(unsafe_code)` 约束；改用 `sysinfo` 安全 API 采样 RSS。
- 事件触发使用内存注册表：重启丢失与冷却状态丢失，不采用。

## 后果

- 正面：非客户端长尾项全部闭环；ACP/Sidecar/终端/事件触发均为可替换端口并有测试；性能趋势可跨平台夜间观测。
- 风险/限制：守护进程模式需要显式端点配置才获得跨重启重附着；默认进程内终端随 Core 退出回收；ACP 暂不支持客户端 MCP 注入/audio/load_session；事件触发对高频事件需配置冷却避免递归；Sysinfo 峰值为采样近似。
