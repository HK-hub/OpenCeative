# 持久终端、ACP/Sidecar、事件触发与性能基准（第二批）调研与选型

- 日期：2027-01-01
- 范围：`oc-core` 持久 PTY 会话/守护进程、ACP v1 适配器、Sidecar 监督器、事件触发任务（Cron event triggers）、Criterion/Sysinfo 性能基准与 nightly 作业。
- 关联设计：`docs/design/harness/46-持久终端、ACP与Sidecar、事件触发与性能基准.md`；关联 ADR：`docs/adr/0055-pty-acp-sidecar-event-trigger-perf.md`

## 1. 问题与目标

`docs/design/harness/README.md` 的非客户端尚待项还剩：持久 PTY 跨重启 supervisor 与后台 PTY/多会话终端、ACP/Sidecar、Cron 事件触发、跨平台/内存峰值基准与夜间性能作业（更多厂商精确 tokenizer 在第一批已给出本地模型感知编码 + Provider 精确端口结论）。目标：复用参考 Agent 已验证的 crate 与协议，补齐上述能力并接入真实运行链路。

非目标：TUI/桌面端 UI 与终端流渲染；ACP 客户端注入 MCP 服务器与 audio 内容块；完整 ACP v2 草稿；独立 sidecar 插件市场。

## 2. 本地参考项目扫描（references/，2027-01-01）

| 项目 | 证据路径（提交） | 可借鉴点 | 结论 |
|---|---|---|---|
| rig | `references/rig/plugins/rig-acp`（`agent-client-protocol = "3.6", features=["stdio"]`、`Agent.builder().on_receive_request`、session/new、prompt、cancel）；`rig-acp/src/router.rs` | 官方 ACP Rust SDK 用法、stdio 行限制、会话路由与取消语义 | **采用**：ACP 直接复用 `agent-client-protocol 3.6`；不复制其 router/session 进程模型 |
| grok-build | `crates/codegen/xai-acp-lib`（`agent-client-protocol` unstable）、`xai-grok-shell/src/session/acp_session` | ACP 适配边界；不复制源码 | 参考 |
| goose | `crates/oi-kit-acp`（`agent-client-protocol`）、`crates/goose-acp-types` | ACP 类型映射与权限 | 参考 |
| opencode | `packages/cli-rs/crates/acp`、`packages/cli/src/acp` | ACP 会话与工具事件映射 | 参考 |
| codex | `codex-rs/core/src/unified_exec/{process_manager,process_state,output,async_watcher}.rs`；`codex-rs/windows-sandbox-rs`（Windows PTY/ConPTY 经验） | 后台进程输出保留、退出排空、进程管理 | 采用思路：持久会话输出有界缓冲与显式终止 |
| openclaude | `src/utils/tmuxSocket.ts`（外部终端复用）；`src/query.ts`（流式输出） | 外部终端会话复用与取消 | 参考 |
| cline | `sdk/packages/core/src/cron/{specs,runner,service,store}.ts`、`sdk/packages/shared/src/cron/cron-spec-types.ts` | `CronSpec` 事件触发、事件 ingress 的 dedupe/debounce/cooldown、运行记录 | **采用**：事件名匹配 + 冷却 CAS + 持久化触发规则 |
| minimax-code | `packages/agent-modules/cron/src/busy-queue.ts` | 会话终态事件触发 drain、忙碌队列语义 | 参考：事件触发经 `SessionRunner` doorbell 排队 |
| deepseek-harness | `packages/acp`、`packages/bundle/acp-app` | ACP 与 agent loop 解耦 | 参考（未复用其 TS 实现） |
| opencode/crush | `internal/acp` | ACP 与内部会话映射 | 参考 |
| rig / codex / qwen-code / gemini-cli | PTY/进程管理相关源码 | `portable-pty`、`vt100` 已验证（既有研究 `20261225-component-reuse-audit.md`） | 复用既有依赖 |

## 3. 网络检索记录（2027-01-01）

`web_search` 不可用；使用 `curl.exe` 与 GitHub API 核对：

| 来源 | URL | 状态 | 用途 |
|---|---|---|---|
| ACP 官网 | `https://agentclientprotocol.com/` | 000（抓取失败） | 记录失败，改用官方仓库与 crate |
| ACP 规范仓库 | `https://github.com/agentclientprotocol/agent-client-protocol` | 200；API 显示 stars 4980、pushed_at 2026-12-31 | 确认官方 SDK 活跃、仓库包含 `agent-client-protocol-schema` 与 `schema` |
| agent-client-protocol crate | crates.io/rsproxy 获取 `3.6.0` + `agent-client-protocol-schema 1.13.0` | 已下载并编译 | 官方 Rust SDK（v1 stable + v2 draft）；采用 v1 |
| RFC 8628 / RFC 8707 | 第一批已核对 | 200 | 设备码/资源指示符（第一批） |
| OpenTelemetry Logs | `https://opentelemetry.io/docs/specs/otel/logs/` | 200（第一批） | 第一批 OTLP logs |
| sysinfo crate | rsproxy 获取 `sysinfo 0.37.2` 文档源码 | 已下载并编译 | 安全 API 采样进程 RSS，避免 `unsafe` 全局分配器 |

外部 Agent 框架对比（按规则候选池）：rig-core 提供 Ports/Adapters 与 ACP 插件实证；AgentScope/OpenAI Agents SDK/PydanticAI/LangGraph/Mastra 均以自带 runtime 会话为主，未发现可直接嵌入 Rust 服务端管理的持久 PTY 守护进程或 ACP 官方 SDK 之外的必要组件；CrewAI/LlamaIndex/Haystack 与 Sidecar/PTY 监督无直接对应实现，排除。

## 4. 理论/标准映射

1. **Agent Client Protocol v1（官方 schema 1.13.0）**：JSON-RPC stdio、`initialize`、`session/new`、`session/prompt`、`session/cancel`、`session/update`；映射 `rpc/acp` 的请求/通知处理与取消传播。
2. **JSON-RPC 2.0**：请求 id 关联、错误码（`invalid_params`/`internal_error`）与通知；映射 Sidecar 帧协议与 ACP error 转换。
3. **RFC 8628/8707**（第一批）：OAuth 设备码与 resource 指示符。
4. **SEDA（Welsh, SOSP 2001, DOI 10.1145/502034.502057）**：阶段解耦与背压；映射终端输出有界环形缓冲与 Sidecar 有界请求/重启策略。
5. **SRE 实践（Google SRE Workbook，错误预算/发布工程）**：夜间基准趋势监控；映射 `nightly-perf.yml` 产物留存 30 天与跨平台矩阵。

## 5. 组件成熟度与选择

| 能力 | 候选 | 选择 | 理由 |
|---|---|---|---|
| ACP 协议 | 官方 `agent-client-protocol 3.6`（rig/grok/goose 采用） vs 自写 JSON-RPC | 官方 crate | 避免自写协议栈；v1 stable，API 与本项目 v1 语义匹配；v2 为 draft 不启用 |
| PTY | `portable-pty 0.9.0` + `vt100 0.18.1`（既有） | 复用 | 参考 Agent 已验证；新增仅会话编排/守护进程 |
| Sidecar 进程 | `tokio::process` + 行分隔 JSON-RPC | 复用 | 无成熟通用 sidecar supervisor crate；协议薄，复用现有 IPC 语义与 `tokio-util` LinesCodec |
| 事件触发 | 复用 `HookRegistry` 事件总线 + SeaORM 新表 `event_triggers` + `SessionRunner` doorbell | 采用 | 与 Cline `event` 触发语义一致；不引入调度框架 |
| 内存基准 | `sysinfo 0.37.2`（安全 API）+ `std::thread` 采样 RSS | 采用 | 跨平台、无 `unsafe`、避免全局分配器污染 |
| 微基准 | `criterion 0.8.2`（既有） | 扩展 | 既有项目基线 |

## 6. 方案选项

| 方案 | 描述 | 结论 |
|---|---|---|
| A（推荐） | 进程内监督器为默认；独立 `oc-pty-daemon` 承载跨重启会话，Core 通过 `DaemonTerminalSessionSupervisor` 重连；ACP 使用官方 crate；Sidecar 通用监督器 + 测试夹具二进制；事件触发持久化表 + Hook 后台监听器；Criterion 扩展 + Sysinfo 内存峰值 + nightly 多平台作业 | **采用** |
| B | 自写 ACP 协议与 PTY 守护协议 | 违背优先复用成熟 SDK 规则；不采用 |
| C | 事件触发仅内存态 | 重启丢失规则与冷却状态；不采用 |

- Default 模式无选项式 ask-user-question 工具；按规则记录后采用推荐方案 A。

## 7. 自我否定与风险

1. **终端守护进程与 Core 重启**：仅当 Core 以 `--pty-daemon-endpoint` / `OPENCREATIVE_PTY_DAEMON` 启动并使用守护进程模式时可跨重启重附着；默认进程内模式随 Core 退出回收所有会话（测试已覆盖多会话、游标、终止与守护重连）。守护进程协议不进入公开 `oc-protocol`，避免客户端强绑定内部端点。
2. **ACP 能力边界**：当前只实现初始化、新建会话、提示词、取消；`session/load` 不声明；客户端注入 MCP 服务器/附加目录/audio 返回可读错误，不静默忽略。
3. **Sidecar 重启重试**：仅在“确认未写入”（管道关闭）时重启并重试请求；对端已接收但未响应的请求不重放，避免副作用重复；重启次数受配置限制。
4. **事件触发循环**：监听器为后台模式，规则有冷却 CAS；对 `TurnStart` 等每轮事件应配置足够冷却时间；当前不做递归深度熔断（文档明示）。
5. **内存峰值采样**：Sysinfo 采样为 5ms 间隔近似值，不等于精确分配器峰值；用于跨提交趋势而非绝对上限。
