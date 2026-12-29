# 调研与决策：s19 MCP 补全（目录变化订阅、工具自动刷新与资源/提示词适配）

- 日期：2026-12-29
- 关联需求/设计：Harness 20 项清单 s19 MCP Tools（补齐动态目录与资源/提示词）；`docs/design/harness/09-扩展协议MCP与ACP.md`；`docs/design/harness/05-工具与执行系统.md`；`docs/design/harness/14-配置中心与执行环境.md`；`docs/design/harness/03-AgentLoop与运行时.md`；`docs/design/harness/07-策略审批与安全.md`；`docs/research/20261225-mcp-dual-era.md`
- 关联规则：`AGENTS.md` 第 9、10、11 节；`.agents/skills/technical-selection-research/SKILL.md`
- 状态：**已实施并验收（2026-12-29）；选项工具在 Default 模式不可用，已记录原因并采用推荐方案 A（见 §8、§11）**
- 调研结论（推荐方案 A）：
  1. 全部复用官方 `rmcp 3.17.0` 已有能力：Legacy `ClientHandler` 的 `on_tool/resource/prompt_list_changed` 回调、2026-07-28 `Peer::listen(SubscriptionFilter)` 与 `Subscription::next()/cancel()`、`list_all_{tools,resources,resource_templates,prompts}_with_max_pages`、`read_resource`/`get_prompt`（含 MRTR 自动重试）；不新增依赖、不自研协议帧。
  2. 端口扩展：新增 `McpCatalogKind` + `McpCatalogChangeSink` 端口，`McpSessionFactory::connect` 接收 sink；`McpSession` 增加资源/提示词方法；`McpClientManager` 增加带 generation 失效的缓存、`tool_list_revision`/`catalog_change_revision`/`wait_catalog_change` 与 `server_names`；`ToolRegistry` 增加 `unregister`。
  3. 缓存与通知：每个目录（tools/resources/prompts）使用 generation 计数器；通知到达时仅递增 generation 与（tools）watch 版本，下一次列表请求发现代际不匹配即重新拉取；请求在途期间到达的通知不会把旧结果写入缓存（吸收 PydanticAI generation 防竞态与 Cline/rig 合并突发通知思想）。Legacy 走自定义 `ClientHandler` 回调；2026-07-28 在声明 `listChanged` 时由会话后台任务打开 `subscriptions/listen`，断流按 1s→2s→…→30s 退避重开，重开成功后主动失效三类目录以补偿遗漏通知；服务器拒绝（method not found）不重试；会话关闭时取消任务。
  4. 工具自动刷新：新增 `McpToolSyncService`（`Arc<dyn McpClientManager>` + `Arc<dyn ToolRegistry>` + servers）：启动时按现有 `register_mcp_tools` 严格注册并记录归属；收到 tools 变化后 `refresh_tools` 取最新列表，预检冲突（同服务器旧名可替换，其他已存在名 fail-closed），注册新/更新工具、`unregister` 已删除工具；由 `CoreService` 持有 `McpToolSyncHandle` 提供取消/await 收尾，`mcp.auto_refresh=false` 时不订阅、不启动同步任务。
  5. 资源/提示词适配：新增 5 个工具（`tools/mcp/` 一工具一文件）：`list_mcp_resources(server?)`、`list_mcp_resource_templates(server?)`、`read_mcp_resource(server, uri)`、`list_mcp_prompts(server?)`、`get_mcp_prompt(server, name, arguments?)`；列表工具 `server` 可选（省略时跨已配置服务器聚合、缺能力服务器返回空、单服务器失败不拖垮其余），读取工具 `server` 必填；文本资源超过 `mcp.resource_max_bytes` 截断并标注，二进制资源仅返回 URI/MIME/字节数不内联 base64；输出统一附加不可信外部内容提示；列表元数据工具 Low→Allow，内容读取工具 Medium→Ask（与 `web_fetch`/`web_search` 一致）。
  6. 配置与计数：新增 `mcp.auto_refresh`（boolean，默认 true）、`mcp.max_list_pages`（integer，默认 50，1..=500）、`mcp.resource_max_bytes`（integer，默认 1_048_576，1024..=16_777_216），配置总数 107 → 110；内置工具 42 → 47；不改变对外协议 DTO/schema（`PROTOCOL_VERSION` 保持 `2026-12-28.1`）。

## 1. 问题与约束

- 问题：当前 MCP 客户端（`harness/mcp/`）已完成 Legacy/2026-07-28 双代协议、stdio/Streamable HTTP 传输、MRTR 与工具适配，但仍有设计文档明确列出的缺口：
  1. 会话建立后工具列表缓存永久有效；服务器发送 `notifications/tools/list_changed` 或 2026-07-28 `subscriptions/listen` 流式通知时，`DefaultMcpClientManager` 不感知、`ToolRegistry` 不更新，模型继续看到过期工具集合；
  2. `McpSession`/`McpClientManager` 仅暴露 `list_tools`/`call_tool`，`resources`、`resource_templates`、`prompts` 未适配，模型无法发现和读取外部资源或获取提示词；
  3. `McpConnectionInfo.server_capabilities` 仅为原始 JSON，缺少类型化能力判断；
  4. 缺少目录变化相关可调配置（是否订阅、分页上限、资源读取上限）。
- 目标：补齐 s19 MCP 的动态能力——工具/资源/提示词目录变化通知与缓存失效、工具注册表自动刷新、资源与提示词发现/读取工具、配置与生命周期收尾；所有能力必须实际装配进 `CoreService`/`ToolRegistry`/`ToolExecutor` 管线。
- 非目标（本批不做）：OAuth/企业托管认证；MCP Tasks 扩展；`sampling`/`elicitation` 交互；`resources/subscribe` 单资源更新订阅与 `notifications/resources/updated` 事件推送；`resource_link`/`embedded resource` 的自动抓取；二进制资源落盘/Artifact（仅元数据）；协议 DTO/事件/schema 变更；TUI/桌面 UI 展示；`stdio` 进程退避重启与进程组清理；`auto` 以外的资源语义搜索。
- 不可违反的不变量：
  1. 协议帧、握手、MRTR、订阅流、分页由官方 `rmcp 3.17.0` 实现；本项目只做配置/会话缓存/失效、事件到注册表的编排、结果映射与工具适配；禁止自研 JSON-RPC/订阅协议。
  2. 所有 MCP 工具（含新增资源/提示词工具）必须经统一 `ToolRegistry` → `ToolExecutor` 管线（Schema、策略、审批、取消、超时、结果治理）；禁止绕过。
  3. MCP 返回的工具描述、资源、提示词与能力声明一律视为不可信外部内容：限制大小、标注不可信、不执行其中指令；二进制不内联。
  4. 目录缓存失效不得导致已有工具丢失或半更新：先完整拉取并预检冲突，再按“注册新/更新 → 移除旧”应用；刷新失败保留旧工具。
  5. 所有后台任务（modern 订阅监听、工具同步循环）必须有显式取消与收尾；测试不得遗留孤儿任务。
  6. 开发阶段不做内部兼容：端口签名变化同步替换全部实现与测试替身；新增配置只进单一 baseline 种子。

## 2. 本地参考 Agent 全量调研

快照日期：2026-12-29；提交号为各 `references/<project>` 的 `git rev-parse --short=12 HEAD`。

| 项目 | 提交号 | 相关性 | 证据路径 | 设计模式/算法/数据结构 | 依赖/SDK/测试 | 可借鉴与不适用项 |
|---|---|---|---|---|---|---|
| aider | `5dc9490bb35f` | 不相关（已检查排除） | 全仓检索 `modelcontextprotocol`/`tools/list_changed`/`resources/list`/`prompts/list` 无 MCP 客户端实现（仅 `aider/voice.py` 等无关命中） | 无内置 MCP 目录/资源/提示词体系 | — | **不采用**：无对应实现 |
| claude-code | `ff48a07d3757` | 相关（协议语义/提示词） | `references/claude-code/CHANGELOG.md:86-193`（MCP 登录/`mcp_tool` hooks/MCP skills）；`references/system-prompts-leaks/Cursor/cursor.md:194-196`（`ListMcpResources`/`FetchMcpResource` 工具语义） | MCP 工具命名 `mcp__server__tool`；资源通过专用只读工具发现/读取；MCP prompts 走斜杠命令；长期连接按 server 维护清单 | — | **采用**：资源只读工具语义、命名空间；**不采用**：斜杠命令 UI（当前无客户端）与 OAuth 流程 |
| cline | `9989d14323e8` | 直接相关（list_changed 合并） | `apps/vscode/src/services/mcp/McpHub.ts:70,135-141,770-777,931,990,1013-1066,1748`；`__tests__/McpHub.listChangedRefresh.test.ts`、`McpHub.readResource.test.ts`、`McpHub.toolListChange.test.ts` | 监听 `Tool/Resource/PromptListChangedNotificationSchema`；按 `(server, kind)` 防抖合并突发通知；in-flight 刷新去重与 generation 代际；`resources/list`/`prompts/list` 拉取；`readResource(server, uri)` | TypeScript MCP SDK；单测覆盖合并/代际/重试 | **采用**：按 kind 失效、突发合并、单服务器刷新失败不静默清空；**不采用**：UI 状态广播与重试 UI |
| codex | `c38deaad7415` | 直接相关（Rust/rmcp + 资源） | `codex-rs/rmcp-client/src/tool_list_changes.rs`（transport 包装器按 `ToolListChangedNotification` 递增 revision）；`codex-rs/rmcp-client/src/logging_client_handler.rs:82-90`；`codex-rs/codex-mcp/src/binding_clients.rs:61-160`、`connection_manager/resources.rs`（`list_resources`/`list_resource_templates`/`read_resource`）；`codex-rs/codex-mcp/src/mcp/mod.rs:142`（`mcp_tool_list_changed` 开关） | rmcp `ClientHandler` 回调 + transport 观测；tool list revision 用于保证“通知先于后续响应”的顺序；资源通过 MCP runtime/binding 暴露给 app-server（`mcpResourceRead`） | `rmcp`（git rev `3.14.0`）；资源分页与超时测试 `connection_manager_tests.rs`、`runtime_shared_connection_tests.rs` | **采用**：rmcp 回调 + revision 递增与可配置的刷新开关、资源列表/读取分页与超时；**不采用**：app-server RPC 面（本项目无对应协议 DTO 变更）与 transport 包装层级 |
| crush | `815e0190c71d` | 直接相关（资源/提示词管理） | `internal/agent/tools/mcp/{resources,prompts}.go`、`init.go`、`resources_test.go`、`prompts_list_test.go` | `Manager.Resources/Prompts` 缓存 `sync.Map`；`ListResources/ReadResource/RefreshResources`、`ListPrompts/GetPromptMessages/RefreshPrompts`；先查 `InitializeResult.Capabilities` 再请求；`Method not found` 视为不支持返回空；分页重复 cursor 保护 | 官方 Go SDK `go-sdk/mcp`；单测覆盖方法不存在/空列表 | **采用**：能力预检、方法不存在按空/不支持处理、按服务器缓存与 refresh、分页游标保护；**不采用**：Go `iter.Seq2` 形态 |
| deepseek-harness | `e018ed8b99ec` | 直接相关（模型工具面 + 自动刷新） | `packages/mcp/mcp-resources/src/{index,tools}.ts`（3 个资源工具 `list_mcp_resources`/`list_mcp_resource_templates`/`read_mcp_resource` + 系统提示注入服务器名）；`packages/mcp/mcp-client/src/connection.ts:376`（`listChanged.onChanged → refreshTools`）；`tests/apply.spec.ts:403`（`ToolListChanged` 重新同步） | 资源操作通过 `McpResourceProvider` 按调用身份/取消执行；工具有 schema/render；客户端可配置 `autoRefresh`/`debounceMs`；刷新出错保留旧状态并上报 | TypeScript；`tests/apply.spec.ts`、`reconnect.spec.ts`、`resources.spec.ts` | **采用**：3 个资源工具命名/参数（`server` 必填 + 模板列表）、按服务器作用域、资源工具并发安全、刷新失败保留旧工具；**不采用**：系统提示动态片段（本批以可选 `server` + 工具发现替代）与重连策略整体 |
| gemini-cli | `65067659da4d` | 直接相关（资源工具 + 注册表） | `packages/core/src/tools/read-mcp-resource.ts`（`ReadMcpResourceTool`，`uri` 参数、`wrapUntrusted`）；`packages/core/src/tools/mcp-client.ts:476,541,1812-1850`（`readResource`、`ResourceListChangedNotificationSchema`、`discoverResources`/`listResources` 分页与方法不存在处理）；`packages/core/src/prompts/mcp-prompts.ts` | `read_mcp_resource` 工具；资源注册表；prompt 注册表（用户斜杠命令）；能力缺失返回空；输出包装不可信 | TypeScript；`mcp-client.test.ts`、`read-mcp-resource.test.ts` | **采用**：`read_mcp_resource` 只读工具 + `wrapUntrusted` 不可信包装、资源分页/方法不存在；**采用参考**：prompts 作为独立注册表概念（本批通过 `get_mcp_prompt` 工具暴露） |
| goose | `bdaead165409` | 直接相关（rmcp 客户端） | `crates/oi-kit-agent/src/mcp/{client.rs:136-145,245,392,1121;mod.rs:116;lease.rs:285-436,743-807;streamable_http.rs:472-545}` | `rmcp` 客户端 + `tools_version` 在 `tools/list_changed` 时递增，缓存以此为有效期；`list_resources`/`read_resource`/`list_prompts`/`get_prompt` 经 lease 作用域；分页遇到重复 cursor 告警停止 | `rmcp 3.9.0`；`tool_list_changed_bumps_tools_version` 单测 | **采用**：版本号驱动的缓存有效性、分页重复 cursor 保护、lease 作用域分页；**不采用**：rmcp 3.9（本仓固定 3.17.0，已支持 `subscriptions/listen`） |
| grok-build | `2bdd1d6a6369` | 直接相关（rmcp 通知） | `crates/codegen/xai-grok-mcp/src/servers.rs:2988-3008,3161,5157-5163`、`servers_tests.rs:15` | `GrokClientHandler` 实现 `on_tool_list_changed` 与 `on_resource_list_changed`，把通知转为内部事件供 session/管理配置层刷新；事件枚举区分工具/资源变化 | Rust + rmcp；单测验证通知帧解析 | **采用**：`ClientHandler` 回调集中转事件、工具与资源两类 list_changed；**不采用**：与配置/健康检查强耦合的事件总线 |
| minimax-code | `83d6ef829e74` | 低相关（仅连接池） | `packages/agent-modules/mcp/src/runtime/connection-pool.ts:657`、`types.ts`、`transport/*`；未检索到 `resources/list`/`prompts/list`/`list_changed` 生产实现（仅 roots capability） | 连接池与传输封装 | TypeScript；connection-pool 测试 | **不采用**：无目录变化/资源/提示词实现；仅确认连接池形态 |
| openclaude | `02223d95c6c8` | 直接相关（工具面 + list_changed） | `src/tools/{ListMcpResourcesTool,ListMcpResourceTemplatesTool,ReadMcpResourceTool}/*`；`src/services/mcp/useManageMCPConnections.ts:173-306`；`test/client.pagination.test.ts` | 3 个资源工具：`list_mcp_resources(server?)` 可选过滤（未指定则遍历全部客户端、单服务器失败不拖垮整体）、`list_mcp_resource_templates`、`read_mcp_resource(server, uri)`（二进制持久化后返回路径）；`tools/prompts/resources` 均注册 `list_changed` 刷新并防并发覆盖；分页测试覆盖 prompts/resources | TypeScript MCP SDK；`McpHub` 类测试、`mcpNeedsAuth.test.ts`（prompts/resources 分页与鉴权） | **采用**：3 工具参数/返回语义（`list` 的 `server` 可选、单服务器错误隔离）、三类 `list_changed` 刷新、分页；**不采用**：二进制落盘到文件（本批仅返回元数据） |
| opencode | `b12e47f12dbd` | 直接相关（2026-07-28 订阅） | `packages/core/src/mcp/client.ts:424,429-505,1039,1178-1240`；`packages/core/test/mcp/list-changed.test.ts`（mock `subscriptions/listen` + `notifications/tools/list_changed`）、`events.test.ts` | modern 连接打开 `subscriptions/listen` 过滤 `toolsListChanged/promptsListChanged/resourcesListChanged`；流结束/失败按退避重开并 relist；拒绝（协议错误）不重试；legacy 用通知 handler；缓存按目录失效 | TypeScript 官方 SDK；`list-changed.test.ts`、`capability.test.ts`、`resilience.test.ts` | **采用**：modern `subscriptions/listen` 过滤 + 断流重开补偿 relist + 拒绝不重试、legacy/modern 统一目录失效；**不采用**：Effect/Scoped 运行时与 events 扩展 |
| openhands | `d013c64a6b05` | 不相关（已检查排除） | 全仓检索仅 `__tests__/utils/mcp-marketplace-utils.test.ts` 提及 MCP marketplace；无 MCP 客户端目录/资源实现 | 无 | — | **不采用**：无对应实现 |
| pi | `a6f957f279b5` | 直接相关（协议类型/资源引用） | `packages/mcp/src/client.ts:514-560`（`listResources`/`listResourcesPage`/`readResource`）；`packages/mcp/src/protocol/types.ts:79-81,132`（`toolsListChanged` 等）；`packages/mcp/src/protocol/stateless.ts:117`（`SUBSCRIPTION_FLAGS`）；`packages/mcp/src/model-content.ts:14,38`（`readResourceTool` 提示） | 自研双代 MCP 客户端；资源分页/读取；`resource_link` 结果向模型提示用指定读取工具；订阅标志校验 | TypeScript；`client.test.ts`、`model-content.test.ts`、`streamable-http.test.ts` | **采用**：资源引用的模型提示思路、2026-07-28 订阅过滤标志语义；**不采用**：自研协议栈（本仓复用 rmcp） |
| qwen-code | `b41dd7011df8` | 直接相关（完整客户端 + 订阅） | `packages/harness/core/src/mcp/client/mcpClient.ts:13,1135-1240,1328`；`connector/connectMcpServer.ts:278,315`；`connector/clientCapabilities.test.ts` | 客户端缓存 tools/prompts/resources，注册三类 `list_changed` 通知刷新；2026-07-28 打开 `subscriptions/listen`，断流按退避重开并 relist；通知到达先失效缓存再刷新 | TypeScript；`mcpClient` 单测与 connector 测试 | **采用**：三类目录缓存 + 通知失效 + modern 订阅打开时机/重开策略；**不采用**：其连接器抽象层级 |
| rig | `96958b725c2c` | 直接相关（rmcp 模式参考） | `crates/rig-rmcp/src/handler.rs:199-247`（`on_tool_list_changed` 重新拉取并重注册 + dirty/restart 合并）；`tests/migrated_tests.rs:295-605`；`crates/rig-rmcp/src/connection.rs:153,237`（`read_resource`）；`plugins/rig-mcp-client/src/tests.rs:128-1521` | `McpClientHandler` 配合 `ManagedToolSink`，通知触发 refresh，`refresh_activity` 合并进行中的重复刷新（dirty 标志）；资源读取经 connection 封装；rmcp 测试用真实 server handler 验证 `notify_tool_list_changed` | Rust + rmcp；`migrated_tests.rs`（handler 刷新）、`rig-mcp-client/tests.rs` | **采用**：通知刷新合并 (dirty-loop)、`ClientHandler` 内刷新、rmcp 测试对端方式；**不采用**：直接操作 tool sink（本仓由 `ToolRegistry` + sync service 承担） |
| system-prompts-leaks | `b805324127e6` | 相关（提示词语义） | `Cursor/cursor.md:194-196`（`ListMcpResources`/`FetchMcpResource`）；`Anthropic/claude-opus-4.6.md:332-454`（`mcp__` 前缀与资源/工具说明） | 资源只读工具与 MCP 工具前缀的提示词语义 | 文本语料 | **采用**：工具描述“只读/发现→读取”分层与不可信提示；**不采用**：具体厂商提示词原文 |

## 3. 网络检索记录

检索日期：2026-12-29。`arxiv.org`、`crates.io`、`raw.githubusercontent.com` 在本机网络不可达；MCP 规范与 GitHub 仓库内容通过 `api.github.com` Contents API 获取（JSON 解码核对），文献元数据通过 OpenAlex API 核对，rmcp 许可证/版本以本机 `cargo registry` 中 `rmcp-3.17.0/Cargo.toml` 核对。

| 日期 | 查询词/目的 | 来源 URL/文献 | 版本/提交/年份 | 关键结论 | 用于决策 |
|---|---|---|---|---|---|
| 2026-12-29 | MCP 2026-07-28 订阅协议语义 | `https://api.github.com/repos/modelcontextprotocol/modelcontextprotocol/contents/docs/specification/2026-07-28/basic/patterns/subscriptions.mdx?ref=main`（文件 sha `0349e28be419`；仓库 HEAD `b01915d4bbce`） | 2026-07-28 | `subscriptions/listen` 打开长连接通知流，替代旧 `resources/subscribe` 与 HTTP GET 端点；过滤器含 `toolsListChanged`/`promptsListChanged`/`resourcesListChanged`、`resourceSubscriptions`；服务端不得发送未请求类型；有 ack/取消/优雅关闭语义 | 采用 `Peer::listen(SubscriptionFilter)` 并只按服务器声明的能力订阅 |
| 2026-12-29 | MCP 2026-07-28 工具/资源/提示词规范 | 同仓库 `docs/specification/2026-07-28/server/{tools,resources,prompts}.mdx`（sha `846e6651943a`/`19a7c8c8851e`/`c10a0127b348`） | 2026-07-28 | 三类目录均支持 `listChanged` 能力与 `notifications/{tools,resources,prompts}/list_changed`；列表支持分页与缓存提示（`ttlMs`/`cacheScope`）；资源分 text/blob，提示词消息可含 text/image/audio/resource_link/embedded resource；工具注解与描述视为不可信 | 列表分页/缓存/能力预检；资源文本截断与二进制仅元数据；提示词非文本占位；不可信提示 |
| 2026-12-29 | Legacy MCP 规范对照 | 同仓库 `docs/specification/2025-11-25/server/{tools,resources,prompts}.mdx`（sha `d2d2de9b6318`/`8f8341c1b974`/`354c6213b285`） | 2025-11-25 | Legacy 无 `subscriptions/listen`，服务端主动发送 `notifications/{tools,resources,prompts}/list_changed`；`listChanged` 能力字段一致；分页 cursor；资源/提示词数据结构与新版兼容 | Legacy 用 `ClientHandler` 回调，modern 用订阅流；能力字段统一按 camelCase 解析 |
| 2026-12-29 | 官方 Rust SDK 能力核对 | 本机 `E:\Rust\cargo\registry\src\rsproxy.cn-e3de039b2554c837\rmcp-3.17.0\src\{handler/client.rs,service/client.rs,model.rs,model/resource.rs,model/prompt.rs}`；`https://api.github.com/repos/modelcontextprotocol/rust-sdk`（stars 4289，pushed 2026-12-28） | 3.17.0（Apache-2.0） | `ClientHandler` 提供三类 `on_*_list_changed`；`Peer::listen` 返回带 `next()/cancel()` 的 `Subscription`；`Peer` 提供 `list_all_*_with_max_pages`、`read_resource`/`get_prompt`（自动 MRTR）；`ClientServiceExt::serve_with_lifecycle` 可接受自定义 handler | 全部协议/订阅/资源/提示词能力复用 rmcp，不新增依赖 |
| 2026-12-29 | 外部 Agent 框架源码核对 | 见 §4（`api.github.com/repos/*` 元数据 + `git clone --depth 1 --filter=blob:none --no-checkout` 列出并读取源码） | 各仓库 HEAD 见 §4 | AgentScope/PydanticAI/OpenAI Agents SDK/MAF/langchain-mcp-adapters/CrewAI/AutoGen 等对资源、提示词、list_changed 支持程度差异大；主流共同点为“缓存 + list_changed 失效 + 分页 + 能力预检” | 外部框架对比与设计取舍 |
| 2026-12-29 | MCP 安全与评测文献 | OpenAlex `https://api.openalex.org/works`（标题检索 `model context protocol`）与 DOI 查询 | 见 §5 | MCP 生态存在工具投毒/提示注入/过度代理风险；MCP-Universe 说明真实服务器分页与能力差异 | 不可信内容处理、大小上限、审批默认、失败隔离 |
| 2026-12-29 | 间接提示注入与认知架构理论 | OpenAlex DOI `10.1145/3605764.3623985`、`10.48550/arxiv.2309.02427` | 2023 / 2024 | 外部内容可携带注入指令；行动空间（工具/资源）应独立抽象并受策略约束 | 资源/提示词统一标注不可信并走审批与输出治理 |

## 4. 外部 Agent 框架对比

候选池元数据通过 `api.github.com/repos/{owner}/{repo}` 于 2026-12-29 获取；源码通过 `git clone --depth 1 --filter=blob:none --no-checkout` 到 `target/ext/` 后 `git show` 核对。

| 框架/项目 | 版本/提交 | 架构与机制 | 依赖/组件 | 优势 | 代价/风险 | 对 OpenCreative 的适配性 |
|---|---|---|---|---|---|---|
| AgentScope `agentscope-ai/agentscope` | `a6a0774a7721`（stars 38122，Apache-2.0） | `src/agentscope/mcp/_mcp_client.py`：`Client(message_handler=...)`；`_handle_server_message` 监听 `ToolListChangedNotification` 并递增 `_tool_list_generation`、清空 `_cached_tools`；仅缓存/刷新 tools（资源/提示词未接入主客户端） | 官方 Python MCP SDK；单测 | 代际计数防在途请求回写旧缓存；最小失效面 | 无 resources/prompts 适配；无 modern 订阅显式管理 | 借鉴 generation 失效与 `message_handler` 回调；资源/提示词需自补 |
| PydanticAI `pydantic/pydantic-ai` | `5f2e1892f344`（stars 21996，MIT） | `pydantic_ai_slim/pydantic_ai/mcp.py`：能力结构含 `prompts/resources/tools_list_changed`；`list_tools/list_resources/list_prompts` 提供缓存开关；`list_changed` 通知递增 generation，“in-flight 响应若期间收到通知则不缓存/丢弃”；支持 `get_prompt`/`read_resource` 等类型转换 | Python MCP SDK；单测 | 能力类型化、generation 并发一致性、资源/提示词模型完整 | 运行时不同；缓存策略以开关为主 | **直接借鉴** generation 缓存防竞态与能力类型化 |
| OpenAI Agents SDK `openai/openai-agents-python` | `3507c80d4158`（stars 31639，MIT） | `src/agents/mcp/server.py`：`list_tools`（可配置缓存失效）、`list_prompts`/`get_prompt`、`list_resources`/`read_resource`，分页上限 `max_list_pages`，`message_handler` 透传 | Python MCP SDK；`tests/mcp` | 工具/提示词/资源 API 对称，分页可配置 | 无内建订阅流刷新（依赖 SDK/handler） | 参考 `max_list_pages` 配置与 API 对称性 |
| Microsoft Agent Framework `microsoft/agent-framework` | `0a4e3ab5584a`（stars 535，MIT） | `python/packages/core/agent_framework/_mcp.py`：`listen(tools_list_changed=..., prompts_list_changed=...)` 打开订阅；`refresh_catalogs()` 在订阅丢失后重拉；`tools_changed`/`prompts_changed` 能力开关；`read_resource`/`get_prompt`/`list_tools_page` | Python MCP SDK；`tests/core/test_mcp.py` | modern 订阅与断流重连后重拉目录的完整流程 | 不做 resources 变更监听（仅 tools/prompts） | **采用**：断流重开 + relist 补偿；本仓增加 resources 监听 |
| langchain-mcp-adapters `langchain-ai/langchain-mcp-adapters` | `52a4535f3eb4`（stars 3635，MIT） | `prompts.py` 将 MCP prompt 消息转换为 LangChain `HumanMessage`/`AIMessage`；`resources.py` 将 text/blob resource 转 Blob（`load_mcp_resources` 分页/读取） | Python MCP SDK + langchain-core | 资源/提示词语义映射清晰，文本/二进制区分 | 只做适配层，无生命周期/订阅管理 | 参考 prompt role 映射与 resource text/blob 区分 |
| Mastra `mastra-ai/mastra` | `450432e286c4`（stars 30412） | `packages/mcp` 客户端（`packages/mcp/src/client/actions/{prompt,resource}.ts`、`client.ts`）与 `packages/core/src/mcp` 服务器注册；客户端支持 resources/prompts 及重连/陈旧工具清理（changeset `mcp-stale-tool-disconnect.md`、`mcp-shared-reconnect.md`） | TypeScript MCP SDK | 连接生命周期与陈旧工具清理完善 | TypeScript 运行时；结构复杂 | 借鉴“断连清理陈旧工具/重连同步”；不直接采用其架构 |
| CrewAI `crewAIInc/crewAI` | `7122963e4f05` | `lib/crewai/src/crewai/mcp/client.py`：`list_tools`（缓存参数）、`list_prompts`/`get_prompt`、`session.list_*`；`mcp/content.py` 处理内容；未见 resources 列表/读取主路径 | Python MCP SDK | prompts 作为一等方法 | 无 resources 适配 | 参考“prompts 可按需调用”的 API 形态 |
| AutoGen `microsoft/autogen` | `8390985108cb` | `python/packages/autogen-ext/src/autogen_ext/tools/mcp/_actor.py`：actor 命令分发 `list_tools/list_prompts/list_resources/list_resource_templates/call_tool/read_resource/get_prompt`；结果经消息回传 | Python MCP SDK；actor 模式 | 统一操作分发模型 | actor 进程模型不适合本仓 | 仅核对操作集合完整性 |
| Semantic Kernel `microsoft/semantic-kernel` | `f63e0ed87184`（stars 28925，MIT） | `docs/decisions/0069-mcp.md`：Tools→Function（要求处理 `listChanged`）；Resources 当时“未明确映射”；Prompts→外部 Prompt 渲染 | MCP SDK | 早期 ADR 明确“工具 listChanged 必须处理” | 资源映射未落地 | 佐证 listChanged 必需；不采用其映射细节 |
| Haystack `deepset-ai/haystack` | `1a48575e134e`（stars 27344，Apache-2.0） | 树检索 `mcp` 仅文档/`MCPTool`/`MCPToolset` 集成（`docs-website/docs/tools/mcptool*.mdx`），无独立目录/资源/提示词客户端实现 | `haystack-integrations`/MCP 客户端封装 | 工具集成为主 | 无动态目录/资源/提示词实现 | 不采用（主题覆盖不足） |
| LlamaIndex `run-llama/llama_index` | `84453fa82764` | 树检索 `mcp` 仅 41 个文档/示例/集成包命中，核心无 MCP 客户端实现（能力由独立集成包提供） | 独立集成包 | — | 不在核心范围 | 不采用（主题不匹配核心） |
| rig-core（本地 `references/rig`） | `96958b725c2c` | `crates/rig-rmcp`：`ClientHandler::on_tool_list_changed` + `refresh`/dirty-loop；`connection.read_resource`；测试用真实 rmcp server | rmcp | Rust 同栈最直接参考 | 只刷新 tools，无 resources/prompts 工具面 | 作为首选同栈参考（已列入 §2） |

## 5. 理论基础、论文与标准映射

| 论文/标准/报告 | 作者/机构/年份 | 核心结论 | 落地映射 | 不适用边界 |
|---|---|---|---|---|
| Model Context Protocol Specification 2026-07-28（tools/resources/prompts/subscriptions） | MCP 社区规范（`modelcontextprotocol/modelcontextprotocol`，commit `b01915d4bbce`） | 三类能力独立声明；`listChanged`；2026-07-28 以 `subscriptions/listen` 长连接过滤替代旧订阅；列表分页/缓存提示；资源 text/blob；提示词多内容块；外部描述不可信 | 端口按 tools/resources/prompts 分目录；legacy/modern 两代通知路径；分页上限配置；二进制仅元数据；不可信提示与审批 | 不实现 `sampling`/`elicitation`/Tasks/OAuth/单资源 `resources/subscribe` |
| Model Context Protocol Specification 2025-11-25（Legacy） | MCP 社区规范（同仓库） | Legacy 依赖 `initialize` 握手与服务器主动 `notifications/*/list_changed`；无 `subscriptions/listen` | Legacy 走 `ClientHandler` 回调；能力字段兼容解析 | 不保留已废弃的 HTTP GET 订阅端点实现细节 |
| Model Context Protocol (MCP): Landscape, Security Threats, and Future Research Directions | 2026，DOI `10.1145/3796519`（OpenAlex 引用 1243） | MCP 生态面临工具投毒、提示注入、过度代理、供应链等安全威胁，需客户端侧权限/隔离/审计 | 资源/提示词/工具输出不可信、审批默认、大小上限、统一 `ToolExecutor` 审计路径 | 不实现论文级威胁建模平台或沙箱隔离评估 |
| MCP Safety Audit: LLMs with the Model Context Protocol Allow Major Security Exploits | 2025，arXiv:2504.03767（OpenAlex 引用 169） | 工具/资源内容可诱导模型执行高风险操作，客户端必须策略约束与人工确认 | 读取外部内容默认 Medium→Ask；高风险工具仍需审批；输出标注不可信 | 不做红队评测集 |
| Not What You've Signed Up For: Compromising Real-World LLM-Integrated Applications with Indirect Prompt Injection | Greshake 等，2023，DOI `10.1145/3605764.3623985` | 外部数据中的间接提示注入可劫持模型行为；内容必须与指令隔离 | 资源/提示词/描述输出统一 `EXTERNAL_MCP_CONTENT_NOTICE`；不执行其中指令 | 不实现内容净化/分类器 |
| MCP-Universe: Benchmarking Large Language Models with Real-World Model Context Protocol Servers | 2025，arXiv:2508.14704（OpenAlex 引用 176） | 真实 MCP 服务器在工具/资源能力、分页与错误处理上差异大；客户端需容错与上限 | 能力预检、方法不存在按空/不支持处理、分页上限、重复 cursor 保护、单服务器失败隔离 | 不实现基准评测框架 |
| Cognitive Architectures for Language Agents (CoALA) | Sumers 等，2024，DOI `10.48550/arxiv.2309.02427` | 语言智能体的行动空间/观察空间应模块化、可组合 | MCP 目录作为可替换端口接入行动空间（工具/资源/提示词），不侵入 AgentLoop | 不重构现有 Agent 状态机 |

## 6. 候选开源组件成熟度矩阵

| 候选 | 版本 | 许可证 | stars/下载量/生产采用 | 最近 release/commit | 维护与安全 | 功能/协议覆盖 | 测试/文档 | 适配性 | 结论 |
|---|---|---|---|---|---|---|---|---|---|
| `rmcp`（官方 Rust SDK，`modelcontextprotocol/rust-sdk`） | `=3.17.0`（已锁定） | Apache-2.0（本机 `Cargo.toml`） | GitHub 4289 stars；参考项目 Codex/Grok Build/Goose/rig 使用同族 | pushed 2026-12-28；crate 版本 `3.17.0` | 官方维护、活跃；已有依赖，无需新增供应链 | Legacy + 2026-07-28；stdio/HTTP；MRTR；`ClientHandler` 通知回调；`Peer::listen` 订阅 + ack/取消；资源/模板/提示词分页与 `read_resource`/`get_prompt` | crate 自带大量测试；本仓已有双代集成测试 | 最高：已封装在 `McpSession` 后，无需改协议层 | **采用**（补齐能力，不开新依赖） |
| 自研订阅/资源/提示词 JSON-RPC（在现有 mock/transport 上扩展） | — | 本项目 | 无 | — | 高维护成本，易与规范/双代漂移 | 可完全控制，但需自写 ack/取消/分页/MRTR 重试 | 无 | 低：违反“优先复用官方 SDK”与“禁止重复造轮子” | **不采用** |
| 切换其他 Rust MCP SDK（如第三方 `mcp-sdk-*`） | — | 未核实 | 未核实 | — | 需重新验证双代/订阅/资源/提示词支持 | 未知 | 未知 | 低：当前官方 SDK 已覆盖且已在依赖树中 | **不采用**（无证据优于官方 SDK） |
| 官方 TS/Python MCP SDK | — | MIT | 生态广泛 | — | 维护好 | 覆盖完整 | 好 | 不适用：本仓为 Rust 服务端 | **不采用**（跨语言运行时不匹配） |
| `tokio::sync::watch` + `AtomicU64` generation（现有依赖） | `tokio 1.55.1` | MIT | 事实标准 | 现有 | 成熟 | 同步失效与异步等待、突发合并 | 成熟 | 高：无新依赖 | **采用**（缓存代际与同步唤醒原语） |
| 测试用共享夹具：内存双工 mock（现有 `tests/common/mcp`） | 本项目 | — | — | — | 仅测试 | 可在扩展后模拟 legacy 通知与 modern `subscriptions/listen`（ack/通知/不响应保持流） | 已有 Legacy/Stateless 测试 | 高：不依赖本机外部二进制/网络 | **扩展复用** |

## 7. 方案对比与推荐

### 7.1 备选方案

1. **方案 A（推荐）：完整补齐 s19 动态能力**
   - Legacy `ClientHandler` + 2026-07-28 `Peer::listen` 订阅；`DefaultMcpClientManager` 三类目录 generation 缓存失效 + 工具目录 watch 版本；`McpToolSyncService` 自动刷新 `ToolRegistry`（`unregister` + 原子替换 + 冲突 fail-closed）；5 个资源/提示词工具接入统一管线与策略；3 条 `mcp.*` 配置；`CoreService` 生命周期收尾。
   - 代价：改动面较大（端口、管理器、会话、工具注册表、CLI/CoreService 装配、配置种子）；需要扩展 mock 夹具验证两代通知。
   - 收益：s19 能力完整闭环，模型可动态获得新工具并读取外部资源/提示词，缓存不再过期。
2. **方案 B：仅目录通知与工具自动刷新**
   - 只做通知订阅/缓存失效/`ToolRegistry` 同步，不做资源/提示词工具。
   - 收益：改动较小；代价：设计文档列出的 `McpResourceAdapter`/`McpPromptAdapter` 仍缺失，s19 仍然残缺。
3. **方案 C：仅资源/提示词工具与缓存**
   - 不做订阅与自动刷新，工具列表只在重连时更新。
   - 收益：实现最简；代价：违反 `listChanged` 规范期望，长连接服务器工具变化后模型持续看到陈旧工具，不能接受。

### 7.2 推荐方案

- 推荐 **方案 A**。与 OpenClaude/DeepSeek/Gemini 的 3 个资源工具面、PydanticAI/AgentScope 的 generation 缓存、OpenCode/Qwen/MAF 的 modern `subscriptions/listen` 重开策略、rig/Codex 的 `ClientHandler` 刷新与开关保持一致。
- 工具面（Q2 推荐）：5 个工具——`list_mcp_resources(server?)`、`list_mcp_resource_templates(server?)`、`read_mcp_resource(server, uri)`、`list_mcp_prompts(server?)`、`get_mcp_prompt(server, name, arguments?)`；列表工具省略 `server` 时跨已配置服务器聚合（与 OpenClaude 一致），读取工具必须显式 `server`；暂不增加 `list_mcp_servers` 工具，列表输出与错误信息都包含已配置服务器名。
- 默认策略（Q3 推荐）：`list_*` 三个元数据工具 `Low` → 默认 `Allow`；`read_mcp_resource` 与 `get_mcp_prompt` `Medium` → 默认 `Ask`（与 `web_fetch`/`web_search` 及 MCP 工具默认审批一致）。
- 配置默认：`mcp.auto_refresh=true`；`mcp.max_list_pages=50`（1..=500）；`mcp.resource_max_bytes=1_048_576`（1KiB..=16MiB）。内置工具 42 → 47；配置 107 → 110；无协议 DTO/schema 变更。
- 放弃 B/C 的原因：B 仍缺资源/提示词适配；C 不满足规范 `listChanged` 语义与“组件必须实际装配生效”的要求。
- 自研边界：仅实现配置模型、缓存代际/失效编排、工具注册表同步、结果映射与 5 个工具适配；协议、订阅流、分页、MRTR 全部复用 `rmcp`。无“不可复用替代方案”：官方 SDK 已提供所需 API。

## 8. 用户确认

- 确认方式：2026-12-29 已调用选项式 `message_user__request_user_input` 提交 3 个问题（Q1 范围 A/B/C；Q2 工具面 5 工具/6 工具/仅 3 资源工具；Q3 默认策略 列表放行+读取审批/全部放行/全部审批），工具返回 `request_user_input is unavailable in Default mode`。
- 处理：按 `AGENTS.md` 第 9 节第 8 条记录无法询问原因，采用全部推荐项：方案 A、5 工具 + 可选 `server` 过滤、`list_*` 默认 Allow 且 `read/get` 默认 Ask。
- 关联 ADR：`docs/adr/0011-mcp-dynamic-catalog.md`（状态：提议，待用户验收）。

## 9. 实现边界、风险与不采纳项

- 目标模块：
  - `harness/mcp/`：`McpServerCapabilities`（类型化能力）、`McpCatalogKind`/`McpCatalogChangeSink` 端口、`McpSession`/`McpSessionFactory` 扩展、`RmcpSession` 自定义 `ClientHandler` + modern 订阅任务、`DefaultMcpClientManager` generation 缓存与 watch 版本、`McpToolSyncService`/`McpToolSyncHandle`、`McpSettings`、资源/提示词 DTO 映射、5 个工具注册。
  - `harness/tools/mcp/`：`list_resources.rs`/`list_resource_templates.rs`/`read_resource.rs`/`list_prompts.rs`/`get_prompt.rs`/`mod.rs`（一工具一文件）+ `tools/support/mcp.rs` 不可信提示常量。
  - `harness/tools/contract.rs` + 3 个实现：`ToolRegistry::unregister`。
  - `harness/tools/registry.rs`/`harness/mcp/client/registration.rs`/`rpc/service.rs`：初始注册 + 资源工具注册 + 同步服务生命周期（`CoreService` 持有 handle，`shutdown_mcp()` 收尾；`Drop` 兜底 abort）。
  - `config_system` + `seeds/mcp.rs` + `runtime_config` + `HarnessSettings.mcp`：3 条配置与校验。
  - 协议常量：`oc-protocol` 新增 5 个工具名常量（无 DTO/schema 变更）。
  - `policy/defaults.rs`：MCP 元数据工具 Allow、内容读取工具 Ask 规则组。
- 失败/取消/恢复/并发语义：
  1. 会话连接重连（transport 错误丢弃会话）时递增三类目录 generation，下一次列表重新发现；工具同步循环发现 revision 变化后刷新并 reconcile。
  2. 通知与请求竞态：列表请求记录发起前 generation，仅当完成时 generation 未变才写入缓存（PydanticAI 模式）；期间收到通知则结果不缓存，下次重拉。
  3. 订阅流：打开超时/失败记录告警；流结束或传输错误按指数退避（1s 起，最大 30s）重开，重开成功后对已订阅目录调用 sink 失效以补偿遗漏；JSON-RPC method-not-found 等拒绝不重试；`close()` 取消并等待任务退出。
  4. 同步刷新：突发通知由 watch 合并；同步期间再次变化会在下一轮继续；刷新失败保留旧工具并告警；冲突（非本服务器旧名）在应用前预检并失败，不破坏现有注册表；`unregister` 仅移除本服务记录过的旧名。
  5. 资源读取：文本按 `mcp.resource_max_bytes` 在字符边界截断并注明原始/保留字节数；blob 仅返回 URI/MIME/解码后字节数（不内联 base64）；`get_prompt` 文本消息保留 role，非文本块以占位符表示；工具输出仍经 `ToolExecutor` 的截断/Spill 管线。
  6. 取消/超时：所有会话请求使用配置的 `request_timeout_ms`；`read_mcp_resource`/`get_mcp_prompt` 响应 `ToolContext.cancel`；列表缓存 Promise 型请求在取消信号触发时返回 `McpError::Cancelled`。
- 不采纳项：方案 B/C；`list_mcp_servers` 独立工具；二进制落盘；系统提示动态注入 MCP 服务器列表（后续 TUI/命令面板需求再评估）；OAuth/Tasks/sampling/elicitation；`resources/subscribe` 单资源更新；跨进程同步。

## 10. 验收与回归计划

- 验收标准：
  1. Legacy 服务器发送 `notifications/tools/list_changed` 后，manager 工具缓存失效且 `wait_catalog_change` 唤醒；`McpToolSyncService` 自动更新 `ToolRegistry`：新增工具可被模型调用、移除工具不可再见、schema 变更生效；刷新失败保留旧工具。
  2. 2026-07-28 服务器声明 `{tools/resources/prompts:{listChanged:true}}` 时自动打开 `subscriptions/listen` 并携带对应过滤字段；收到通知后缓存失效/工具刷新；流结束后按退避重开并重新列出目录；服务器拒绝订阅时不重试且不影响普通工具调用。
  3. 资源/提示词：5 个工具可按 schema 调用；`list_*` 支持省略 `server` 跨服务器聚合（单服务器失败隔离）与指定 `server`；`read_mcp_resource` 返回文本/截断/二进制元数据；`get_mcp_prompt` 返回带 role 的文本消息与非文本占位；能力缺失时列表返回空、读取返回明确错误；未知 server 错误列出已配置服务器。
  4. 统一管线/策略：5 个工具经 `ToolRegistry`/`ToolExecutor` 执行；`list_*` 默认 Allow、`read/get` 默认 Ask；输出包含不可信外部内容提示；`ToolRegistry::unregister` 在 `InMemoryToolRegistry`/`ScopedToolRegistry`/`TeamToolRegistry` 行为一致。
  5. 配置：`mcp.auto_refresh`/`mcp.max_list_pages`/`mcp.resource_max_bytes` 默认值、覆盖、范围校验与 baseline 种子（配置总数 110）；`auto_refresh=false` 不打开订阅/同步；工具总数 47；`PROTOCOL_VERSION`/schema 无变更。
  6. 生命周期：`CoreService::attach_configured_mcp_tools`（或 `attach_mcp_tools`）注册初始工具 + 5 个资源/提示词工具 + 启动同步；`shutdown_mcp()` 后同步任务退出；测试结束无遗留 tokio 任务。
- 测试层级：
  - 白盒 `src/testing/mcp.rs`：能力解析、generation 缓存判定、资源文本截断/二进制元数据、prompt 消息映射、工具名校验等纯函数。
  - 管理器/会话 `tests/mcp_dynamic_catalog.rs`：真实 `RmcpSession` + 扩展内存双工 mock（Legacy 通知、modern `subscriptions/listen` ack+通知+拒绝、资源/提示词分页/方法不存在/错误/取消/截断）；`tests/mcp_client_config.rs` 补配置/manager 行为。
  - 工具/策略 `tests/mcp_tools.rs`：5 工具 schema/输出/错误/策略/不可信提示、`ToolRegistry::unregister`（含 scoped/team 视图）。
  - 同步与装配 `tests/mcp_tool_sync.rs`：`McpToolSyncService` 初始注册、增删改 reconcile、冲突 fail-closed、刷新失败保留旧工具、后台循环自动同步与 `shutdown` 收尾、`auto_refresh=false`。
  - 配置 `tests/runtime_config.rs`：3 条 `mcp.*` 默认值/覆盖/范围校验；`tests/runtime_config.rs` 已有 config 总数断言需同步更新（如有）。
- 门禁：`cargo fmt --all`、`cargo clippy --workspace --all-targets --offline -- -D warnings`、`cargo test --workspace --offline --exclude oc-sandbox-native`（`oc-sandbox-native` AppContainer 受宿主限制，沿用 s18 记录）、`cargo xtask schema --check`、`cargo xtask check`、`git diff --check`；生产文件 ≤400 行、测试 ≤500 行、生产函数 ≤50 行。

## 11. 实施结果与门禁（2026-12-29）

### 11.1 落地清单

- 协议/配置：`oc-protocol` 新增 5 个 MCP 工具名常量；新增 `mcp.auto_refresh`（boolean，默认 true）、`mcp.max_list_pages`（integer，默认 50，1..=500）、`mcp.resource_max_bytes`（integer，默认 1_048_576，1024..=16_777_216）三条配置与 `seeds/mcp.rs`（配置总数 107 → 110）；新增 `McpSettings` 进入 `HarnessSettings`、`RuntimeConfig` 与 `HarnessSettings::validate`。
- 领域/端口：`McpConnectionInfo` 增加类型化 `McpServerCapabilities`；新增 `McpCatalogKind`/`McpCatalogChangeSink`；`McpSession` 增加 `list_resources`/`list_resource_templates`/`read_resource`/`list_prompts`/`get_prompt`；`McpClientManager` 增加对应查询、`server_names`、`tool_list_revision`/`catalog_change_revision`/`wait_catalog_change`；`ToolRegistry` 增加 `unregister`（`InMemoryToolRegistry`/`ScopedToolRegistry`/`TeamToolRegistry` 实现）。
- 会话层：`RmcpSession` 使用自定义 `CatalogClientHandler` 转发 Legacy 三类 `list_changed` 回调；2026-07-28 连接按服务器能力打开 `subscriptions/listen` 后台任务（过滤字段仅包含声明支持的类别），断流按 1s→2s→…→30s 退避重开并在重开后失效三类目录，协议拒绝（-32601）不重试；`close()`/`Drop` 取消并收尾任务；`get_prompt`/`read_resource` 复用 rmcp MRTR 自动重试；列表支持 `max_list_pages`；资源文本按 `resource_max_bytes` 在 UTF-8 字符边界截断，二进制仅返回元数据。
- 管理器：`DefaultMcpClientManager` 为每个服务器维护三类目录 generation、工具目录 revision 与全局 watch；缓存条目记录拉取开始 generation，请求在途期间收到通知不写回旧结果；连接/丢弃会话递增 generation 并清理缓存；支持 `with_settings` 注入 `McpSettings`；能力缺失时列表返回空、读取返回 `McpError::Unsupported`。
- 自动刷新：新增 `McpToolSyncService`（初始严格注册、`refresh_tools` 后预检冲突并注册新/更新工具、`unregister` 已删除工具、刷新失败保留旧工具）与 `McpToolSyncHandle`（`shutdown`/`Drop` 收尾）；`CoreService::attach_mcp_tools` 注册 5 个资源/提示词工具并按 `mcp.auto_refresh` 启动后台同步（重复 attach 先关闭旧任务），新增 `CoreService::shutdown_mcp` 并由 CLI 退出路径调用。
- 工具：`harness/tools/mcp/` 一工具一文件实现 `list_mcp_resources`、`list_mcp_resource_templates`、`read_mcp_resource`、`list_mcp_prompts`、`get_mcp_prompt`；列表工具 `server` 可选（省略时跨服务器聚合、单服务器失败隔离），读取工具 `server` 必填；输出统一附加 `EXTERNAL_MCP_CONTENT_NOTICE`；默认策略 `list_*` Low→Allow、`read_mcp_resource`/`get_mcp_prompt` Medium→Ask；内置工具 42 → 47；无协议 DTO/schema 变更。
- 规模与拆分：`client/manager.rs` 拆为 `manager/{mod,state,service,api}.rs`、`client/session.rs` 拆为 `session/{mod,service,catalog}.rs`、`mcp/client` 增加 `handler.rs`/`subscription.rs`/`catalog_mapping.rs`；`builtin_code_with_deps` 拆出 `base_tools`/`feature_tools`；所有改动过的生产文件 ≤400 行、测试 ≤500 行、生产函数 ≤50 行。

### 11.2 测试与门禁结果

| 检查 | 结果 |
|---|---|
| `cargo fmt --all` | 通过 |
| `cargo clippy --workspace --all-targets --offline -- -D warnings` | 通过 |
| `cargo test --workspace --offline --exclude oc-sandbox-native` | 通过：419 passed / 99 suites，0 failed；s19 新增 `mcp_resources_prompts` 5、`mcp_manager_sync` 3、`mcp_tools` 4、`runtime_config` 7（含 MCP 配置）、白盒 `testing::mcp` 2，既有 MCP 双代/HTTP/stdio 审批测试全部通过 |
| `cargo xtask schema --check` | 通过（无协议 DTO/schema 变更） |
| `cargo xtask check` | 通过（含 `cargo doc --workspace --no-deps`） |
| 规模检查 | 改动 Rust 文件 0 个超 400/500 行，生产函数 0 个超 50 行 |

### 11.3 状态

- s19 已按方案 A 完整实施并通过上表门禁；用户于 2026-12-29 验收通过，按规范 commit/push。
- 未纳入本批的后续项：OAuth/企业认证、Tasks 扩展、sampling/elicitation、`resources/subscribe` 单资源更新、二进制落盘、`resource_link`/`embedded resource` 自动抓取、stdio 退避重启/进程组清理、ACP/Sidecar。
