# ADR-0044：Harness 能力补齐（多模态工具结果、子代理续聊、MCP OAuth、外层策略总线、microVM）

- 状态：已接受（2026-12-31）
- 关联调研：`docs/research/20261231-remaining-harness-capabilities.md`
- 关联设计：`docs/design/harness/35-Harness剩余能力补齐.md`、`docs/design/harness/34-AgentLoop编排与Harness一体化.md`

## 背景

Harness 已具备核心 Turn 循环、工具管线、策略/审批、上下文压缩、子代理、团队、Cron、后台任务、MCP 等，但存在：执行器双份薄构造、子阶段遥测缺失、外层唤醒各自实现、子代理不能续聊、工具结果仅文本、MCP 仅客户端凭据 OAuth、缺少 microVM 沙箱后端。

## 决策

1. **单一工具执行器装配**：`ToolExecutorAssembly` + `assemble_tool_executor` 作为唯一实现；默认/作用域执行器都委托它，策略保持 `ensure_builtin` 幂等。
2. **Turn 子阶段遥测**：`TurnStage` 增加 Context/Model/Tool/Compaction/Stop，在真实路径埋点；仅观测不改控制流。
3. **外层策略总线**：`OuterPolicyBus` + `SessionTurnPermit` + `WakeSource` 统一 Inbox/后台/子代理/团队/Cron/问题恢复的许可获取、注入/Inbox turn 执行与 `wake.*` 遥测；Goal 续跑/Inbox 让出集中在 `outer_policy::continuation`。
4. **子代理续聊**：新增协议工具名常量 `subagent_resume`、`SubagentResumeRequest`、`SubagentManager::resume` 与 `subagent_resume` 工具；子代理类型从父会话 `SubagentStarted` 事件恢复（不改 `sessions.agent_profile`，避免画像校验冲突）；运行中/深度超限/缺失元数据 fail closed；审批镜像继续使用 `SessionApprovalProxy` 并新增回归测试。
5. **多模态工具结果**：`ToolOutput` 增加 `attachments`，工具消息持久化附件并在上下文投影为 `ChatMessage::tool_parts`；`read_file` 内联图片/PDF（`base64 0.22.1` 直接依赖）；Anthropic/Responses 映射多模态工具结果，OpenAI Chat 将工具附件降级为后续 user 消息；纯文本路径不变以保护 cassette。
6. **MCP 交互式 OAuth**：`McpOAuthConfig` 增加 `flow/redirect_uri/open_browser/callback_timeout_ms`；授权码流程复用 rmcp `OAuthState`/`AuthorizationRequest`（PKCE/state/iss/DCR/刷新），本项目仅实现环回回调与 `mcp-oauth/<sha256(url)>.json` 受限文件（Unix `0600`）令牌持久化；客户端凭据流程保持默认。
7. **microVM 沙箱**：新增 `SandboxBackendId::Kata` 与 `KataBackend`，复用容器 run 参数，`docker --runtime=<kata-runtime|配置>`；不进入 auto 优先级；缺失镜像/运行时 fail closed。

## 备选方案

- 不引入通用 Turn 中间件/调度框架：与 Hook 总线重叠、增加契约面。
- 不自研 OAuth 协议栈：rmcp 3.17 已实现发现、PKCE、DCR、iss 校验与刷新。
- 不自研 base64/PTY/容器/microVM VMM：分别复用 `base64`、`portable-pty`、Docker、Kata Containers。
- 不将子代理类型写入 `session.agent_profile`：会触发 AgentRegistry 画像校验失败并混淆配置作用域。
- 持久 PTY supervisor 与 ACP/Sidecar 等未在本 ADR 内落地，保留为独立后续设计（需要常驻进程/协议/工具与持久化矩阵）。

## 后果

- 正面：执行器/遥测/外层调度统一；工具结果可承载图片/PDF；子代理可续聊且审批冒泡有回归；MCP 可完成浏览器 OAuth；沙箱具备 microVM 选项。
- 风险：OAuth 授权码需浏览器交互与可达授权服务器；Kata 依赖宿主 Docker + Kernel/rootfs 镜像；OpenAI Chat 工具附件需额外 user 消息；子代理续聊依赖历史事件。
- 安全：OAuth 令牌不进入配置/SQLite/日志/错误；受限文件仅存放于应用数据目录并强制 Unix `0600`；环回回调只绑定本机。
- 回退：按提交粒度回退；协议常量/配置字段为新增，保留文本路径与默认 client_credentials 行为。
