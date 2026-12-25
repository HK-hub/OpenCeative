# 调研：MCP 2026-07-28（无状态）与 Legacy 双代兼容及 SDK 选型

- 日期：2026-12-25
- 关联需求/设计：`docs/design/harness/09-扩展协议MCP与ACP.md`、`docs/design/harness/05-工具与执行系统.md`、`docs/standards/rust.md`（依赖复用与自研边界）
- 参考项目快照：`codex@c38deaad7415`、`pi@a6f957f279b5`、`goose@bdaead165409`、`opencode@b12e47f12dbd`、官方 Rust SDK `rmcp 3.17.0`（`modelcontextprotocol/rust-sdk`）
- 结论状态：已确认并实施（用户确认双代都要支持；优先复用官方/高 star SDK）

## 问题与约束

1. MCP 最新规范（2026-07-28，社区常称 2.0/stateless）与 Legacy（≤ 2025-11-25，1.x）**不是直接 wire-compatible 的两代协议**：前者移除了 `initialize` 握手与会话，改为 `server/discover`、每请求 `_meta` 与标准 HTTP 头；后者依赖 `initialize` + `notifications/initialized` 与 `Mcp-Session-Id`。
2. 用户要求两代协议**都要支持**，且不能做成残缺实现；`mcp.servers` 配置需支持 stdio 与 Streamable HTTP、凭据引用、静态请求头与协议模式选择。
3. 所有 MCP 工具必须进入统一 `ToolRegistry` → `ToolExecutor` 管线（Schema 校验、策略、审批、超时/取消、输出治理），不得绕过。
4. 研发规范要求：关键设计前调研 `references/` 主流项目；所有 Harness 组件边界必须通过 trait/port 抽象；优先复用官方/高 star 开源 SDK，不重复造轮子。
5. 测试必须集中聚合到 `tests/<domain>.rs` 与 `tests/common/`，不依赖真实外部网络或真实 MCP 服务器。

## 参考项目

| 项目 | 提交号 | 证据类型 | 重点文件 |
|---|---|---|---|
| Codex | `c38deaad7415` | 源码 + 测试 | `codex-rs/rmcp-client/src/protocol_mode.rs`、`codex-rs/rmcp-client/Cargo.toml`、`codex-rs/rmcp-client/tests/mcp_2026_discovery.rs`、`mcp_2026_mrtr.rs` |
| Pi | `a6f957f279b5` | 源码 + 测试 | `packages/mcp/src/client.ts`、`packages/mcp/src/protocol/{types,stateless,http-headers}.ts`、`packages/mcp/src/transports/streamable-http.ts`、`packages/mcp/test/{client,streamable-http,http-headers}.test.ts` |
| Goose | `bdaead165409` | 源码 + 依赖清单 | `Cargo.toml`（`rmcp = "3.9.0"`）、`crates/oi-kit-agent/Cargo.toml`（`client`/`transport-child-process`/`transport-streamable-http-client-reqwest`） |
| OpenCode | `b12e47f12dbd` | 源码 + 补丁 | `patches/@modelcontextprotocol%2Fclient@2.4.0.patch`、`packages/client/src/mcp.ts`、`packages/schema/src/mcp.ts` |
| 官方 `rmcp` | 3.17.0（crates.io，rsproxy 拉取） | SDK 源码 + 自带测试 | `src/model.rs`、`src/model/mrtr.rs`、`src/service/client.rs`、`src/transport/streamable_http_client.rs`、`src/transport/common/mcp_headers.rs` |

## 协议差异（读源码与规范核对）

| 维度 | Legacy（≤ 2025-11-25） | Stateless（2026-07-28） |
|---|---|---|
| 生命周期 | `initialize` 请求 + 服务端返回协议版本/能力 + 客户端发 `notifications/initialized` | 无握手：`server/discover` 返回 `supportedVersions`/`capabilities`/`ttlMs`/`cacheScope`/`_meta.serverInfo` |
| 请求元数据 | 无强制 `_meta` | 每个请求 `params._meta` 携带 `io.modelcontextprotocol/protocolVersion`、`clientInfo`、`clientCapabilities` |
| HTTP 会话 | `Mcp-Session-Id`、初始化后 GET SSE 流、关闭时 `DELETE` | 无会话；不建立 GET 流、不发 `DELETE`；即使服务端返回 session 头也忽略 |
| HTTP 标准头 | `Mcp-Protocol-Version` | 追加 `Mcp-Method`、`Mcp-Name`、`Mcp-Param-*`（`x-mcp-header` 注解；非 ASCII/控制字符用 `=?base64?...?=`） |
| 结果类型 | 普通结果对象 | 结果带 `resultType: complete \| input_required`（缺省按 `complete` 处理） |
| 多轮输入 | 服务端主动请求（sampling/elicitation/roots） | MRTR：`input_required` + `inputRequests` → 客户端回 `inputResponses` + 原样回传 `requestState` 重试 |
| 错误码 | JSON-RPC 标准错误码 | 新增 `-32020`（头与体不一致）、`-32021`（缺少客户端能力）、`-32022`（协议版本不支持，`data.supported`） |
| 版本协商 | `initialize` 回包选定版本 | `server/discover` 的 `supportedVersions` 与客户端偏好取交集；不兼容返回 `-32022` |

## 对比表

| 项目 | 实现机制 | 接口/数据流 | 失败模式 | 优点 | 代价 | 对 OpenCreative 的适配性 |
|---|---|---|---|---|---|---|
| Codex | `rmcp` 3.14.0（git rev `3a03a84`）；`McpProtocolMode::{Legacy,V20260728,DiscoverLocalStdio}` 映射到 `ClientLifecycleMode::Initialize` 或 `Auto { preferred_versions: [2026-07-28], legacy_version: Some(2025-06-18) }`；stdio 现代模式需显式 opt-in | 配置 → 生命周期模式 → `RunningService`；测试用 wiremock + stdio mock 覆盖 discover、MRTR、消息限额、会话恢复等边界 | 探测失败分类为 legacy/现代拒绝；会话过期自动重初始化；超时/取消映射 | 与官方 SDK 同步演进，双代兼容路径成熟，边界测试充分 | 依赖 git rev 锁定；日志与遥测层耦合较深 | 生命周期映射与测试矩阵可直接对照；OpenCreative 用 crates.io 精确版本 `=3.17.0` |
| Pi | 自建 `packages/mcp` 协议/传输层；`initializeOrDiscover` 先 `initialize`，被拒绝再 `server/discover`；`protocol/stateless.ts` 校验 `resultType`/discover；`http-headers.ts` 镜像 `Mcp-Method`/`Mcp-Name`/`Mcp-Param-*`；`client.ts` 自动回答 `inputRequests` 并重试 | `McpTransport` 抽象 → `McpClient`；stdio/HTTP/pipe 传输；结果 schema 校验、输出限额、OAuth 独立模块 | 拒绝/超时/无响应分别分类；MRTR 轮询重试；HTTP 头与体不一致返回 `-32020` | 协议细节验证充分（含 base64 头、MRTR），失败语义清晰 | 自研协议栈维护成本高，需跟随规范持续补齐 | 作为协议行为与测试用例的对照；OpenCreative 不复制其代码 |
| Goose | 使用 `rmcp` 3.9.0，feature 开启 `client`、`transport-child-process`、`transport-streamable-http-client-reqwest` 等；MCP 作为 provider/extension 能力接入 agent | 配置/扩展 → rmcp client → tool/prompt/resource 适配；`goose-acp` 等独立协议包 | 依赖 rmcp 错误分类；扩展层做权限/超时包装 | 直接复用官方 SDK，减少协议相关代码 | 版本较旧（3.9.0）；扩展模型与 OpenCreative 不同 | 验证“官方 SDK + 薄适配层”的路线可行 |
| OpenCode | 官方 TypeScript SDK（`@modelcontextprotocol/client` 2.4.0）+ 本地 patch；`packages/schema` 定义 MCP 配置/事件；`packages/client` 暴露 MCP 客户端能力 | 配置 schema → SDK client → 工具/权限管线；插件/桌面通过事件桥接 | SDK 错误透传 + 权限层拦截；patch 修复上游行为 | 复用官方 SDK，协议跟进快 | 依赖 patch 维持行为，存在上游漂移成本 | 说明“官方 SDK + 薄适配”是主流选择；Rust 侧对应 `rmcp` |
| 官方 `rmcp` 3.17.0 | 提供 `ProtocolVersion::{V_2026_07_28, LATEST_WITH_INITIALIZE=2025-11-25}`、`ClientLifecycleMode::{Initialize,Discover,Auto}`、`RunningService::call_tool` 自动 MRTR、`TokioChildProcess`、`StreamableHttpClientTransport`（SSE、会话恢复、重初始化、SEP-2243 标准头） | `ClientConfig` + `serve_with_lifecycle(transport, mode)` → `RunningService`；`peer().list_all_tools_with_max_pages` / `call_tool`；`Mcp-Session-Id`、`Mcp-Method`/`Mcp-Name`/`Mcp-Param-*`、`_meta` 注入由 SDK 完成 | 初始化错误分类（`NoCompatibleProtocolVersion`/`LegacyFallbackFailed`/`JsonRpcError`）；MRTR 轮次上限；会话过期自动恢复；SSE 大小/JSON 大小上限 | 官方 SDK，双代与 MRTR 完整，stdio/HTTP 传输齐全，错误码与版本常量集中 | 依赖较新（rust-version 1.88）；API 面较大，需要 port 隔离；默认 `Auto` 为 discover-first | **选中**：本项目用 `McpSession`/`McpSessionFactory` 隔离 `rmcp` 类型，仅实现配置映射、会话/工具缓存、错误分类与 `ToolRegistry` 适配 |

## 关键证据

- `references/codex/codex-rs/rmcp-client/src/protocol_mode.rs`：`McpProtocolMode::client_lifecycle()` 在 `Legacy` 与 `Auto { preferred_versions: [V_2026_07_28], legacy_version: Some(V_2025_06_18) }` 之间映射；`stdio_mode` 对现代 stdio 做显式 opt-in。
- `references/codex/codex-rs/rmcp-client/Cargo.toml`：`rmcp` 使用 git rev 固定 `=3.14.0`，开启 `client`、`transport-child-process`、`transport-streamable-http-client` 等 features。
- `references/codex/codex-rs/rmcp-client/tests/mcp_2026_discovery.rs`、`mcp_2026_mrtr.rs`：用 mock 断言 `server/discover` 结果结构、`_meta` 携带客户端信息、MRTR SSE 与 `inputResponses`/`requestState` 重试。
- `references/pi/packages/mcp/src/client.ts`：`initializeOrDiscover` 的“先 initialize 再 discover 回退”策略；`requestConnected` 处理 `input_required` 与 `inputResponses` 重试；`files` 中 `THIRD_PARTY_NOTICES/modelcontextprotocol-typescript-sdk.txt` 说明其协议层来源。
- `references/pi/packages/mcp/src/protocol/stateless.ts`：`resultType: input_required` 解析、`server/discover` 结果校验与 `-32020/-32021/-32022` 常量。
- `references/pi/packages/mcp/src/transports/streamable-http.ts`：现代协议无会话、`Mcp-Method`/`Mcp-Name` 头与响应流约束。
- `references/goose/Cargo.toml` 与 `crates/oi-kit-agent/Cargo.toml`：`rmcp = "3.9.0"` 与 client/stdio/Streamable HTTP features 的实际用法。
- `references/opencode/patches/@modelcontextprotocol%2Fclient@2.4.0.patch`、`packages/client/src/mcp.ts`：官方 TS SDK + 最小 patch 的接入方式。
- `rmcp 3.17.0`（本地 cargo registry）：`src/service/client.rs` 的 `ClientLifecycleMode` 与 `call_tool_with_mrtr_max_rounds`；`src/model/mrtr.rs` 的 `InputRequiredResult`/`InputRequest` 限制；`src/transport/streamable_http_client.rs` 的会话清理、现代协议无会话处理与重初始化；`src/transport/common/mcp_headers.rs` 的 `Mcp-Param-*` 与 base64 头值编码。

## 方案选项与推荐

1. **自研双代 JSON-RPC/握手/传输栈**（此前原型）：能完全掌控细节，但需自行实现版本协商、MRTR、SEP-2243 头、SSE 重连、会话恢复与双代错误分类，维护成本与回归风险高，且违反“优先复用成熟 SDK”规则。**不采纳**。
2. **仅支持 Legacy（1.x）**：实现最简，但不满足用户“2.0 与 1.0 都要支持”的要求，未来迁移需重写握手与元数据层。**不采纳**。
3. **引入官方 `rmcp 3.17.0`，以 `McpSession`/`McpSessionFactory` port 隔离**：SDK 负责协议与传输；本项目只做配置校验/映射（`McpHandshakeMode::{Auto,Modern,Legacy}` → `ClientLifecycleMode`）、会话缓存与惰性重连、错误分类、工具适配与注册。**采纳**。
4. **同时封装多个 Rust MCP SDK 或自建兼容层**：增加供应链、抽象与测试成本，官方 SDK 已覆盖所需协议版本与传输。**不采纳**。

推荐方案 3 的理由：官方 SDK 已覆盖 2026-07-28 与 Legacy 全部所需能力（含 MRTR、标准头、stdio 子进程、Streamable HTTP 会话恢复），能把项目代码集中在真正有差异化的 Harness 管线与策略/审批集成上；port 边界同时保证后续可替换实现与测试注入（`RmcpSession::connect_io` 内存双工流）。

## 用户确认

用户在对话中明确确认：

1. MCP 最新标准（2026-07-28，即常称 2.0/无状态版）与 1.x Legacy **都要支持**；
2. 优先复用高 star/官方开源 SDK、crate 与工具包，不重复造轮子，并将该原则写入研发规范；
3. 按文档完整实施，不能以 demo 或残缺实现交付。

（Default 模式下 `request_user_input` 工具不可用，决策以对话确认结果与本文记录为准。）

OpenCreative 落地决策：

- 依赖：workspace 固定 `rmcp = "=3.17.0"`（features：`client`、`transport-child-process`、`transport-streamable-http-client-reqwest`、`reqwest`）；`http = "1"` 用于静态头/凭据头构造。
- 抽象：`McpSession`（`info`/`list_tools`/`call_tool`/`close`）与 `McpSessionFactory` 为唯一对外 port；`RmcpSession`/`RmcpSessionFactory` 为默认适配器；`DefaultMcpClientManager` 实现会话缓存、工具缓存/刷新与重连策略；`McpToolAdapter` 注册为 `mcp__<server>__<tool>`。
- 协议模式：`McpHandshakeMode::Auto`（默认，`ClientLifecycleMode::Auto`：先 `server/discover`，旧服务器回退 `initialize`，legacy 版本 `2025-11-25`）、`Modern`（仅 `Discover`）、`Legacy`（仅 `Initialize`）。
- 传输：stdio 子进程（env/cwd、stderr 日志任务）与 Streamable HTTP（静态头、`credential_ref` 凭据解析；默认 `Authorization: Bearer` 或自定义头/前缀；不写明文凭据）。
- 安全：MCP 工具默认 `ApprovalRisk::Medium`，所有调用进入统一 `ToolExecutor` 管线；凭据解析失败映射为 `McpError::Auth`；请求/握手带超时，工具调用支持取消；工具调用失败不自动重试（非幂等），仅清理会话。
- 测试：`crates/oc-core/tests/mcp_client.rs` + `tests/common/mcp.rs` 覆盖 Legacy/Stateless 双代、Auto 回退、stdio 双工与 Streamable HTTP（含 `Mcp-Method`/`Mcp-Name`/`Mcp-Param-Region` base64 头、`Mcp-Session-Id`、GET/DELETE 清理）、MRTR、分页与缓存、错误映射、凭据注入/失败、配置校验/序列化往返与 turn 内审批端到端流程。

## 实现边界与不采纳项

- 不复制 Codex/Pi/Goose/OpenCode 的源码；只借鉴模式并用本项目类型与 `rmcp` 公共 API 实现。
- 不实现自研 JSON-RPC 帧/SSE/stdio 传输（原型的 `JsonRpcConnection`/`StdioMcpTransport` 已删除）。
- 不暴露 `rmcp` 类型到 Harness 之外：对外仅暴露 `McpSession`/`McpSessionFactory`/`DefaultMcpClientManager`/`McpToolAdapter` 与本项目 DTO/错误类型。
- 本轮不包含（后续批次按路线图实施）：Legacy `tools/list_changed` 与 2026-07-28 `subscriptions/listen` 自动刷新、资源/提示词适配、OAuth/企业托管认证、Tasks 扩展（`tasks/get` 等）轮询、stdio 退避重启/进程组清理、恶意输出与超大结果专项测试、ACP/Skills/Sidecar。
