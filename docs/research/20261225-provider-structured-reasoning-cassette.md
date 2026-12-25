# 调研与决策：结构化输出、Reasoning 透传、Cassette 与真实厂商契约测试

- 日期：2026-12-25
- 关联方案：`docs/design/harness/04-Provider与模型系统.md`、`docs/design/harness/11-可观测性评测与测试.md`
- 关联规则：`AGENTS.md` 第 6、8、9、10、15 节
- 结论：统一领域事件新增带 index 的 reasoning 生命周期，`ChatRequest` 增加结构化输出声明，`ChatResponse` 与 `ChatMessage` 保留 reasoning 块；三协议按各自 wire 规范映射，结构化结果在 `complete()` 中用 `jsonschema` 严格校验。Cassette 采用 `CassetteStore` / `CassetteProvider` 端口与顺序回放装饰器，录制领域请求与事件流，不保存 HTTP Header 或凭据；不直接依赖和改造 `rig-cassette`。真实厂商契约测试默认 `#[ignore]`，必须显式提供凭据后运行。

## 1. 问题与约束

1. **结构化输出**：调用方通过统一 `StructuredOutputSpec` 声明 `name/description/schema/strict`，协议适配器映射到 OpenAI Chat `response_format`、OpenAI Responses `text.format`、Anthropic `output_config.format`；最终 JSON 必须按 JSON Schema 校验，不能只依赖提示词或静默接受非法输出。
2. **Reasoning 透传**：流式需要继续输出 reasoning 增量，完整响应需要聚合 reasoning；Anthropic 的 thinking signature、redacted thinking，以及 OpenAI Responses 的 reasoning item id、encrypted_content 必须在消息历史里原样回传，否则工具调用续轮会丢失上下文或触发 400。
3. **Cassette 回放**：测试默认不得访问真实 Provider。回放必须能复现文本、reasoning、工具调用、usage、流式错误分类与请求不匹配；Cassette 不能包含 API Key、Authorization Header 或敏感错误正文；未知版本必须拒绝。
4. **真实厂商契约测试**：普通 `cargo test` 必须完全离线；真实 API 测试以显式忽略测试和凭据环境变量 opt-in，覆盖三协议文本、工具调用、结构化输出、reasoning、usage、错误与取消语义。
5. **不兼容旧内部格式**：`ReasoningDelta(String)` 破坏性升级为带 index 的事件；不保留旧载荷兼容分支。`MessageNode` 新增 reasoning 字段时同步提升协议版本并通过 `cargo xtask schema` 再生成。
6. **组件复用优先**：结构化 schema 校验复用 `jsonschema`；HTTP/SSE 继续复用现有 `reqwest` + `sse-stream`；Cassette 的 JSON 持久化复用 `serde_json`/Tokio 文件 IO，不引入额外 VCR 框架。

## 2. 全量参考项目调研

调研快照（2026-12-25）：

| 项目 | 提交号 |
|---|---|
| aider | `5dc9490bb3` |
| claude-code | `ff48a07d37` |
| cline | `9989d14323` |
| codex | `c38deaad74` |
| crush | `815e0190c7` |
| deepseek-harness | `e018ed8b99` |
| gemini-cli | `65067659da` |
| goose | `bdaead1654` |
| openclaude | `02223d95c6` |
| opencode | `b12e47f12d` |
| openhands | `d013c64a6b` |
| pi | `a6f957f279` |
| qwen-code | `b41dd7011d` |
| rig | `96958b725c` |

### 2.1 源码级对比

| 项目 | 证据路径 | 结构化输出 / reasoning 方案 | Cassette / 录制回放 | 依赖与测试 | 借鉴与不采用 |
|---|---|---|---|---|---|
| **rig** | `references/rig/crates/rig-core/src/completion/request.rs`、`providers/openai/wire/chat.rs`、`providers/openai/responses_api/mod.rs`、`providers/anthropic/completion.rs`、`providers/anthropic/streaming.rs`、`crates/rig-cassette/README.md`、`crates/rig-cassette/src/http/mod.rs`、`scrub.rs` | `CompletionRequest.output_schema` 统一到 OpenAI Chat `response_format`、Responses `text.format`、Anthropic `output_config.format`；reasoning 保存 thinking/signature、Responses item id/encrypted_content，并在历史中原样回传 | `rig-cassette` 同时提供 effect log 与 HTTP cassette；默认 replay，记录前学习并脱敏凭据；支持 ordered/unordered、exact/shape matching、未消费交互校验、录失败回退 attempt 目录 | Rust；`rig-cassette` 依赖 `axum`、`httpdate`、`serde_yaml`、`base64`，并有大量 corpus 测试 | **采用**统一输出声明、三协议映射、reasoning 不透明字段原样回传、replay 默认与未消费校验、脱敏思维；不复制源码，不引入 Rig 专用 HTTP cassette 引擎 |
| **codex** | `references/codex/codex-rs/codex-api/src/sse/responses.rs`、`codex-rs/protocol/src/models.rs`、`codex-rs/app-server-client/src/cloud_backend/thread_title_tests.rs`、`sdk/python/tests/test_structured_output.py` | Responses `text.format` 使用 `{type:"json_schema", name, strict, schema}`；`ResponseItem::Reasoning` 保存 `id/summary/content/encrypted_content`；SSE 处理 reasoning summary/text delta 与 completed | 使用集成测试、rollout/state 快照与 fixture 驱动，不提供通用 plugin cassette 引擎 | Rust；SSE/structured output 测试覆盖事件与字段 | **采用**Responses 请求格式、reasoning item 字段与事件类型；不采用 rollout 快照作为通用 Provider cassette |
| **goose** | `references/goose/crates/oi-kit-provider-types/src/formats/openai_responses.rs`、`formats/openai.rs`、`formats/anthropic.rs`、`thinking.rs`、`request_log.rs` | `reasoning_input_item` 将 thinking 映射为 `{type:"reasoning", id, summary, encrypted_content}`；OpenAI Responses 将 `response_format.json_schema` 转 `text.format`；Anthropic 保留签名并处理 stale thinking | `request_log` 可记录请求/响应/usage，属于可选诊断日志，不是确定性回放 | Rust；大量格式单测与 streaming 单测 | **采用**thinking 历史回放结构、签名保真、Responses `response_format` 到 `text.format` 映射；不将请求日志当作 cassette |
| **pi** | `references/pi/packages/ai/src/types.ts`、`api/openai-completions.ts`、`api/openai-completions-reasoning.ts`、`api/openai-responses-shared.ts`、`api/anthropic-messages.ts` | 统一 `json_schema` 输出配置并处理 `strict:"prefer"`；OpenAI-completions 按 `reasoning_content/reasoning/reasoning_text` 回放原字段；Anthropic 处理 `thinking_delta` 与 `signature_delta` | 未见通用 cassette；依赖 provider fixture/单元测试 | TypeScript；wire/stream 测试覆盖多方言字段 | **采用**多 reasoning 字段探测、原字段回放与 thinking/signature 流模型；不引入其方言兼容表规模 |
| **opencode** | `references/opencode/packages/core/src/variant.ts`、`session/thinking-signature.ts`、`packages/core/src/aisdk-native.ts`、`specs/v2/session.md` | 对每模型描述 thinking 开关/预算/适配形状；记录 route 是否要求非空 signature；reasoning/step 事件与持久化投影分离 | 使用 session durable log 与重放语义测试，不是 provider HTTP cassette | TypeScript；thinking variant、route 测试 | **采用**thinking signature 兼容状态与“durable log 与 live delta 分离”思想；不把会话事件日志等同于模型 Cassette |
| **cline** | `references/cline/sdk/packages/shared/src/vcr.ts`、`sdk/packages/shared/src/types/vcr.ts`、`sdk/packages/llms/src/providers/vendors/interleaved-reasoning.wire.test.ts` | interleaved reasoning 模型要求历史保留 `reasoning_content`，缺失时补占位；wire 测试锁定 thinking 开关 | VCR 基于 `CLINE_VCR=record/playback` 与环境变量路径，JSON 数组 cassette，支持 SSE 回放延迟、请求体匹配 | TypeScript；`vcr.test.ts`、`provider-vcr.test.ts` | **采用**录制开关、请求体契约匹配、SSE 事件回放；不采用全局 `fetch` monkey-patch 与明文 cassette 默认行为 |
| **crush** | `references/crush/Taskfile.yaml`、`internal/workspace` 测试 | Provider 使用 Go 侧格式适配；UI 展示 thinking；未见独立结构化输出统一抽象 | Taskfile 提供 VCR cassette 重录任务，但核心层不是可复用 Rust 组件 | Go | 仅作为“录制任务可重复执行”的产品流程参考；实现排除 |
| **deepseek-harness** | `references/deepseek-harness/packages/bundle/headless/tests/json-stream.spec.ts`、`packages/llm` | 事件流区分 `thinking` 与 `text`，headless JSON 流保留 reasoning 事件 | 有 fixture/conformance 测试，未见 provider 级 cassette 核心 | TypeScript | **采用**reasoning 事件与文本分离、流事件顺序断言；实现排除 |
| **claude-code** | `references/claude-code/mods/types/claude-code.d.ts` | 类型声明暴露 structured output 与 thinking 事件语义，但无公开实现源码 | 无公开实现 | 仅类型声明 | 仅用于产品语义交叉验证，不作为实现证据 |
| **openclaude** | `references/openclaude/src/utils/thinking.ts`、`utils/tokens.ts`、`vscode-extension/.../chatProvider.js` | 明确处理 `thinking`/`redacted_thinking`、`signature_delta`、adaptive thinking 与模型能力；UI 分流 `thinking_delta` | 未见 provider cassette 核心 | TypeScript | **采用**redacted thinking 与 signature 的概念、thinking token 统计；不照搬其模型名单 |
| **aider** | `references/aider/aider` | 未见统一 structured output/reasoning 协议层；主要依赖 litellm 抽象 | 未见 cassette | Python | 排除核心实现借鉴 |
| **gemini-cli** | `references/gemini-cli/packages/core/src` | thinking 与工具/内容格式耦合在 Gemini 适配；无跨协议 typed output 端口 | 未见通用 Provider cassette | TypeScript | 排除；保留“适配器隔离厂商特性”原则 |
| **openhands** | `references/openhands/__tests__/utils/handle-event-for-ui.test.ts` 等 | UI 事件分流 `reasoning_content` 与 text；核心 provider 由外部 SDK 承担 | 未见 Provider cassette | TypeScript | 仅作为 UI 消费 reasoning 增量的语义参考 |
| **qwen-code** | `references/qwen-code/packages/core/src` | 主要复用上层 SDK；未发现独立跨协议 structured output/reasoning 抽象 | 未见通用 Provider cassette | TypeScript | 排除核心实现借鉴 |

### 2.2 横向结论

1. **结构化输出必须协议归一、结果校验**：Rig/Codex/Goose/Pi 都在 wire 层映射 `json_schema`，但领域层应只声明一次；OpenAI Responses 与 Anthropic 的字段形状不同，必须由各自 adapter 翻译。Rig 对不支持的方言选择 warning + ignore，本项目按 fail-closed 原则改为显式 `InvalidRequest`，避免“看似结构化、实际自由文本”。
2. **reasoning 分“可见增量”与“不透明回放态”**：Anthropic thinking signature、redacted thinking，OpenAI Responses reasoning item id/encrypted_content 属于 Provider 私有状态，不能在上下文压缩或消息映射中丢弃；可见文本可流式展示，私有字段只做原样透传与持久化。
3. **Cassette 的边界应在本项目 `ChatProvider` 端口**：Rig 的 HTTP cassette 非常完整，但耦合 Rig HTTP client、Axum replay server 与 YAML corpus，无法直接移植；在 `ChatProvider` 层录制 `ChatRequest` 与 `ProviderEvent` 能天然排除 Header/API Key，并稳定覆盖三协议和装饰器链。
4. **回放必须严格**：默认顺序精确匹配请求；请求不匹配、Cassette 版本未知、剩余未消费交互都必须可诊断失败，不能静默返回其他录制。
5. **真实厂商测试必须 opt-in**：Rig 默认 replay；真实录制是显式授权动作。本项目用 `#[ignore]` + 环境变量实现同一纪律，普通 CI 无网络、无凭据。

## 3. 候选组件/SDK 对比

| 能力 | 候选 | 维护/许可证 | 覆盖与适配 | 结论 |
|---|---|---|---|---|
| JSON Schema 校验 | 现有 `jsonschema = 0.67.0` | 高 star、持续维护、MIT | 已用于工具参数校验；支持 JSON Schema draft 与结构化输出校验 | **复用**；不新增校验器 |
| SSE / HTTP | 现有 `reqwest` + `sse-stream` | 参考 Agent 广泛采用 | 覆盖三协议流式与取消 | **保持** |
| Cassette | `rig-cassette` | Rig 仓库内 workspace crate，MIT | 设计完整，但强依赖 `rig-core`、Axum replay server、YAML、Rig HTTP 类型；本项目 HTTP 传输是自有 `HttpTransport`，直接依赖会引入错误抽象层 | **不直接依赖**；吸收其 replay 默认、脱敏、请求匹配、未消费校验、录制失败隔离思想 |
| Cassette | `wiremock` / `httpmock` | 成熟 Rust HTTP mock | 只能覆盖 HTTP 层，需要真实 adapter；对 `ChatProvider` 端口、模型事件、错误分类的确定性控制弱于领域 cassette | **不采用为 Provider cassette 主实现**；继续作为 HTTP transport 测试备选 |
| Cassette 存储 | `serde_json` + Tokio `fs` | 已依赖、成熟 | Cassette 是本地测试/评测数据；原子写临时文件再 rename 即可 | **复用** |
| 真实厂商契约测试 | 现有 `reqwest` + 三协议 adapter | 已依赖 | 直接对官方端点验证线上 wire 行为，避免额外 SDK 重复实现协议 | **复用**；测试本身只做编排与断言 |

## 4. 目标设计

### 4.1 领域类型

```rust
pub struct StructuredOutputSpec {
    pub name: String,
    pub description: Option<String>,
    pub schema: Value,
    pub strict: bool,
}

pub enum ReasoningKind { Text, Redacted }

pub struct ReasoningBlock {
    pub kind: ReasoningKind,
    pub text: String,
    pub signature: Option<String>,
    pub encrypted_content: Option<String>,
    pub provider_item_id: Option<String>,
}

pub struct ChatRequest {
    pub model: String,
    pub messages: Vec<ChatMessage>,
    pub tools: Vec<ToolDefinition>,
    pub structured_output: Option<StructuredOutputSpec>,
}

pub struct ChatMessage {
    // 既有字段...
    pub reasoning: Vec<ReasoningBlock>,
}

pub struct ChatResponse {
    pub content: Option<String>,
    pub reasoning: Vec<ReasoningBlock>,
    pub tool_calls: Vec<ProviderToolCall>,
    pub usage: TokenUsage,
    pub structured_output: Option<Value>,
}
```

统一事件：

```rust
ReasoningStarted { index: usize, item_id: Option<String> }
ReasoningDelta { index: usize, delta: String }
ReasoningCompleted { index: usize, block: ReasoningBlock }
```

`collect_response()` 按 index 聚合理由块；`ChatProvider::complete()` 在流结束后解析 `structured_output`，用 `jsonschema` 校验并将解析后的 JSON 写入 `ChatResponse.structured_output`。

### 4.2 三协议映射

| 统一概念 | OpenAI Chat | OpenAI Responses | Anthropic Messages |
|---|---|---|---|
| 结构化输出 | `response_format: {type:"json_schema", json_schema:{name, description?, schema, strict}}` | `text.format: {type:"json_schema", name, description?, schema, strict}` | `output_config.format: {type:"json_schema", schema}` |
| 可见 reasoning | `delta.reasoning_content`（兼容 `reasoning`） | `response.reasoning_summary_text.delta` / `reasoning_text.delta` | `content_block_start(type=thinking)` + `thinking_delta` |
| signature / opaque | 历史 `reasoning_content` | reasoning item `id` + `encrypted_content`，请求带 `include:["reasoning.encrypted_content"]` | `signature_delta` 累积；`redacted_thinking.data` 原样回传 |
| 历史回传 | assistant message `reasoning_content` | assistant 前插入 `{type:"reasoning", id, summary, encrypted_content}` | assistant content 前插入 `thinking` 或 `redacted_thinking` |

### 4.3 Cassette 端口与算法

```rust
pub trait CassetteStore: Send + Sync {
    fn load(&self, id: &CassetteId) -> CassetteFuture<'_, Result<Option<Cassette>, CassetteError>>;
    fn save(&self, cassette: &Cassette) -> CassetteFuture<'_, Result<(), CassetteError>>;
}
```

- `Cassette { version, id, interactions }`；`version` 严格等于 1，未知版本拒绝。
- 每个 interaction 保存规范化 `ChatRequest` 与 `CassetteOutcome::{Events(Vec<ProviderEvent>), Failure(ProviderErrorKind)}`；不保存 HTTP 头、API Key、原始错误正文。
- `CassetteProvider::record(store, id, inner)` 透明包装 `ChatProvider`，流结束后原子保存；若流失败只记录错误分类，不保存可能泄密的正文。
- `CassetteProvider::replay(store, id)` 按顺序消费 interaction；请求必须完全相等；失败按原错误分类重建；`remaining()` / `verify_consumed()` 用于测试收尾。
- `InMemoryCassetteStore` 用于单测；`FileCassetteStore` 用 `serde_json` + 临时文件 + rename，把 `CassetteId` 限制为 `[A-Za-z0-9_.-]+`，拒绝路径穿越。

### 4.4 真实厂商契约测试

- 测试文件：`crates/oc-core/tests/provider_vendor_contract.rs`。
- 每个测试标记 `#[ignore = "需要真实厂商凭据"]`，默认 `cargo test --workspace` 不运行。
- 环境变量：`OPENAI_API_KEY` / `OPENAI_BASE_URL` / `OPENAI_MODEL`、`OPENAI_RESPONSES_MODEL`、`ANTHROPIC_API_KEY` / `ANTHROPIC_BASE_URL` / `ANTHROPIC_MODEL`；可选 `*_EXPECT_REASONING=1` 强制断言 reasoning 非空。
- 每协议验证：文本+usage、工具调用、结构化 JSON Schema、reasoning 透传（若模型返回则断言聚合与流增量）、预取消、非法模型错误分类。
- 手工运行命令写入设计文档 04，普通 CI 永不触发。

## 5. 测试与验收

1. 三协议 SSE 契约：结构化输出请求体、reasoning 事件 sequence、signature/encrypted_content 历史回传、非法结构化输出拒绝。
2. `complete()` 聚合 reasoning 并校验 structured output；schema 不匹配返回 `ProviderError::Protocol`。
3. 消息持久化与上下文投影保留 reasoning；`oc-protocol` schema 漂移检查通过。
4. Cassette：record→replay 复现文本/reasoning/tool/usage、请求不匹配、未消费校验、版本拒绝、路径穿越拒绝、错误分类回放、文件存储重启读取。
5. 真实厂商测试为显式 ignored；无网络单测覆盖其辅助校验（环境变量缺失时给出明确错误）。

## 6. 不采纳项与后续

- 不引入 `rig-cassette`、`wiremock`、`httpmock` 作为 Provider 回放主实现，理由见候选表。
- 不实现 HTTP Wire 级 SSE 字节回放；本项目回放统一 `ProviderEvent`，协议解析正确性由离线 SSE fixture + 真实厂商契约测试覆盖。
- 不新增 reasoning 展示 UI；TUI/桌面端后续消费事件流与 `MessageNode.reasoning`。
- 不兼容旧 `ReasoningDelta(String)`、旧 `MessageNode` JSON 或旧协议版本；直接提升 `PROTOCOL_VERSION` 并重新生成 schema。

## 7. 用户确认

用户 2026-12-25 指示继续完成 H2 剩余项并严格遵循研发规范；按上述推荐方案实施。
