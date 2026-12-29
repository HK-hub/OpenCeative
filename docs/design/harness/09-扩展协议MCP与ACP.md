# 09 扩展协议：MCP 与 ACP

> 状态：已审核（2026-12-25）

## 1. 目标与非目标

目标：把外部工具/资源/Agent/宿主接入统一为可替换扩展端口；v1 实现 MCP client（stdio + streamable HTTP），ACP 保留适配器后置；Skills 声明式；插件编译期；sidecar 受控协议。

非目标：v1 不做运行时动态 ABI 插件、WASM 插件运行时或嵌入式 JS；不自动信任任何外部 MCP server。

## 2. 主流对比

| 项目 | MCP/ACP 实现 | 架构模式 | 启示 |
|---|---|---|---|
| Codex | `codex-mcp`/`rmcp-client` + app-server MCP；`agent-message-board-mcp` | 客户端连接池、stdio/HTTP transport、应用协议分离 | 工具发现/调用/授权统一进入工具管线；协议层独立 |
| Grok Build | `xai-grok-mcp`（独立 crate，隔离 `rmcp` + `reqwest 0.13` 依赖与 OAuth 凭据库）+ `xai-acp-lib` | 依赖隔离 + 协议边界分层 | 用独立 crate 把 MCP 依赖版本与凭据存储隔离，避免污染主工作区依赖图；ACP 复用独立库 |
| Pi | `packages/mcp`（client/config/transport/oauth/result-schema/output-limit） | 配置驱动、OAuth、输出限制 | MCP 需要认证/输出限额/结果 schema 校验 |
| OpenCode | MCP 命令/客户端、MCP apps | 多客户端 server + MCP | MCP 是工具来源之一，不绕过权限 |
| DeepSeek Harness | `mcp`、`acp`、`sdk` 独立包；`sdk` 为 JSON-RPC | 能力族与协议适配分层 | 把 SDK/ACP/MCP 分别做成独立边界 |
| Claude Code | 插件、hooks、skills、MCP | 声明式扩展与事件钩子 | Skills 声明式注入上下文；进程内四阶段 Hooks（UserPromptSubmit/PreToolUse/PostToolUse/Stop）已落地（ADR-0013），命令/shell Hook 作为受控扩展点后续接入执行环境 |

## 3. 规范与依据

- Model Context Protocol 最新规范（当前查得 2026-07-28）：core 无状态，`server/discover` 取代 `initialize` 握手，Streamable HTTP 强制 `Mcp-Method`/`Mcp-Name` 头，插拔式传输；扩展（如 Tasks、MRTR、OAuth）按能力协商。2026-07-28 与 Legacy（≤ 2025-11-25）不是直接 wire-compatible 的两代协议，客户端必须同时支持并在连接时协商/降级，不能硬编码旧握手；
- Agent Client Protocol：Zed + 社区治理，JSON-RPC over stdio，流式 `session/update`、权限请求、会话恢复；v1 已发布，v2 为草稿（HTTP/WebSocket、多客户端、replay）——适配层需隔离版本差异；
- MCP 安全：工具描述与结果视为不可信输入；工具投毒、提示注入、权限提升、token 泄露风险必须由策略/审批/输出治理兜底；
- OWASP LLM Top 10：供应链、敏感信息泄露、过度代理。

## 4. 目标架构与接口

```text
ExtensionRegistry
  ├── CompileTimePlugin (oc-plugin-api)  → 工具/模式包/阶段钩子
  ├── SkillRepository (声明式 prompt/resources/permissions)
  ├── McpClientManager
  │     ├── McpSessionFactory → RmcpSession（rmcp：stdio | streamable HTTP；Legacy / 2026-07-28 / Auto）
  │     ├── McpToolAdapter → ToolRegistry（命名空间/前缀、schema 校验、输出限额）
  │     └── McpResourceAdapter / McpPromptAdapter（待补）
  ├── AcpAdapter (外部宿主/Agent 互操作)
  └── SidecarSupervisor (受控本地协议、生命周期、超时)
```

```rust
pub trait McpClientManager: Send + Sync {
    fn ensure_connected(&self, server: &str) -> McpFuture<'_, Result<(), McpError>>;
    fn list_tools(&self, server: &str) -> McpFuture<'_, Result<Vec<McpToolDescriptor>, McpError>>;
    fn call_tool(&self, server: &str, tool_name: &str, arguments: Value, cancel: CancelToken)
        -> McpFuture<'_, Result<McpToolCallResult, McpError>>;
}
/// 已建立的会话端口：隐藏 rmcp 具体类型，测试可注入内存双工 mock。
pub trait McpSession: Send + Sync {
    fn info(&self) -> McpConnectionInfo;
    fn list_tools(&self) -> McpFuture<'_, Result<Vec<McpToolDescriptor>, McpError>>;
    fn call_tool(&self, tool_name: String, arguments: Value, cancel: CancelToken)
        -> McpFuture<'_, Result<McpToolCallResult, McpError>>;
    fn close(&self) -> McpFuture<'_, Result<(), McpError>>;
}
/// 会话工厂端口：默认实现使用官方 rmcp 建立 stdio 子进程或 Streamable HTTP 连接。
pub trait McpSessionFactory: Send + Sync {
    fn connect(&self, config: &McpServerConfig) -> McpFuture<'_, Result<Arc<dyn McpSession>, McpError>>;
}
pub trait ExtensionRegistry: Send + Sync {
    fn register_provider(&self, provider: Arc<dyn CapabilityProvider>) -> Result<(), ExtensionError>;
    fn resolve(&self, capability: &CapabilityId) -> Option<Arc<dyn CapabilityProvider>>;
}
```

> 实现原则（2026-12-25）：协议帧、握手、2026-07-28 `_meta`/标准 HTTP 头、MRTR、SSE 与 stdio/HTTP 传输全部复用官方 Rust SDK `rmcp`；`McpSession`/`McpSessionFactory` 是本项目唯一的 MCP 抽象边界，隔离 SDK 类型以便替换与测试。

## 5. 生命周期、命名与安全算法

- **发现**：连接后按规范协商版本/能力，拉取 tools/resources/prompts；变化通知触发增量刷新与工具目录版本更新；
- **命名**：`mcp__<server>__<tool>` 或带稳定前缀；冲突检测；名称/描述/schema 规范化后大小上限；
- **工具进入统一管线**：MCP 工具经 `ToolRegistry` 注册，必须经过 schema 校验、策略、审批、超时/取消、输出截断/spill，不允许绕过；
- **进程隔离**：stdio 子进程由 rmcp 传输与 `RmcpSession` 管理（cwd/env 白名单、stderr 日志、关闭时清理）；异常退出后的退避重启、进程组清理与熔断待补；不得影响其他会话；
- **协议版本**：同时支持 Legacy（≤ 2025-11-25，`initialize` 握手）与 Stateless（2026-07-28，`server/discover` + 每请求 `_meta`/标准 HTTP 头）双代协议；默认 `Auto` 先探测 `server/discover` 并回退 `initialize`，协商结果记录在连接信息中；ACP 适配器独立版本化，不把 ACP 类型泄漏进领域；
- **认证**：OAuth/Token 通过 `CredentialProvider`，不写入配置/日志；MCP 服务器输出视为不可信，防提示注入；
- **结果限制**：结构/schema/大小校验，溢出结果写入 Artifact/Spill 并返回摘要；
- **Skills**：版本化声明、作用域、权限清单、提示与资源路径限制；无宿主代码执行；
- **Sidecar**：版本/健康检查/握手/超时/取消/崩溃重启，协议 schema 校验。

## 6. 当前差距与验收

`oc-plugin-api` 基础接口已定义但 Core 尚未消费动态插件；MCP 客户端（双代协议、stdio/Streamable HTTP、工具适配、目录变化订阅与自动刷新、资源/提示词适配）已落地；ACP、Sidecar、OAuth/企业认证、Tasks 扩展与 sampling/elicitation 仍待实现。

验收：
- MCP mock server（stdio/HTTP）完成发现、调用、错误、超时、断连、重启、工具变更测试；
- MCP 工具与内置工具共享策略/审批/输出管线；恶意 schema/超大输出/提示注入测试；
- 动态插件只依赖 capability contract；Core 启动时可校验依赖/冲突/版本；
- ACP 适配器通过独立契约测试且领域层零 ACP 依赖；
- 升级 MCP/ACP 规范版本不要求修改 AgentLoop/Provider/工具实现。

## 7. 实施进展（2026-12-25）

- MCP 客户端已基于官方 Rust SDK `rmcp 3.17.0` 落地（`harness::mcp`），本项目只保留配置、会话缓存、错误分类与工具适配：
  - `McpSession` / `McpSessionFactory` 端口 + `RmcpSession` / `RmcpSessionFactory`：
    - **Legacy（≤ 2025-11-25）**：`initialize` + `notifications/initialized`；Streamable HTTP 使用 `Mcp-Session-Id`、GET SSE 流、关闭时发送 `DELETE`；
    - **Stateless（2026-07-28）**：无握手/无会话，`server/discover` 发现能力，每个请求在 `_meta` 携带协议版本/客户端身份/能力，HTTP 携带 `Mcp-Method`/`Mcp-Name`/`Mcp-Param-*`（`x-mcp-header` 注解，非 ASCII 自动 `=?base64?...?=`），支持 MRTR（`input_required` + `inputResponses`/`requestState` 自动重试）与 `-32020/-32021/-32022` 错误分类；
    - **Auto（默认）**：先探测 `server/discover`，旧服务器自动回退 `initialize`（legacy 版本 2025-11-25）；
  - 传输：本地子进程 stdio（环境变量/cwd、stderr 日志）与 Streamable HTTP（静态请求头 + 凭据引用注入 `Authorization` 或自定义头/前缀，凭据不落配置/日志）；
  - `DefaultMcpClientManager`：会话缓存、工具分页发现（上限 50 页）、工具缓存/刷新、工具发现遇传输错误重连一次、工具调用失败不自动重试仅清理会话；
  - `McpToolAdapter` 以 `mcp__<server>__<tool>` 注册到统一 `ToolRegistry`，Schema/策略/审批/输出治理全部复用 `ToolExecutor`（默认中风险触发审批）；
  - `mcp.servers` 配置已接入 `RuntimeConfig` 与 CLI 启动（`CoreService::attach_configured_mcp_tools`），失败显式输出诊断；
  - 集成测试（`crates/oc-core/tests/mcp_client.rs` + `tests/common/mcp.rs`）覆盖 Legacy/Stateless 双代协议、Auto 回退、stdio 双工与 Streamable HTTP、MRTR、分页与缓存、错误映射、凭据注入/失败、会话清理，以及 MCP 工具在 turn 内走审批管线的端到端流程。
- 选型与兼容性研究记录见 `docs/research/20261225-mcp-dual-era.md`。
- 2026-12-28 完成 Skill 技能体系（声明式、无宿主代码执行）：复用 Agent Skills 开放标准的 Rust 实现 `agent-skills 0.4.0` 解析/校验 `SKILL.md`；目录与业界一致（`~/.opencreative/skills/<name>/SKILL.md` 用户级、`<project>/.opencreative/skills/<name>/SKILL.md` 项目级覆盖）；渐进式披露三层——`SkillIndexFragment`（priority 15）只注入名称与描述、`load_skill` 工具按需加载正文并回传技能目录、模型再用 `read_file`/`grep` 读取 `scripts/`、`references/` 等附属资料；配置 `skills.enabled`、`skills.max_tokens`（共 82 条定义）；研究记录见 `docs/research/20261228-agent-abstraction-and-skills.md`；
- 2026-12-29 完成 s19 MCP 动态目录与资源/提示词补全：`McpConnectionInfo` 增加类型化能力（`tools/resources/prompts` 与各自 `listChanged`）；新增 `McpCatalogKind`/`McpCatalogChangeSink` 端口，`RmcpSession` 以自定义 `ClientHandler` 转发 Legacy 三类 `list_changed` 回调，2026-07-28 连接按服务器能力打开 `subscriptions/listen` 后台监听（指数退避重开 + 重开失效补偿，协议拒绝不重试，`close`/`Drop` 收尾）；`DefaultMcpClientManager` 使用 generation 目录缓存与全局 watch（连接/断开会话与通知均失效缓存），资源/模板/提示词支持分页、能力预检、取消与超时，文本按 `mcp.resource_max_bytes` 截断、二进制仅返回元数据；新增 `McpToolSyncService` 自动刷新 `ToolRegistry`（`ToolRegistry::unregister` + 冲突预检 fail-closed + 刷新失败保留旧工具），`CoreService` 管理同步任务生命周期并提供 `shutdown_mcp`；新增 5 个工具 `list_mcp_resources`/`list_mcp_resource_templates`/`read_mcp_resource`/`list_mcp_prompts`/`get_mcp_prompt`（列表元数据 Low→Allow、内容读取 Medium→Ask、统一不可信提示）；新增 `mcp.auto_refresh`/`mcp.max_list_pages`/`mcp.resource_max_bytes` 3 条配置（配置总数 107 → 110，内置工具 42 → 47）；研究记录见 `docs/research/20261229-mcp-dynamic-catalog.md`、ADR-0011；
- 待补：OAuth/企业认证、Tasks 扩展轮询、sampling/elicitation、`resources/subscribe` 单资源更新、二进制资源落盘、`resource_link`/`embedded resource` 自动抓取、恶意输出与超大结果专项红队测试、stdio 退避重启与进程组清理；ACP 与 Sidecar 尚未实现。
