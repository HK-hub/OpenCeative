# 35 Harness 剩余能力补齐（编排/多模态/子代理续聊/OAuth/microVM）

- 状态：已实施（2026-12-31，方案 A；用户明确要求消除差距，选项工具在 Default 模式不可用，见调研记录 §9）
- 关联调研：`docs/research/20261231-remaining-harness-capabilities.md`
- 关联 ADR：`docs/adr/0044-harness-capability-parity.md`
- 覆盖范围：`oc-core::harness::{tool_executor,driver,tools,subagent,context,provider,mcp,execution::sandbox,telemetry}`、`oc-protocol/src/lib.rs`（工具名常量）、配置种子、测试与文档。

## 1. 目标与非目标

### 1.1 目标

1. 合并默认/作用域执行器薄构造：唯一 `assemble_tool_executor`。
2. 补齐 Turn 子阶段遥测：`context/model/tool/compaction/stop`。
3. 引入 `OuterPolicyBus`：统一 Inbox/后台/子代理/团队/Cron/问题恢复的许可与执行；Goal 续跑与 Inbox 让出收敛到 `outer_policy::continuation`。
4. 子代理续聊：`subagent_resume` 工具 + `SubagentManager::resume`，复用历史与类型元数据；补充审批镜像回归。
5. 多模态工具结果：`ToolOutput.attachments`、`read_file` 图片/PDF 内联、消息持久化/投影与三协议映射。
6. MCP 交互式 OAuth：授权码 + PKCE + 环回回调 + 受限文件令牌持久化。
7. microVM 沙箱：Kata Containers OCI runtime 后端。

### 1.2 非目标（本批明确不做）

- 持久 PTY 跨重启 supervisor / 多会话终端 / TUI 终端流（需要独立常驻进程与新工具契约，后续单独立项）。
- ACP/Sidecar、OTLP logs、Cron update/事件触发/无人值守审批、更多厂商精确 tokenizer、压缩评测集、microVM 出口代理白名单、桌面/TUI 客户端。

## 2. 关键设计

### 2.1 执行器统一

`harness/tool_executor/assembly.rs` 提供 `ToolExecutorAssembly` + `assemble_tool_executor`，`Harness` 与 `AgentLoopFactory` 都委托同一函数；策略经 `PolicyPipeline::ensure_builtin` 幂等，默认 loop 复用 `Harness.executor`。

### 2.2 子阶段遥测

`TurnStage` 扩展 `Context/Model/Tool/Compaction/Stop`：

- `model_step`：`prepare_model_context` → Context；`complete_model` → Model（每次尝试）。
- `tool_step`：整批工具执行 → Tool。
- `compact_context`（阈值/溢出）→ Compaction。
- `handle_done_step` 的 Stop Hook 评估 → Stop。
- 指标 `turn.stage.duration_ms{stage}` + span `turn.stage`；成功/取消/失败均结束计时；Compaction 嵌套在 Context 内。

### 2.3 外层策略总线

```rust
pub enum WakeSource { Inbox, Background, Subagent, Team, Cron, QuestionResume }
pub struct OuterPolicyBus { factory, turns, telemetry }
impl OuterPolicyBus {
    pub async fn try_start(&self, session_id: &str, source: WakeSource)
        -> Result<Option<SessionTurnPermit>, HarnessError>;
    pub fn request_wake(self: &Arc<Self>, session_id: impl Into<String>, source: WakeSource);
    pub async fn wait_idle(&self, session_id: &str);
}
pub struct SessionTurnPermit { /* guard + cancel + source */ }
impl SessionTurnPermit {
    pub async fn run_injected(self) -> Result<TurnStartResult, HarnessError>;
    pub async fn run_inbox(self) -> Result<TurnStartResult, HarnessError>;
}
```

- 忙碌语义保持：后台/子代理/问题恢复/Cron 在忙碌时跳过（消息已持久化，由当前/下一次模型步消费）；Inbox/Team 等待空闲。
- 遥测：`wake.started`/`wake.skipped_busy`/`wake.completed`/`wake.failed`（属性 `source`）。
- Goal 续跑决策移动到 `driver/outer_policy/continuation.rs`：目标记账 → 目标策略 → `inbox.count_pending` 优先让出（`goal.continuation.yielded{reason}`，查询失败 fail closed）。

### 2.4 子代理续聊与审批镜像

- `SubagentResumeRequest { parent_session_id, session_id, prompt, description?, run_in_background, model, parent_policy }`。
- 类型元数据恢复：扫描父会话事件流中 `SubagentStarted` 的 `subagent_session_id`/`subagent_type`；不写 `session.agent_profile`，避免触发 AgentRegistry 画像校验失败。
- 校验：父会话存在；子会话 `parent_session_id` 匹配；运行中拒绝；委派深度不得超限；`validate_request` 校验 prompt/model/description；并发信号量；模型策略经 `SubagentModelResolver`（显式模型锁定），失败不自动 fallback。
- 复用既有 `PreparedSpawn`/`run_foreground`/`start_background_prepared`，不新建子会话；后台完成仍经 `OuterPolicyBus` 唤醒。
- 审批镜像：沿用 `SessionApprovalProxy`（子会话审批改写为父会话 + `origin_session_id`/`origin_label` + 父 controller epoch 校验），新增 `subagent_approval` 集成测试固定行为。

### 2.5 多模态工具结果

- `ToolOutput` 增加 `attachments: Vec<MessageAttachment>` 与 `with_attachments`。
- `read_file`：按扩展名识别 png/jpg/jpeg/gif/webp/pdf；未超限且未带行参数时 base64 内联并返回摘要文本；超限/带行参数 fail closed 或报错；普通文本路径不变。
- 持久化：`tool_step` 把 `output.attachments` 写入工具消息（`messages.attachments_json`），与用户附件共用存储格式。
- 上下文投影：`conversation.rs` 工具消息有附件时构造 `ChatMessage::tool_parts(text + attachment parts)`。
- 协议映射：
  - Anthropic：`tool_result.content` 文本时字符串，含附件时为 text/image/document 块数组。
  - OpenAI Responses：`function_call_output.output` 文本时字符串，含附件时为 `input_text/input_image/input_file` 数组。
  - OpenAI Chat：工具文本消息 + 追加一条 user 多模态消息（仅图片映射 `image_url`，文件附件降级为说明文本），避免破坏协议约束与纯文本请求。

### 2.6 MCP 交互式 OAuth

- 配置：`McpOAuthConfig` 新增 `flow(ClientCredentials|AuthorizationCode)`、`redirect_uri?`、`open_browser`（默认 true）、`callback_timeout_ms?`（10s..=900s，默认 300s）；`client_id/client_secret_ref/scopes` 支持 serde 默认；客户端凭据模式仍强制 client_id + secret_ref。
- 授权码流程（`mcp/client/oauth.rs`）：
  1. `PersistentOAuthStore::for_server(url)` 读取缓存令牌（`mcp-oauth/<sha256(url)>.json`，Unix `0600`；不写配置/SQLite/日志）。
  2. 缓存有效 → `OAuthState::set_credentials` → `AuthorizationManager`。
  3. 无缓存/失效 → 绑定 `127.0.0.1:<port>`（配置 `redirect_uri` 仅允许环回 + 显式端口；否则随机端口 `/callback`）→ `AuthorizationRequest`（预注册 client 或 DCR，scopes/secret）→ `start_authorization` → 打日志/可选打开浏览器 → 单次 HTTP 回调解析 `code/state/iss` → `handle_callback_url` → 保存令牌 → `into_authorization_manager` 并挂载持久存储以自动刷新。
- 客户端凭据流程保持原 `ClientCredentialsConfig::ClientSecret` 路径。

### 2.7 microVM 沙箱

- `SandboxBackendId::Kata`（`kata`）+ `KataBackend`：复用 `build_run_args`，`docker run --runtime=<runtime>`，默认 `kata-runtime`，可用 `execution.sandbox.container_runtime` 覆盖；镜像由 `container_image` 必填；缺失时 fail closed；不加入 `auto` 优先级（需显式选择）。
- 配置种子允许值增加 `kata`，标签/描述同步。

## 3. 并发、取消、恢复与安全

- 外层总线 `try_start` 依赖 `TurnRegistry` 单活锁；`SessionTurnPermit` Drop 自动释放；无跨 `.await` 锁。
- OAuth 回调单次监听、超时/拒绝返回可读错误；`state`/`iss` 由 rmcp 校验；令牌文件原子替换（`.tmp` + rename）且 Unix `0600`；日志只记录授权 URL 不含令牌。
- 子代理续聊在 `prepare_resume` 阶段一次性校验归属/运行状态/深度/模型策略；运行中拒绝，不产生并发子循环。
- 多模态附件受 `max_file_read_bytes` 限制；工具结果附件仍经过结果治理与统一持久化；Provider 映射保持文本路径兼容。

## 4. 配置与兼容

- 新增配置字段均在既有 `mcp.servers` JSON 内，无新增配置键/计数；旧配置缺省 `flow=client_credentials`、`open_browser=true`、`callback_timeout_ms=None`。
- 沙箱配置键不变，`execution.sandbox.backend` 枚举增加 `kata`。
- `oc-protocol::tools` 新增 `SUBAGENT_RESUME` 常量；不改变 JSON Schema。
- 依赖：`base64 = "=0.22.1"` 提升为直接依赖（已在 lock 中）。

## 5. 影响矩阵与测试

| 领域 | 文件/符号 | 测试 |
|---|---|---|
| 执行器 | `tool_executor/assembly.rs`、`harness.rs`、`driver/assembly.rs` | 现有 harness/subagent/team/cron 回归 + 组合根测试 |
| 遥测 | `pipeline/stage.rs`、`model_step`、`tool_step`、`compaction`、`cycle` | `turn_stage_metrics`（含自动压缩） |
| 外层总线 | `driver/outer_policy/*`、`background`、`subagent`、`team`、`cron`、`inbox`、`harness.rs` | `outer_policy_bus` + 既有团队/Cron/后台/Inbox/Goal 回归 |
| 子代理 | `subagent/*`、`tools/subagent/resume.rs`、`assembly/tools.rs`、`team/prompt.rs` | `subagent_resume`、`subagent_approval`、`subagent`、`testing::subagent/team` |
| 多模态 | `tools/contract.rs`、`tools/read`、`tool_step`、`conversation.rs`、`provider/*` | `multimodal_tool_results`、`provider_p2` |
| MCP OAuth | `mcp/config.rs`、`client/oauth.rs`、`oauth_store.rs`、种子 | `mcp_p2`、`testing::mcp` |
| microVM | `sandbox/backends/kata.rs`、`types/registry`、种子 | `sandbox_backends` |

## 6. 剩余差距（明确待办）

1. 持久 PTY 跨重启 supervisor、多会话终端与 TUI 终端流（独立常驻进程 + 重连协议 + 终端工具）。
2. ACP/Sidecar、OTLP logs 桥接、Cron update/事件触发/无人值守审批、更多厂商精确 tokenizer、压缩评测集、microVM 出口代理白名单。
3. 桌面端/TUI 客户端接入（等待用户提供 UI 原型）。
