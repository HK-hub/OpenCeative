# ADR-0011：MCP 动态目录（订阅/自动刷新）与资源/提示词适配

- 状态：已接受（用户验收通过，2026-12-29）
- 日期：2026-12-29
- 决策者：OpenCreative 团队 + 用户选项确认（方案 A，2026-12-29；选项工具在 Default 模式不可用，已按规范记录并采用推荐方案）
- 取代：无（扩展 s19 MCP 客户端，见 ADR 0003/既有 MCP 选型记录）

## 背景

MCP 客户端已基于官方 `rmcp 3.17.0` 实现 Legacy/2026-07-28 双代协议、stdio/Streamable HTTP、MRTR 与工具适配（`docs/research/20261225-mcp-dual-era.md`），但设计文档 `docs/design/harness/09-扩展协议MCP与ACP.md` 明确留下的缺口尚未实现：工具列表缓存建立后不会随 `notifications/tools/list_changed` 或 2026-07-28 `subscriptions/listen` 更新，`ToolRegistry` 无法感知服务器新增/移除/修改工具；`resources`、`resource_templates` 与 `prompts` 未适配，模型无法发现和读取外部资源或获取提示词。调研见 `docs/research/20261229-mcp-dynamic-catalog.md`：OpenClaude/DeepSeek/Gemini 以 3 个资源工具（列表/模板/读取）与 `list_changed` 刷新为核心，OpenCode/Qwen/Microsoft Agent Framework 在 2026-07-28 连接上显式打开 `subscriptions/listen` 并在断流后重开且在重开后重列目录，PydanticAI/AgentScope 用 generation 计数器保证通知与在途请求的缓存一致性，rig/Codex 在 `rmcp` 的 `ClientHandler` 中处理通知并刷新工具。理论依据为 MCP 规范（两代）、MCP 安全综述与间接提示注入研究。本项目复用现有 `rmcp 3.17.0`、`tokio::sync::watch`、`ToolRegistry`/`ToolExecutor` 与 `CoreService`，不新增依赖。

## 备选方案

| 方案 | 内容 | 代价 | 结论 |
|---|---|---|---|
| A（推荐） | 完整补齐：两代目录通知订阅 + generation 缓存失效 + `ToolRegistry` 自动刷新 + 5 个资源/提示词工具 + 3 条 `mcp.*` 配置 | 改动面较大，需扩展 mock 测试夹具 | **采用** |
| B | 仅目录通知与工具自动刷新，不做资源/提示词 | 设计文档缺口仍在，s19 仍残缺 | 不采用 |
| C | 仅资源/提示词工具与缓存，不做订阅刷新 | 违反 `listChanged` 规范期望，工具列表长期陈旧 | 不采用 |

## 决策

### 1. 端口与数据类型

1. `McpConnectionInfo` 增加类型化 `McpServerCapabilities`（`tools/resources/prompts` 是否存在及各自 `list_changed` 标志），从协商结果的能力 JSON 解析；原始 `server_capabilities` 保留用于诊断。
2. 新增通知端口：`McpCatalogKind { Tools, Resources, Prompts }` 与同步回调端口 `McpCatalogChangeSink { fn catalog_changed(&self, kind: McpCatalogKind) }`；`McpSessionFactory::connect(config, sink)` 在建立会话时注入 sink，由会话把 Legacy 回调与 2026-07-28 订阅流统一转发给 sink。
3. `McpSession` 新增：`list_resources`、`list_resource_templates`、`read_resource(uri, cancel)`、`list_prompts`、`get_prompt(name, arguments, cancel)`；返回本项目 DTO（`McpResourceDescriptor`/`McpResourceTemplateDescriptor`/`McpResourceReadResult`/`McpPromptDescriptor`/`McpPromptResult`），不泄漏 `rmcp` 类型。
4. `McpClientManager` 新增：`server_names`、`list_resources`、`list_resource_templates`、`read_resource`、`list_prompts`、`get_prompt`、`tool_list_revision(server)`、`catalog_change_revision()`、`wait_catalog_change(since)`；`refresh_tools` 语义保持强制重拉。
5. `ToolRegistry` 新增 `unregister(&self, name: &str) -> bool`；`InMemoryToolRegistry` 删除映射，`ScopedToolRegistry`/`TeamToolRegistry` 按白名单语义透传。

### 2. 会话通知订阅（Legacy 与 2026-07-28）

1. `RmcpSession` 使用自定义 `CatalogClientHandler`（实现 `rmcp::handler::client::ClientHandler`）替代裸 `ClientConfig`：`get_info()` 返回构建的 `ClientConfig`，`on_tool_list_changed`/`on_resource_list_changed`/`on_prompt_list_changed` 调用 sink；仅在 `auto_refresh=true` 时转发。
2. Legacy：由 `rmcp` 服务循环分发上述回调（服务器仅在声明 `listChanged` 时发送）。
3. 2026-07-28：连接协商完成后，若服务器能力声明任一 `listChanged=true`，按能力构造 `SubscriptionFilter`（仅包含声明支持的类别），在后台任务中调用 `Peer::listen(filter)` 并循环 `Subscription::next()`：
   - 收到 `ToolListChangedNotification`/`ResourceListChangedNotification`/`PromptListChangedNotification` 时调用 sink；
   - 流正常结束或传输错误时按指数退避（1s 起、上限 30s）重新打开；重开成功后调用 sink 失效全部已订阅目录以补偿断流期间遗漏的变化；
   - 服务器明确拒绝（JSON-RPC method not found 等协议错误）时记录告警并停止重试；
   - 会话 `close()` 通过取消信号终止任务并等待其退出；`Drop` 兜底 abort；首次打开失败不影响正常工具调用。
4. 所有请求继续使用配置的 `request_timeout_ms`；资源/提示词列表使用 `max_list_pages` 带页数上限分页，`read_resource`/`get_prompt` 复用 `rmcp` 的 MRTR 自动重试；收到取消信号返回 `McpError::Cancelled`。

### 3. 管理器缓存与竞态保护

1. `DefaultMcpClientManager` 为每个已配置服务器维护 `ServerCatalogState`：三类目录 `AtomicU64` generation、工具目录 revision、全局 `catalog_change` watch（`Arc<CatalogWatch>`，内含 revision 原子量与 `watch::Sender<u64>`）。sink 只持有 `Arc<ServerCatalogState>` 与 `Arc<CatalogWatch>`（不反向持有 manager，避免 Arc 环）。
2. 目录缓存条目保存 `(generation, items)`；列表请求发起前读取 generation，仅当请求完成时 generation 未变化才写入缓存（PydanticAI generation 模式）；通知到达只递增 generation 与（tools）revision 并唤醒 watch，由下一次列表请求重拉，避免在同步回调里等待异步锁。
3. 会话建立/丢弃（含 `call_tool` transport 失败后的重连清理）递增该服务器三类目录 generation 并唤醒工具 watch，确保重连后目录重新发现；`server_names` 返回已配置启用服务器名。
4. 能力预检：`list_*` 在服务器未声明对应能力时返回空列表；方法不存在（`Method not found`）按空列表处理；`read_resource`/`get_prompt` 在能力缺失时返回新增错误 `McpError::Unsupported`。

### 4. 工具注册表自动刷新

1. 新增 `McpToolSyncService`（实现于 `harness/mcp/`）：持有 `Arc<dyn McpClientManager>`、`Arc<dyn ToolRegistry>`、服务器列表与“服务器 → 已注册名”映射。
2. 初始注册沿用 `register_mcp_tools` 严格冲突检查并记录归属名；同步刷新时：
   - 调用 `manager.refresh_tools(server)` 获取最新描述符；
   - 先完整预检（空名/重名冲突；目标全名若已存在且不在本服务器旧名集合中则 `McpError::ToolConflict` 失败，不修改注册表）；
   - 应用时先 `register` 新/更新工具（替换同名的旧适配器），再 `unregister` 旧名中已不存在的工具；刷新失败保留旧工具并返回错误。
3. `McpToolSyncService::spawn()` 启动后台循环：记录各服务器已同步 revision，收到 `wait_catalog_change` 唤醒后只同步 revision 变化的服务器；同步前记录 revision 以便同步期间再次变化时下一轮继续；`McpToolSyncHandle` 提供 `shutdown()`（发送取消信号并等待任务结束），`Drop` 时 abort 防止测试/进程遗留孤儿任务。
4. `CoreService` 新增 `mcp` 附件状态（`Arc<tokio::sync::Mutex<Option<McpAttachment>>>`）：`attach_mcp_tools` 注册初始工具、注册 5 个资源/提示词工具、按 `settings.mcp.auto_refresh` 启动同步并保存 handle（重复 attach 先取消旧 handle）；`shutdown_mcp()` 取消并等待同步任务（CLI 在服务退出时调用）；`attach_configured_mcp_tools` 使用 `HarnessSettings.mcp` 构造 `RmcpSessionFactory` 的会话选项。

### 5. 资源与提示词工具

1. 新增 5 个工具（`harness/tools/mcp/` 一工具一文件，名称常量进入 `oc-protocol` 的 `tools` 模块）：
   - `list_mcp_resources(server?)`：返回 URI/name/title/MIME/大小/描述，含所属 `server`；`server` 省略时遍历已配置服务器并聚合，单服务器失败跳过并记录告警/说明；
   - `list_mcp_resource_templates(server?)`：返回 URI 模板/name/描述/MIME；
   - `read_mcp_resource(server, uri)`：返回文本内容（超 `mcp.resource_max_bytes` 截断并标注）或二进制元数据占位（URI/MIME/字节数），不内联 base64；
   - `list_mcp_prompts(server?)`：返回 name/描述/参数列表；
   - `get_mcp_prompt(server, name, arguments?)`：返回带 role 的文本消息（非文本块以占位符表示）。
2. 所有工具实现 `Tool`、声明 `read_only=true, network=true, mutating=false, process=false`；输出统一以 `EXTERNAL_MCP_CONTENT_NOTICE` 开头/结尾标注不可信外部内容；错误映射为 `ToolError::Mcp`/`ToolError::Cancelled`；未知服务器错误列出已配置服务器名。
3. 默认策略：`list_mcp_resources`/`list_mcp_resource_templates`/`list_mcp_prompts` 归入 `Low` → `Allow`；`read_mcp_resource`/`get_mcp_prompt` 归入 `Medium` → `Ask`（与 `web_fetch`/`web_search` 及 MCP 工具默认审批一致）。

### 6. 配置与边界

1. 新增 3 条配置（配置总数 107 → 110，`seeds/mcp.rs` + `McpSettings` + `HarnessSettings::validate` + `RuntimeConfig`）：
   - `mcp.auto_refresh`（boolean，默认 true）：控制目录通知订阅与工具注册表自动刷新；
   - `mcp.max_list_pages`（integer，默认 50，1..=500）：tools/resources/resource_templates/prompts 分页上限；
   - `mcp.resource_max_bytes`（integer，默认 1_048_576，1024..=16_777_216）：文本资源读取上限。
2. 内置工具 42 → 47；不改变对外协议 DTO/schema，`PROTOCOL_VERSION` 保持 `2026-12-28.1`。
3. 非目标：OAuth/企业认证、Tasks 扩展、sampling/elicitation、`resources/subscribe` 单资源更新、二进制落盘、`resource_link`/`embedded resource` 自动抓取、TUI/UI 协议事件、stdio 进程退避重启、跨进程同步。

## 测试与验收

- 白盒 `src/testing/mcp.rs`：能力解析、generation 缓存判定、资源文本截断/二进制元数据、prompt 消息映射、工具名/服务器名边界。
- 会话/管理器 `tests/mcp_dynamic_catalog.rs`：Legacy `list_changed` 通知、2026-07-28 `subscriptions/listen`（过滤字段/ack/通知/断流重开/拒绝不重试）、资源/提示词列表与读取、能力缺失/方法不存在、分页上限、取消、文本截断、缓存代际竞态。
- 工具 `tests/mcp_tools.rs`：5 工具注册/参数/输出/错误/不可信提示/策略（Allow vs Ask）、`ToolRegistry::unregister`（含 scoped/team 视图）。
- 同步 `tests/mcp_tool_sync.rs`：初始注册、新增/移除/schema 更新 reconcile、冲突 fail-closed、刷新失败保留旧工具、后台同步与 `shutdown` 收尾、`auto_refresh=false`。
- 配置/装配：`tests/runtime_config.rs` 覆盖 3 条新配置；`tests/mcp_client_stdio.rs` 既有端到端审批流程保持通过。

## 后果与风险

- 服务器可动态增删工具；模型下一轮 `ToolRegistry::definitions()` 即看到最新集合，丢失的工具会在模型调用前消失。刷新失败保留旧工具，避免瞬时抖动导致工具全部消失。
- 资源/提示词内容来自外部服务器，已通过不可信提示、审批默认、大小上限与统一输出治理降低注入与滥用风险，但不能替代沙箱/权限模型。
- 长连接订阅增加一个后台任务与会话生命周期绑定；关闭路径已明确取消并等待；订阅流被服务器拒绝/结束时退避重试有上限（协议拒绝不重试），不会无限打日志。
- 未实现 OAuth、Tasks、sampling/elicitation 与单资源更新订阅；这些能力如后续需要，沿用现有端口扩展（`McpSession`/`McpClientManager`）与 ADR。
