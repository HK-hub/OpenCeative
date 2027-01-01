# 服务端 Harness 长尾能力补齐（第一批）调研与选型

- 日期：2027-01-01
- 范围：`oc-core` Provider/Cassette/Token 计数、OTLP 日志桥接、压缩评测集、Kata microVM 出口治理、MCP OAuth 设备码与元数据文档、Cron 更新/唤醒/无人值守审批、EvalRunner 跨平台规范化。
- 关联设计：`docs/design/harness/45-长尾能力补齐（服务端）.md`；关联 ADR：`docs/adr/0054-longtail-harness-completion.md`

## 1. 问题与目标

`docs/design/harness/README.md` 的“尚待后续阶段（非客户端部分）”仍列有：OTLP 日志桥接、Cron update/无人值守审批、更多厂商 tokenizer、压缩评测集、microVM 出口白名单/代理/guest agent 资产、MCP 设备码与 OAuth 客户端元数据文档配置、EvalRunner 跨平台 cassette 规范化。目标是在不破坏现有事件/协议/存储不变量的前提下，逐项补齐并接入真实运行链路，且复用参考 Agent 已验证的依赖。

非目标：本批不实现持久 PTY supervisor、ACP/Sidecar、Cron 事件触发、跨平台/内存峰值基准与夜间作业（下一批处理）；不实现任何 TUI/桌面端 UI；不引入旧方案兼容。

## 2. 本地参考项目全量扫描（references/，2027-01-01）

| 项目 | 证据路径（提交） | 本批可借鉴点 | 结论 |
|---|---|---|---|
| claude-code | `references/claude-code`（`ff48a07`；系统提示词/行为文档） | 无人值守/非交互场景审批语义、cron 类后台任务提示；无源码可抄实现 | 语义参考 |
| openclaude | `02223d9`；`src/services/api/*`（token 计数/缓存）、`src/utils/*`（OAuth） | 模型族 tokenizer 与请求前精确计数取舍；OAuth 设备码/元数据文档流程 | 采用思路：模型感知本地编码 + 保留 Provider 精确计数端口 |
| codex | `c38deaa`；`codex-rs/core/src/tasks/*`、`codex-rs/exec/*` | Cron/后台任务无人值守审批、OTel 日志与 tracing 集成、Retry-After 与 httpdate（既有） | 采用：OTLP logs 桥接、审批默认 fail-closed |
| opencode | `b12e47f1`；`packages/core/src/session/*`、`packages/core/src/provider/*` | Cron 更新/暂停/恢复与调度重算；provider tokenizer 近似估算与精确端点分工 | 采用：更新重算 + CAS 回写语义 |
| deepseek-harness | 仓库路径 `agent-loop/src/*` | step/turn 边界、run 记录与中断恢复（已有）；本批未发现 Cron 更新协议或 OAuth 设备码实现 | 排除（不相关） |
| rig | `96958b7`；`rig-agent/src/agent/*` | 端口/适配器分层、模型族 tokenizer 组织方式（既有抽象参考） | 采用抽象思路，不复制源码 |
| qwen-code | `b41dd701`；`packages/core/src/tools/*` | 工具审批与用户交互语义；无设备码/OAuth 客户端元数据实现 | 排除 |
| grok-build | `2bdd1d6`；`crates/common/xai-tool-types` | 类型化工具/调度；无本批对应实现 | 排除 |
| minimax-code / crush / cline / aider / gemini-cli / openhands / pi / goose / system-prompts-leaks | 各自目录 + `rg` 检索 `oauth|device|otlp|tiktoken|compaction` | 未发现可复用的设备码/OTLP logs 桥接实现；cline/js-tiktoken、openclaude/tiktoken 仅作 tokenizer 实证 | 排除（除 tokenizer 实证） |

## 3. 网络检索记录（2027-01-01）

`web_search` 不可用（schema 错误），使用 `curl.exe` 直接核对官方文档/规范可达性：

| 来源 | URL | 状态 | 用途 |
|---|---|---|---|
| RFC 8628 OAuth 2.0 Device Authorization Grant | `https://www.rfc-editor.org/rfc/rfc8628` | 200 | 设备码流程、`authorization_pending`/`slow_down`/`expired_token`/`access_denied`、轮询间隔 |
| RFC 8707 Resource Indicators for OAuth 2.0 | `https://www.rfc-editor.org/rfc/rfc8707` | 200 | `resource` 参数语义校验 |
| OAuth Client ID Metadata Document 草案 | `https://datatracker.ietf.org/doc/draft-ietf-oauth-client-id-metadata-document/` | 200 | `client_metadata_url` 作为 client_id 发送、必须 https、无用户信息/片段 |
| OpenTelemetry Logs 规范 | `https://opentelemetry.io/docs/specs/otel/logs/` | 200 | OTLP Logs 语义、`/v1/logs` 信号 |
| opentelemetry-appender-tracing 文档 | `https://docs.rs/opentelemetry-appender-tracing/latest/opentelemetry_appender_tracing/` | 200 | `OpenTelemetryTracingBridge` 将 tracing 事件桥接至 OTel logs |
| tiktoken-rs 文档 | `https://docs.rs/tiktoken-rs/latest/tiktoken_rs/` | 200 | `o200k_base`/`o200k_harmony`/`cl100k_base`/`p50k_base`/`r50k_base` 编码 API |
| crates.io tiktoken-rs | `https://crates.io/crates/tiktoken-rs` | 403（反爬） | 以 docs.rs 与 Cargo.lock 版本为准 |
| Kata Containers | `https://katacontainers.io/` | 200 | Kata microVM 隔离与 guest 资产概念 |
| MCP 规范授权章节 | `https://modelcontextprotocol.io/specification/.../basic/authorization` | 000（站点抓取失败） | 以 rmcp 已实现能力与本地参考项目为准，记录抓取失败 |

外部 Agent 框架对比（基于本地 `references/` 与官方文档检索结果，逐项记录选择/排除理由）：

- **rig-core（`references/rig`）**：Ports/Adapters 与模型族能力抽象；采用“tokenizer 编码选择按模型族 + Provider 精确计数端口”的分层。
- **AgentScope**：消息/工具/流式抽象完整，但本批未提供 OAuth 设备码、OTLP logs 或 cron update 的直接实现依据；作为框架对照，不采用其具体实现。
- **LangGraph / OpenAI Agents SDK / PydanticAI / Mastra / CrewAI / LlamaIndex / Haystack**：以流式/工具/评测抽象为主，未发现设备码 OAuth 与 OTLP logs tracing 桥接的对应实现；本批不引入。
- **AutoGen / Microsoft Agent Framework / Semantic Kernel**：企业可观测性以 OpenTelemetry 为共同方向，确认 OTLP logs 桥接属于通用工程实践，具体实现仍复用 Rust 官方 crate。

## 4. 理论基础与规范映射

1. **RFC 8628（Device Authorization Grant）**：设备码获取、轮询状态机与 `slow_down` 退避；映射 `oauth_device.rs` 的轮询间隔递增与终态错误处理。
2. **RFC 8707（Resource Indicators）**：`resource` 指示符限定令牌受众；映射 `McpOAuthConfig.resource` 透传到设备码/token 请求。
3. **OAuth Client ID Metadata Document 草案（SEP-991）**：以 https 元数据 URL 充当 client_id；映射 `client_metadata_url` 校验与授权码/设备码请求。
4. **OpenTelemetry Logs 规范**：日志信号独立于 trace/metric，OTLP/HTTP 路径 `/v1/logs`；映射 `opentelemetry-appender-tracing` 桥接与 exporter 构建。
5. **SEDA（Welsh, SOSP 2001, DOI 10.1145/502034.502057）**：阶段解耦与背压；映射 Cron 更新后 `Notify` 立即重算等待，避免固定轮询延迟。
6. **压缩评测（参考 Eval 方法论：LLM-as-judge / 关键事实断言）**：以关键事实保留与 `expect_compacted` 作为确定性断言，避免仅凭长度判断摘要质量。

## 5. 开源组件成熟度与选择

| 能力 | 候选 | 选择 | 理由 |
|---|---|---|---|
| Tokenizer | `tiktoken-rs`（OpenClaude/Cline 同族）、厂商 `count_tokens` API | `tiktoken-rs` 模型族编码 + 现有 Provider 精确计数端口 | 无官方 Rust 多厂商统一精确 tokenizer；tiktoken-rs 为参考 Agent 验证的本地方案，精确计数继续走 Provider API（如 Anthropic `count_tokens`） |
| tracing→OTel logs | `opentelemetry-appender-tracing` + `opentelemetry-otlp` logs feature | 采用（与既有 `opentelemetry 0.33.1` 对齐） | 官方 crate、版本一致、无需自定义日志桥 |
| OAuth 设备码 | `rmcp` 授权管理器 + 自实现协议适配层 | 复用 `reqwest`/`rmcp` 类型与 `PersistentOAuthStore`，自研仅限流程编排 | 设备码流程与元数据发现属于薄流程层，无现成 Rust MCP 设备码 crate；按 RFC 8628 最小实现 |
| microVM 出口治理 | Kata Containers CLI/配置 | 复用 Kata 后端，新增 `--env`/代理环境与只读 guest 资产挂载 | 不自造 microVM 运行时 |
| 压缩评测 | 仓库 `evals/` Eval 框架（既有） | 扩展声明式场景 JSON | 复用既有 EvalRunner/断言 |

## 6. 方案选项

| 方案 | 描述 | 结论 |
|---|---|---|
| A（推荐） | 按项最小闭环：模型感知 tiktoken + Provider 精确计数保留；OTLP logs 桥接；Cron update + 唤醒 + 无人值守审批默认 Deny；设备码 OAuth + 元数据 URL；Kata 出口白名单/代理/guest 资产；压缩评测集与 cassette 跨平台规范化 | **采用** |
| B | 引入第三方统一 tokenizer/计费 SDK | Rust 生态无统一多厂商官方 SDK，且会引入额外网络与密钥依赖；不采用 |
| C | 暂不实现 | 与参考 Agent 差距保留；不采用 |

- Default 模式无选项式 ask-user-question 工具；按规则记录后采用推荐方案 A。

## 7. 自我否定与风险

1. **“模型感知 tiktoken 等于精确 tokenizer？”** 不等同；OpenAI 模型族编码为本地精确实现，Claude/Gemini 等仍以 Provider 精确计数端口为准，本地仅作估算。文档不得宣称所有厂商精确。
2. **“OTLP logs 桥接会不会重复安装 subscriber？”** 使用 `Once` 且仅在宿主未安装 subscriber 时桥接，避免与宿主冲突；shutdown 同步关闭 logger provider。
3. **“Cron 默认 Deny 会不会破坏既有行为？”** 仅对 `WakeSource::Cron` 生效，交互会话保持原审批策略；全量测试验证。
4. **“设备码轮询会不会忙等？”** 以服务端 `interval` 为基线，`slow_down` 递增并受配置上下限约束；测试使用本地 mock 服务验证 pending→success。
5. **“microVM 白名单是否等于强隔离？”** 白名单为环境变量注入与代理配置，强隔离仍依赖 Kata/运行时网络策略；配置校验 fail closed（要求 network=allow 等）。
