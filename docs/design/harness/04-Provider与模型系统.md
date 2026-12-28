# 04 Provider 与模型系统

> 状态：已审核（2026-12-25）

## 1. 目标与非目标

目标：模型能力发现、目录、协议适配、流式归一化、结构化输出、工具调用、推理、多模态、用量成本、重试限流全部可替换、可观测、可回放。v1 首批协议：openai_chat、openai_responses、anthropic_messages。

非目标：不实现自研推理引擎；本地模型通过 OpenAI 兼容或独立 Provider 适配；不在 Provider 层处理权限或 Agent 决策。

## 2. 主流对比

| 项目 | 抽象结构 | 流式/工具调用 | 启示 |
|---|---|---|---|
| rig | `rig-core` completion/client/catalog/serve；Provider 工厂 + 模型目录 | typed completion + streamed/tool events | 目录、capability 与 wire adapter 分离 |
| Codex | `codex-api`（endpoint/sse）+ `codex-client` + provider settings/capabilities | SSE eventsource、Responses/WebSocket 路径 | 能力表显式；按协议/端点分模块 |
| OpenCode | `AI.Service` + `protocols/*` + catalog/classify | 协议文件化，事件归一化 | 一个 wire protocol 一个 adapter，厂商只是目录配置 |
| Pi | `pi-ai`：provider（auth/catalog）与 API implementation（anthropic-messages/openai-completions/openai-responses）分离 | 统一 stream 事件 | 采用 provider vs API implementation 分离；支持 handoff |
| Grok Build | `xai-grok-sampler` + `xai-grok-models` + `xai-grok-sampling-types` | 流式采样事件 + usage | 采样类型、模型目录与 HTTP client 分 crate，能力类型不混入 agent 循环 |
| DeepSeek Harness | `llm` 能力族：Service Definition + provider adapters | capability seam | LLM 能力独立成族，可按需订阅 |

## 3. 理论/规范依据

- OpenTelemetry GenAI 语义约定（`gen_ai.*`，Development 状态）：统一 span/metrics 属性，注意跟踪规范演进；
- JSON Schema / 结构化输出约束：工具参数与 structured output schema 必须严格校验；
- "Lost in the Middle"（arXiv:2307.03172）：上下文位置影响利用，目录需提供上下文窗口与缓存能力；
- AI Agents That Matter（arXiv:2407.01502）：成本必须与成功率一起度量，Provider 层记录真实/估算成本；
- OWASP LLM Top 10：防止提示注入通过 Provider 输出进入工具执行（与策略/工具层联动）。

## 4. 目标架构与接口

```text
ProviderRegistry ──> ProviderFactory ──> ChatProvider (port)
ChatProvider ──> ProtocolAdapter(port) ──> HttpTransport(port)
ProviderCatalog/ModelCatalog(port) ──> Capability { tools, streaming, vision, reasoning, json_schema, cache, context_window, max_output, cost }
ChatProvider ──> RetryPolicy / RateLimiter / CircuitBreaker / Clock
ChatProvider ──> ProviderEventStream (DeltaText/DeltaReasoning/ToolCallDelta/Usage/Finish/Error)
```

```rust
pub trait ChatProvider: Send + Sync {
    fn capabilities(&self, model: &ModelId) -> Result<ModelCapabilities, ProviderError>;
    fn stream(&self, request: ChatRequest, cancel: CancelToken) -> BoxFuture<Result<ProviderStream, ProviderError>>;
}

pub trait ProviderFactory: Send + Sync {
    fn create(&self, config: &ProviderConfig) -> Result<Arc<dyn ChatProvider>, ProviderError>;
}
pub trait ModelCatalog: Send + Sync {
    fn list(&self, filter: &ModelFilter) -> Result<Vec<ModelDescriptor>, CatalogError>;
    fn resolve(&self, alias: &ModelAlias) -> Result<ResolvedModel, CatalogError>;
}
pub trait HttpTransport: Send + Sync {
    fn send(&self, request: TransportRequest, cancel: CancelToken) -> BoxFuture<Result<TransportStream, TransportError>>;
}
```

策略接口：`RetryPolicy`、`BackoffStrategy`、`RateLimiter`、`CircuitBreaker`、`ToolCallAccumulator`（流式拼接）、`UsageNormalizer`、`CostCalculator`、`CredentialProvider`、`ProviderEventSink`。

## 5. 流式归一化算法

- 统一事件：`ResponseStarted`、`TextDelta`、`ReasoningDelta`、`ToolCallStarted/Delta/Completed`、`UsageReported`、`ResponseCompleted`、`ResponseFailed`；
- 每个 adapter 维护 accumulator：按 index/id 累积 tool name/arguments，最终校验 JSON；
- 流结束前无 `Done` 但有终止标记时按协议处理；中断/取消返回分类错误，不伪造完成；
- 超额输出、长度截断、空响应、工具参数非法成为显式 Outcome；
- 非流式 Provider 可包装为一次性事件流，保持上层统一。

## 6. 重试与降级

- 错误分类：Auth（不重试）、InvalidRequest（不重试）、RateLimit（读 Retry-After）、Transient（指数退避+抖动）、ContextOverflow（交上层压缩或显式失败）、Cancelled、ProviderInternal；
- 重试不发生在已产生部分外部副作用之后；流式请求重试需从头且不能重复消费工具；
- 模型 fallback 仅由配置显式启用（如主模型不可用时切备用），必须记录 `provider/model` 与降级事件，默认不静默切换；
- 限流支持全局/Provider/模型/凭据维度；与预算/deadline 联动。

## 7. 工业级要求

- API Key 不进入日志/事件/错误；配置 `Debug` 脱敏；凭据引用来自 `CredentialProvider`；
- HTTP 连接池、超时（连接/首字节/总时长/空闲）、响应体大小上限、取消传播；
- SSE 解析严格 UTF-8、帧上限、事件级错误、最大缓冲；
- 用量与成本：provider-reported 与 catalog 估算分离并标注来源；
- 契约测试：每种协议用录制 SSE fixture 测文本、思考、并行工具、分片参数、usage、错误、取消、空响应；
- 可观测：OTel GenAI 属性（provider/model/operation/token usage），trace 不含 prompt 原文或按脱敏策略。

## 8. 当前差距与验收

当前仅 `openai_chat` 适配器、请求/整体响应、无事件流输出、无 catalog/capability、无重试/限流/circuit、HTTP+SSE 耦合在 provider、无 anthropic/responses、无成本/结构化输出/推理字段。

验收：
- 三个协议 adapter 共用统一事件流与契约测试；
- 重试/限流/取消/超时/SSE 分片边界测试通过；
- 目录可声明模型上下文/能力/成本，Driver 不出现厂商 if/else；
- 切换 Provider/模型不修改 loop、tool、RPC 代码；日志脱敏审计通过。

## 9. 实施进展（2026-12-25）

- `ChatProvider::stream()` 返回统一 `ProviderEvent` 流（Started/TextDelta/ReasoningDelta/ToolCallStarted/ToolCallDelta/ToolCallCompleted/UsageReported/ResponseCompleted），`complete()` 默认消费事件流聚合；
- 已实现 `openai_chat`、`openai_responses`、`anthropic_messages` 三个适配器，均通过 `HttpTransport`（`ReqwestTransport`/测试替身）与共享 `SseDecoder`，支持流式工具参数拼接与用量归一化；
- `ProviderRegistry/ProviderFactory`、`StaticModelCatalog`（能力/成本元数据）、`ProviderError::kind()`（含 `CircuitOpen`）分类、`RetryPolicy`/`ExponentialBackoffRetry`/`RetryingProvider`；
- **Provider 弹性（2026-12-25）**：`harness/provider/resilience/` 提供 `RateLimiter`（复用 `governor 0.10.4` 的 GCRA keyed 令牌桶，支持 `global/provider/model/credential` 维度与可取消等待）、`CircuitBreaker`（复用 `atomic-circuit-breaker 16.0.0` 的锁自由状态机、连续失败阈值、冷却与半开探测门控，按 Provider/模型隔离）、`RateLimitedProvider`/`CircuitBreakingProvider` 装饰器，以及 `ProviderResilienceSettings` 校验；
- **装配顺序**：`build_resilient_provider` 按限流 → 熔断 → 重试（→ 协议适配器）装配；一次逻辑调用只申请一次限流许可并只计一次熔断结果，流式开始后的错误不重试；取消会穿透限流等待、重试退避与半开探测，在途 Future/事件流被提前丢弃时由 RAII 许可守卫保守重开半开探测；
- **成本治理**：`CostCalculator`/`CatalogCostCalculator`（目录 USD/百万 token 估算转为微美元整数，未知模型标记 `unknown_model` 不伪造免费）、`CostLedger`/`InMemoryCostLedger`、`CostRecorder`；Driver 普通模型步与自动压缩、`session.compact` 手动压缩均累计成本并上报 `tokens.cost_micros` 指标，`CoreService::cost_summary()` 可查询进程内账本；
- **配置化**：13 条 `provider.retry.*`、`provider.rate_limit.*`、`provider.circuit_breaker.*` 定义进入单一 baseline 种子，`RuntimeConfig::resolve` 校验后供 CLI/未来 GUI/SDK 共用；CLI 启动时按 `provider.protocol`、base URL、`credential:` 引用与弹性配置装配 Provider 与 `ProviderIdentity`；研究记录见 `docs/research/20261225-provider-resilience-cost.md`；
- **Retry-After 解析**：复用 Codex/Rig 已验证的 `httpdate 1.0.3` 解析 HTTP-date，并支持 `x-ms-retry-after-ms` 优先于 `retry-after`；秒/日期/毫秒值均受 `max_delay_ms` 截断；
- **结构化输出与 reasoning 透传（2026-12-25）**：`ChatRequest.structured_output` 统一声明 `name/description/schema/strict`，三协议分别映射到 OpenAI Chat `response_format`、OpenAI Responses `text.format`、Anthropic `output_config.format`；`ChatProvider::complete()` 用 `jsonschema` 解析并严格校验结果写入 `ChatResponse.structured_output`，非法 JSON 或 schema 不匹配返回 `ProviderError::Protocol`；`ProviderEvent` 升级为带 index 的 `ReasoningStarted/ReasoningDelta/ReasoningCompleted`，`ChatResponse.reasoning` / `ChatMessage.reasoning` 保存可见思考、Anthropic signature、redacted thinking 与 Responses item id/encrypted_content，并随消息表 `reasoning_json` 持久化、由上下文投影原样回传；`PROTOCOL_VERSION` 提升至 `2026-12-25` 并重新生成 JSON Schema；研究记录见 `docs/research/20261225-provider-structured-reasoning-cassette.md`；
- **Cassette 回放（2026-12-25）**：`harness/provider/cassette/` 提供 `CassetteStore`（`InMemoryCassetteStore`/`FileCassetteStore`）、`CassetteId`、严格版本校验与 `CassetteProvider::record/replay`；录制规范化 `ChatRequest` + `ProviderEvent` 流或稳定错误分类，不保存 HTTP Header/API Key/原始错误正文；回放默认严格顺序匹配请求，支持未消费交互校验与路径穿越拒绝；
- **真实厂商契约测试（2026-12-25）**：`tests/provider_vendor_contract.rs` 为三协议提供 `#[ignore]` opt-in 测试，覆盖文本、usage、结构化输出、工具调用、reasoning 历史回传、非法模型错误与预取消；普通 `cargo test` 不访问网络，运行方式：`OPENAI_API_KEY=... OPENAI_MODEL=... cargo test --test provider_vendor_contract -- --ignored`（Anthropic 同理设置 `ANTHROPIC_API_KEY`/`ANTHROPIC_MODEL`）；
- **持久化账单与预算（2026-12-25）**：新增 SQLite `model_calls` 表与完整 DDD（entity/mapper/`ModelCallRepository`），`CostLedger` 改为异步端口并由 `RepositoryCostLedger` 适配持久化仓储；`CoreService::cost_summary(query)` 与 `runtime.cost` RPC 支持按项目/会话/模型/时间汇总；Driver 模型步与压缩摘要逐笔落账；`BudgetManager` 强制执行工具/token/输出 token/成本/墙钟硬限制，超限返回 `tool_budget_exhausted`/`token_budget_exhausted`/`output_budget_exhausted`/`cost_budget_exhausted`/`wall_time_budget_exhausted`，异常中止不再继续工具或下一轮模型；研究记录见 `docs/research/20261225-persistent-billing-budget.md`。
- **Prompt Cache（2026-12-28）**：`PromptCacheStrategy` 以模型、系统提示与工具声明的 SHA-256 指纹生成稳定 `prompt_cache_key`（`opencreative:` + 16 字节，45 字符），并由 `harness.prompt_cache_enabled` 与 `ModelCapabilities.supports_prompt_cache` 双重门控；OpenAI Chat/Responses 注入 `prompt_cache_key`，Anthropic 在最后 tool 与 system block 写入 `cache_control: ephemeral`；三协议 usage 统一 `cache_read_tokens`/`cache_write_tokens`，`model_calls` 持久化、`CostCalculator` 分三档计价、Driver 上报 `tokens.cache_read`/`tokens.cache_write`、`runtime.cost` 暴露汇总；`PROTOCOL_VERSION` 提升至 `2026-12-28`，Cassette 版本提升至 2；研究记录见 `docs/research/20261228-prompt-cache.md`。
- **精确 Token Count（2026-12-28）**：`ChatProvider::count_tokens` 作为可选 Provider 端口；OpenAI Chat/Responses 复用已有 `tiktoken-rs`，Anthropic 使用官方 `/v1/messages/count_tokens` 端点；`ContextBudgetPlanner` 将精确/估算输入、模型上下文窗口、输出预留统一为预算计划；失败回退 estimator，开关 `harness.exact_token_counting` 默认关闭；研究记录见 `docs/research/20261228-token-counting-budget.md`。
