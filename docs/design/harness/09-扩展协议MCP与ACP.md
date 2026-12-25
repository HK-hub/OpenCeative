# 09 扩展协议：MCP 与 ACP

> 状态：已审核（2026-12-25）

## 1. 目标与非目标

目标：把外部工具/资源/Agent/宿主接入统一为可替换扩展端口；v1 实现 MCP client（stdio + streamable HTTP），ACP 保留适配器后置；Skills 声明式；插件编译期；sidecar 受控协议。

非目标：v1 不做运行时动态 ABI 插件、WASM 插件运行时或嵌入式 JS；不自动信任任何外部 MCP server。

## 2. 主流对比

| 项目 | MCP/ACP 实现 | 架构模式 | 启示 |
|---|---|---|---|
| Codex | `codex-mcp`/`rmcp-client` + app-server MCP；`agent-message-board-mcp` | 客户端连接池、stdio/HTTP transport、应用协议分离 | 工具发现/调用/授权统一进入工具管线；协议层独立 |
| Goose | `goose-mcp`、`oi-kit-agent::mcp`、`goose-acp`、桌面通过 ACP 驱动 | MCP 扩展 + ACP 作为宿主边界 | 桌面/外部宿主通过稳定协议驱动 Core，而非链接内部 |
| Pi | `packages/mcp`（client/config/transport/oauth/result-schema/output-limit） | 配置驱动、OAuth、输出限制 | MCP 需要认证/输出限额/结果 schema 校验 |
| OpenCode | MCP 命令/客户端、MCP apps | 多客户端 server + MCP | MCP 是工具来源之一，不绕过权限 |
| DeepSeek Harness | `mcp`、`acp`、`sdk` 独立包；`sdk` 为 JSON-RPC | 能力族与协议适配分层 | 把 SDK/ACP/MCP 分别做成独立边界 |
| Claude Code | 插件、hooks、skills、MCP | 声明式扩展与事件钩子 | Skills 声明式注入上下文；Hooks 受控扩展点（后续） |

## 3. 规范与依据

- Model Context Protocol 最新规范（当前查得 2026-07-28）：core 无状态，`server/discover` 取代 `initialize` 握手，Streamable HTTP 强制 `Mcp-Method`/`Mcp-Name` 头，插拔式传输；扩展（如 Tasks、MRTR、OAuth）按能力协商。实现必须做协议版本/能力协商，不能硬编码旧握手；
- Agent Client Protocol：Zed + 社区治理，JSON-RPC over stdio，流式 `session/update`、权限请求、会话恢复；v1 已发布，v2 为草稿（HTTP/WebSocket、多客户端、replay）——适配层需隔离版本差异；
- MCP 安全：工具描述与结果视为不可信输入；工具投毒、提示注入、权限提升、token 泄露风险必须由策略/审批/输出治理兜底；
- OWASP LLM Top 10：供应链、敏感信息泄露、过度代理。

## 4. 目标架构与接口

```text
ExtensionRegistry
  ├── CompileTimePlugin (oc-plugin-api)  → 工具/模式包/阶段钩子
  ├── SkillRepository (声明式 prompt/resources/permissions)
  ├── McpClientManager
  │     ├── McpTransport (stdio | streamable-http | in-memory test)
  │     ├── McpToolAdapter → ToolRegistry（命名空间/前缀、schema 校验、输出限额）
  │     ├── McpResourceAdapter / McpPromptAdapter
  │     └── McpAuthProvider / McpOutputLimiter / McpProcessSupervisor
  ├── AcpAdapter (外部宿主/Agent 互操作)
  └── SidecarSupervisor (受控本地协议、生命周期、超时)
```

```rust
pub trait McpClientManager: Send + Sync {
    fn ensure_connected(&self, server: &McpServerId) -> BoxFuture<Result<McpCapabilities, McpError>>;
    fn list_tools(&self, server: &McpServerId) -> BoxFuture<Result<Vec<ToolSpec>, McpError>>;
    fn call_tool(&self, server: &McpServerId, call: McpToolCall, cancel: CancelToken)
        -> BoxFuture<Result<McpToolResult, McpError>>;
}
pub trait McpTransport: Send + Sync {
    fn request(&self, message: JsonRpcMessage, cancel: CancelToken) -> BoxFuture<Result<JsonRpcMessage, TransportError>>;
    fn notifications(&self) -> BoxStream<ServerNotification>;
    fn close(&self) -> BoxFuture<Result<(), TransportError>>;
}
pub trait ExtensionRegistry: Send + Sync {
    fn register_provider(&self, provider: Arc<dyn CapabilityProvider>) -> Result<(), ExtensionError>;
    fn resolve(&self, capability: &CapabilityId) -> Option<Arc<dyn CapabilityProvider>>;
}
```

## 5. 生命周期、命名与安全算法

- **发现**：连接后按规范协商版本/能力，拉取 tools/resources/prompts；变化通知触发增量刷新与工具目录版本更新；
- **命名**：`mcp__<server>__<tool>` 或带稳定前缀；冲突检测；名称/描述/schema 规范化后大小上限；
- **工具进入统一管线**：MCP 工具经 `ToolRegistry` 注册，必须经过 schema 校验、策略、审批、超时/取消、输出截断/spill，不允许绕过；
- **进程隔离**：stdio server 由 Supervisor 管理（cwd/env 白名单、stderr 有界、异常退出隔离、退避重启、熔断）；不得影响其他会话；
- **协议版本**：MCP 客户端使用当前规范协商（`server/discover` + 版本/capability），对旧版本可兼容但记录降级；ACP 适配器独立版本化，不把 ACP 类型泄漏进领域；
- **认证**：OAuth/Token 通过 `CredentialProvider`，不写入配置/日志；MCP 服务器输出视为不可信，防提示注入；
- **结果限制**：结构/schema/大小校验，溢出结果写入 Artifact/Spill 并返回摘要；
- **Skills**：版本化声明、作用域、权限清单、提示与资源路径限制；无宿主代码执行；
- **Sidecar**：版本/健康检查/握手/超时/取消/崩溃重启，协议 schema 校验。

## 6. 当前差距与验收

当前仅 `oc-plugin-api` 基础接口，Core 未消费插件；无 MCP/ACP/Skill/Sidecar 任何实现；工具注册硬编码。

验收：
- MCP mock server（stdio/HTTP）完成发现、调用、错误、超时、断连、重启、工具变更测试；
- MCP 工具与内置工具共享策略/审批/输出管线；恶意 schema/超大输出/提示注入测试；
- 动态插件只依赖 capability contract；Core 启动时可校验依赖/冲突/版本；
- ACP 适配器通过独立契约测试且领域层零 ACP 依赖；
- 升级 MCP/ACP 规范版本不要求修改 AgentLoop/Provider/工具实现。

## 7. 实施进展（2026-12-25）

- 配置中心已预置 `mcp.servers`（JSON）配置项，为后续 MCP 装配预留入口；
- `McpTransport`/`McpClientManager`/MCP 工具适配器、ACP、Skills 与 Sidecar 尚未实现，计划在核心运行时验收后进入 H4 扩展阶段；实现时必须复用现有 `ToolRegistry` 与 `ToolExecutor` 管线。
