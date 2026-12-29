# 调研与决策：H6 OpenTelemetry TelemetrySink 适配器

- 日期：2026-12-29
- 关联需求/设计：`docs/design/harness/11-可观测性评测与测试.md`（目标架构 `TelemetrySink(port) → OTelAdapter + in-memory test sink`、OpenTelemetry GenAI 语义约定、§7/§8 待补 OTel Adapter）、`docs/design/harness/12-重构路线图与验收门槛.md`（H6：OTel Adapter 待补）
- 关联规则：`AGENTS.md` 第 2、3、6、9、10、11 节；`.agents/skills/technical-selection-research/SKILL.md`
- 状态：**已按方案 A 实施完成，确定性测试与全量门禁通过，用户已验收（2026-12-29）**（选项工具结果见 §8，实施结果见 §11）
- 调研结论（推荐方案 A）：
  1. **目录化与端口保持**：`harness/telemetry.rs` 演进为 `harness/telemetry/` 目录（`mod.rs` 端口/公共常量、`in_memory.rs`、`noop.rs`、`otel/`）；`TelemetrySink`/`SpanHandle`/`SpanSpec` 端口签名不变；新增 `OtelTelemetry` 实现，注入 `SdkTracer`+`SdkMeter`（**不安装全局 provider**，不读取 `OTEL_*` 自动配置）。
  2. **官方 SDK 复用**：采用 `opentelemetry = "=0.33.1"`、`opentelemetry_sdk = "=0.33.1"`（`trace`+`metrics`）、`opentelemetry-otlp = "=0.33.1"`（`http-proto` + `reqwest-blocking-client` + `reqwest-rustls` + `tls-roots`），OTLP/HTTP protobuf 为唯一导出协议；不引入 `tracing-opentelemetry`（端口已是显式模型，日志继续走 `tracing` 宏）与 `opentelemetry-semantic-conventions`（GenAI 约定已拆分为独立 Development 仓库，改用固定字符串常量映射表）。
  3. **GenAI 语义约定映射**（锚定 `open-telemetry/semantic-conventions-genai` 当前 main，Development 状态）：
     - span：`turn` → `gen_ai.invoke_agent.internal`（名称 `invoke_agent opencreative`、`gen_ai.operation.name=invoke_agent`、`gen_ai.conversation.id=session_id`）；`model.call` → `gen_ai.client.inference`（名称 `chat <model>`、`gen_ai.operation.name=chat`、`gen_ai.request.model`、`gen_ai.provider.name`、`gen_ai.conversation.id`、SpanKind=Client）；`tool.execute` → `gen_ai.execute_tool`（名称 `execute_tool <tool>`、`gen_ai.operation.name=execute_tool`、`gen_ai.tool.name`、`gen_ai.conversation.id`、SpanKind=Internal）；未知 span 保留原名与属性。
     - 指标：`tokens.input/output/cache_read/cache_write` → `gen_ai.client.inference.usage.{input_tokens,output_tokens,cache_read.input_tokens,cache_write.input_tokens}`（counter，单位 `{token}`，附 `gen_ai.operation.name=chat`、`gen_ai.provider.name`、`gen_ai.token.modality=text`、`gen_ai.request.model`）；`model.latency_ms` → `gen_ai.client.inference.duration`（histogram，单位 `s`，毫秒→秒）；`tool.latency_ms` → `gen_ai.execute_tool.duration`（`s`）；`turn.latency_ms` → `gen_ai.invoke_agent.duration`（`s`）；其余指标保留原名（counter 单位 `1`，histogram 单位 `ms`），未知属性原样透传。
     - 错误：`SpanStatus::Error(code)` → `error.type=<code>` 属性 + `Status::error(code)`；只写低基数稳定码，不记录异常事件与内容。
  4. **显式配置与默认不上传**：新增 7 条 `telemetry.otel.*` 配置（`enabled=false`、`endpoint=""`、`service_name="opencreative-core"`、`genai_provider_name="openai"`、`sample_ratio_percent=100`、`export_timeout_ms=10000`、`export_interval_ms=60000`，配置总数 127 → 134）；`enabled=true` 时 endpoint 必须是 `http(s)` URL；`enabled=false` 不创建任何 exporter/transport（保持 `InMemoryTelemetry`）；热重载检测到 `telemetry` 变更时写入 `RestartRequirements.telemetry=true`（导出器属于启动期结构）。
  5. **生命周期**：`OtelGuard` 持有 `SdkTracerProvider`/`SdkMeterProvider`，`CoreService::shutdown_telemetry()` 触发 `shutdown()` 刷出缓冲并释放 exporter；CLI `serve` 在退出时调用；`Harness` 持有 guard。
  6. **防泄露**：端口本身不含消息正文/工具参数/审批摘要；适配器再做属性键名拒绝列表（content/prompt/messages/arguments/result/authorization/api_key/token/secret/cookie）与值截断（1024 字符），属性键去控制字符；`OtelSettings` 不包含任何密钥字段。

## 1. 问题与约束

- 问题：设计 11 要求 `TelemetrySink(port) → OTelAdapter + in-memory test sink` 并遵循 GenAI 语义约定，但当前只有 `InMemoryTelemetry`/`NoopTelemetry`，生产环境无法把 span/指标导出到 OTel Collector；`Harness`/`CoreService` 没有遥测关闭刷出路径；`model.call`/`tool.execute` span 与 token 指标缺少 `session_id`（无法映射 `gen_ai.conversation.id`）。
- 目标：实现可替换的 `OtelTelemetry` 适配器与 OTLP/HTTP 导出装配，语义映射对齐 OTel GenAI 约定，配置进入配置中心，生命周期可关闭刷出，测试完全离线（SDK 内存 exporter）。
- 非目标：不引入云端遥测平台/厂商网关（Codex Statsig、Gemini GCP exporter 不复制）；不做内容捕获（prompt/messages/tool arguments 一律不采集，保持 GenAI 约定默认 `NO_CONTENT`）；不桥接 `tracing` 日志到 OTel logs（后续可复用 `opentelemetry-appender-tracing`）；不做 EvalRunner/故障注入/性能基准（H6 其余项）；不新增 RPC 协议字段。
- 不可违反的不变量：
  1. 默认关闭且不产生任何网络流量；未配置 endpoint 绝不隐式使用 SDK 环境变量默认地址（显式 `with_endpoint`/`with_protocol`/`with_timeout` 覆盖环境变量）。
  2. 不安装 OTel 全局 provider，测试与多实例互不污染；`SpanHandle::finish` 之后的 span 必须 `end()`，不得泄漏。
  3. 遥测失败不得影响业务：`TelemetrySink` 方法保持同步无返回，SDK 导出失败由 SDK 内部处理（批处理队列有界、丢弃不阻塞）。
  4. 所有可调参数进入配置中心并校验；配置非法时启动失败（fail closed），不静默降级。
  5. 日志/属性/错误不得包含消息正文、工具参数、凭据与完整环境变量；`error.type` 仅低基数稳定码。

## 2. 本地参考 Agent 全量调研

快照日期：2026-12-29。全部 `references/` 项目均检查并记录；`goose` 按用户要求降权，`system-prompts-leaks` 与遥测无直接关系。

| 项目 | 提交号 | 相关性 | 证据路径 | 设计模式/算法/数据结构 | 依赖/SDK/测试 | 可借鉴与不适用项 |
|---|---|---|---|---|---|---|
| aider | `5dc9490bb35f` | 低 | `aider/args.py`、`aider/analytics.py`（未检索到 OTel/span 实现） | 仅基础统计；无 OTel tracer/meter | Python | **不采用**：无对应机制 |
| claude-code | `ff48a07d3757` | 相关（协议侧） | `mods/types/claude-code.d.ts:1225`（`prompt.id` 与 OpenTelemetry 事件关联、`$.telemetry` 记录 API 发送给 operator 配置的 collector，`e.to` 固定为 `anthropic`） | 遥测由 operator 配置 collector；以 `prompt.id` 低基数关联 prompt 与事件 | TypeScript 类型定义 | **借鉴**：低基数关联 ID、operator 显式配置；**不采用**：其 `$.telemetry` 扩展 API |
| cline | `9989d14323e8` | 直接相关 | `sdk/packages/core/src/services/telemetry/{OpenTelemetryAdapter,OpenTelemetryProvider,ITelemetryAdapter}.ts`、`remote-config/telemetry.ts`（enabled/otlpEndpoint/otlpProtocol/metricExportInterval/logBatchSize 等配置） | 端口适配器（`ITelemetryAdapter` → `OpenTelemetryAdapter`）+ 远端配置覆盖；OTLP endpoint/协议/headers/批量参数全部显式配置 | TypeScript；`OpenTelemetryAdapter.test.ts` | **借鉴**：端口适配器 + 配置项齐全（endpoint/protocol/interval/batch）+ 测试模式；**不采用**：远端配置与 headers 下发 |
| codex | `c38deaad7415` | 直接相关（Rust 同栈） | `codex-rs/otel/{README.md,src/config.rs,src/otlp.rs,src/provider.rs,src/resource_attributes.rs,src/trace_context.rs}`、`codex-rs/otel/src/*_tests.rs`；`Cargo.toml` 依赖 `opentelemetry`/`opentelemetry_sdk`/`opentelemetry-otlp`/`opentelemetry-semantic-conventions` | `OtelSettings`（service_name/service_version/exporter/trace_exporter/metrics_exporter/resource_attributes/span_attributes）；`OtelExporter::OtlpHttp { endpoint, headers, protocol: Binary|Json, tls }`；OTLP/HTTP 与 gRPC 双协议；凭据 `Debug` 输出 `[REDACTED]`；资源属性含 service/host/os；debug 构建默认关闭内置导出；provider 关闭测试 | Rust；`provider_shutdown_tests`、`resource_attributes_tests` 等 | **借鉴**：`OtelSettings` 形状、显式 OtlpHttp(binary) 协议、资源属性、provider shutdown 测试、debug 默认关闭；**不采用**：managed gateway/OAuth headers/Statsig 内置上报 |
| crush | `815e0190c71d` | 低 | `internal/pubsub/*`、`internal/log/*` | 进程内 pubsub 与本地日志；无 OTel span/metric | Go | **不采用** |
| deepseek-harness | `e018ed8b99ec` | 直接相关（核心参考） | `packages/telemetry/otel/README.md`（独立 channel、每 channel 独立 exporter/resource/scope/queue；**不安装全局 provider**；endpoint/headers 显式，不继承环境凭据；shutdown deadline；bounded queue）、`packages/session/session-telemetry-otel/README.md`（`FEEDBACK_ONLY`/`DISABLED` 模式、`shutdownTimeoutMillis`、`maxRequestBytes`） | 显式构造 provider/exporter（不碰全局）；默认无 transport；队列有界；关闭有超时 | TypeScript；OTel JS SDK；`batch.spec.ts`/`egress.spec.ts` | **借鉴**：不安装全局 provider、显式 endpoint、默认零导出、关闭刷出有界；**不采用**：Session log/feedback 授权体系 |
| gemini-cli | `65067659da4d` | 直接相关 | `packages/core/src/telemetry/{sdk.ts,metrics.ts,semantic.ts,telemetryAttributes.ts,sanitize.ts,gcp-exporters.ts}`；引用 semconv `docs/gen-ai/gen-ai-events.md` 提交 `8b4f210f` | OTel SDK + GenAI 属性映射；内容长度限制（160KB）与 sanitize；GCP exporter | TypeScript；`sdk.test.ts`/`sanitize.test.ts` | **借鉴**：GenAI 属性映射与 sanitize 边界；**不采用**：GCP 专用 exporter 与内容采集 |
| goose | `bdaead165409` | 按用户要求降权 | `documentation/docs/guides/context-engineering/hooks.md` | 无 OTel 适配实现 | Go | **不采用**（用户明确不作为主要参考） |
| grok-build | `2bdd1d6a6369` | 直接相关（Rust 同栈） | `crates/codegen/xai-grok-otel/{Cargo.toml,src/{config,otlp,provider,redact_common,timeout,trace_context}.rs}`；workspace `opentelemetry = "0.32"`、`opentelemetry-otlp 0.32`、`opentelemetry_sdk 0.32.1`、`tracing-opentelemetry 0.33` | OTLP HTTP 客户端 + `tracing→OTLP` span 层；`OtelExporterConfig{traces_url, extra_headers, export_interval, timeout, enabled}`；`build_base_resource`（service.version/client.name/version/app.entrypoint/terminal.type）；`redact_common` 脱敏；`timeout` 限时；`trace_context` 传播 | Rust；`opentelemetry_sdk` `testing` feature 用于测试 | **借鉴**：Rust SDK 同族 API、资源属性、超时/脱敏/显式 enabled；**不采用**：tracing 桥接层（本项目端口显式）与认证 header |
| minimax-code | `83d6ef829e74` | 相关（策略侧） | `packages/config/src/telemetry-policy.ts`（opt-out 环境变量 `MCODE_DISABLE_TELEMETRY`/`DO_NOT_TRACK`、未显式 opt-in 即不上传、读取配置异常视为不上传）、`packages/local-runtime/test/unit/metrics-telemetry-privacy.test.ts` | 隐私优先策略：默认关闭、显式 opt-in、读取失败 fail closed、隐私测试 | TypeScript；隐私单测 | **借鉴**：默认关闭 + 读取失败 fail closed + 隐私测试思路；**不采用**：产品分析遥测渠道 |
| openclaude | `02223d95c6c8` | 低 | `src/utils/telemetry/{sessionTracing.ts,perfettoTracing.ts,events.ts,toolEvents.ts}`（`sessionTracing` 明确为无 `@opentelemetry` 导入的 no-op stub） | Trace/Perfetto 本地事件；当前 OTel 路径为 no-op | TypeScript；单测 | **借鉴**：遥测端口可无操作降级；**不采用**：Perfetto 本地 tracing |
| opencode | `b12e47f12dbd` | 低 | `packages/core/src/config/normalize.ts:50`（`openTelemetry` 配置键名）、`packages/core/src/integration.ts`（无 OTel 实现） | 仅有配置占位，未检索到实际 OTel provider | TypeScript | **不采用**：无实现可比 |
| openhands | `d013c64a6b05` | 低（仅前端） | `src/api/event-service/*` | 本机快照仅含前端事件服务；无 OTel 适配源码 | TypeScript/React | **不采用** |
| pi | `a6f957f279b5` | 相关（端口契约） | `packages/telemetry/README.md`（vendor-neutral `TelemetryContext`/`TelemetrySpan` 契约、`NOOP_TELEMETRY_CONTEXT`、`InMemoryTelemetryContext`、显式适配 OTel/Sentry；无全局 current-span）；`src/testing/conformance.ts`、`test/conformance.test.ts` | 端口与适配器分离 + 适配器一致性测试 + no-op/in-memory 参考实现 | TypeScript；conformance 测试 | **借鉴**：TelemetrySink 契约测试（InMemory 与 OTel 适配器共享行为断言）、no-op 默认；**不采用**：跨进程传播/span links（当前无跨进程 trace） |
| qwen-code | `b41dd7011df8` | 相关（Gemini 分支） | `scripts/telemetry_gcp.js`、`scripts/local_telemetry.js`、`packages/core/src/telemetry/*` | 与 gemini-cli 同源 OTel 遥测与本地导出 | TypeScript | **不采用**：与 gemini-cli 重复，且偏 GCP 导出 |
| rig | `96958b725c2c` | 低 | `crates/rig-vertexai/CHANGELOG.md`、`rig-reqwest/README.md`（未检索到 OTel adapter） | 无遥测端口实现 | Rust | **不采用** |
| system-prompts-leaks | `b805324127e6` | 低 | 生产提示词/schema 语料 | 无 OTel 适配实现 | 只读语料 | **不采用** |

## 3. 网络检索记录

检索日期：2026-12-29（Asia/Shanghai）。

| 日期 | 查询词/目的 | 来源 URL/文献 | 版本/提交/年份 | 关键结论 | 用于决策 |
|---|---|---|---|---|---|
| 2026-12-29 | OpenTelemetry GenAI 语义约定现状 | `https://opentelemetry.io/docs/specs/semconv/gen-ai/`（HTTP 200，提示已迁移）→ `https://github.com/open-telemetry/semantic-conventions-genai`；`docs/README.md`、`docs/gen-ai/{client-inference,execute-tool,invoke-agent}.md`、`docs/gen-ai/registry/...` | 主仓库 `semantic-conventions-genai` 当前 main；Development 状态 | GenAI 约定已从主 semconv 拆分为独立仓库；操作 span：`gen_ai.client.inference`（名称 `{gen_ai.operation.name} {gen_ai.request.model}`、SpanKind=Client）、`gen_ai.execute_tool`（名称 `execute_tool {gen_ai.tool.name}`、Internal）、`gen_ai.invoke_agent.internal`；必填属性含 `gen_ai.operation.name`/`gen_ai.provider.name`/`gen_ai.tool.name`；错误用 `error.type`；内容捕获默认 `NO_CONTENT` | §7 方案 A 的映射表与默认不采集内容 |
| 2026-12-29 | GenAI 推理指标定义 | `https://raw.githubusercontent.com/open-telemetry/semantic-conventions-genai/main/docs/gen-ai/client-inference.md`、`.../registry/metrics/gen_ai.client.inference.usage.input_tokens.md`、`.../gen_ai.client.inference.duration.md` | 同上 | 指标族为 `gen_ai.client.inference.usage.{input_tokens,output_tokens,cache_read.input_tokens,cache_write.input_tokens,reasoning.output_tokens}`（Counter，单位 `{token}`，必填 `gen_ai.operation.name`/`gen_ai.provider.name`/`gen_ai.token.modality`，条件必填 `gen_ai.request.model`）；`gen_ai.client.inference.duration` 为 Histogram，单位 `s`，建议桶 `[0.01,0.025,0.05,0.1,0.25,0.5,1,2.5,5,10,30,60]`；另有 `gen_ai.execute_tool.duration`、`gen_ai.invoke_agent.{duration,inference_calls,tool_calls}` | §7 指标映射、单位换算与桶边界 |
| 2026-12-29 | OTel Rust SDK 版本与维护 | `https://crates.io/api/v1/crates/opentelemetry`、`.../opentelemetry_sdk`、`.../opentelemetry-otlp`（HTTP 200） | 0.33.1（2026-10-09 发布，Apache-2.0；opentelemetry 388,569,301 下载、sdk 334,837,512 下载、otlp 231,753,569 下载）；`tracing-opentelemetry` 0.34.0 | 官方 SDK 活跃且下载量巨大；Rust 生态（Grok 0.32、Codex 0.31 同族）验证；三个 crate 同版本协同发布 | §6 矩阵：固定 =0.33.1 |
| 2026-12-29 | OTel Rust SDK 0.33.1 API 核对 | `https://docs.rs/opentelemetry_sdk/0.33.1/...`、`https://docs.rs/opentelemetry-otlp/0.33.1/...`；本地 registry 源码 `opentelemetry_sdk-0.33.1/src/{trace/provider.rs,metrics/meter_provider.rs,metrics/periodic_reader.rs}`、`opentelemetry-otlp-0.33.1/src/{span.rs,metric.rs,exporter/mod.rs}` | 0.33.1 | `SdkTracerProvider::builder().with_resource().with_sampler().with_batch_exporter()/with_span_processor()`；`SdkMeterProvider::builder().with_resource().with_reader(PeriodicReader::builder(exporter).with_interval(..).build())`；`SpanExporter::builder().with_http().with_endpoint().with_timeout().with_protocol(Protocol::HttpBinary).build()`；`MetricExporter::builder().with_http().with_endpoint().with_timeout().with_temporality(Temporality::Cumulative).build()`；`Tracer::build_with_context(SpanBuilder, &Context::current())`；`Span::set_attribute/set_status/end`；`Status::error(desc)`；`InMemorySpanExporter`/`InMemoryMetricExporter` + `PeriodicReader` 可做离线断言；`BatchConfig::default()` 会读取 `OTEL_BSP_*` 环境变量（端点/协议/超时由我们显式设置覆盖环境变量） | §7 方案 A 的实现 API 与测试策略 |
| 2026-12-29 | `opentelemetry-otlp` 0.33.1 特性列表 | `https://crates.io/api/v1/crates/opentelemetry-otlp/0.33.1` | 0.33.1 | 可用特性：`http-proto`、`http-json`、`reqwest-blocking-client`/`reqwest-client`、`reqwest-rustls`、`tls-roots`、`grpc-tonic`；选择 `http-proto` + `reqwest-blocking-client` + `reqwest-rustls` + `tls-roots`，避免 tonic/gRPC 依赖重量 | §7 依赖选择 |
| 2026-12-29 | `tracing-opentelemetry` 与 `opentelemetry-appender-tracing` 取舍 | `https://crates.io/api/v1/crates/tracing-opentelemetry`（0.34.0，MIT） | 0.34.0 | 用于把 `tracing` 宏桥接为 OTel span；本项目已有显式 `TelemetrySink` 端口（turn/model/tool span 由端口创建），桥接会产生重复 span 且难以逐点控制属性映射 | §7：不引入 `tracing-opentelemetry`；日志桥接列后续 |
| 2026-12-29 | 外部 Agent 框架可观测性对比 | `https://openai.github.io/openai-agents-python/tracing/`（HTTP 200）、`https://ai.pydantic.dev/logfire/`（HTTP 200）、`https://mastra.ai/docs/observability/tracing`（HTTP 200）、`https://docs.langchain.com/oss/python/langgraph/observability`（HTTP 200） | 最新文档 | OpenAI Agents SDK 内置 tracing + 可替换 exporter/processor；PydanticAI 原生集成 Logfire 并提供 OTel 导出；Mastra 提供 OTel tracing exporter；LangGraph 以回调/追踪生态为主（LangSmith/OTel） | §4 外部框架对比 |
| 2026-12-29 | 外部 Agent 框架最新提交核对 | `git ls-remote <repo> HEAD` | AgentScope `9c6e132513d6`、LangGraph `5069018864d5`、OpenAI Agents SDK `dd0cc4e44a21`、PydanticAI `8fef6b98b62d`、Mastra `d4e5ca952191`、Microsoft Agent Framework `0a4e3ab5584a` | 与 §4 快照一致 | §4 |
| 2026-12-29 | AgentScope 追踪实现 | `https://github.com/agentscope-ai/agentscope`（`9c6e132513d6`，shallow sparse clone）`src/agentscope/middleware/_tracing/{_attributes.py,_trace.py,_setup.py}` | 9c6e132513d6 | 使用 `opentelemetry.semconv._incubating.attributes.gen_ai_attributes` 常量；`trace.get_tracer("agentscope", version)`（全局 provider）；span 名 helper（`_get_agent_span_name`/`_get_llm_span_name`/`_get_tool_span_name`）；对每个工具生成 synthetic `execute_tool` span；`set_status(StatusCode.OK/ERROR, str(e))` + `record_exception(e)` | §4：GenAI 属性命名与 span 分类；不采用全局 tracer 与 `record_exception`（可能带入内容） |

## 4. 外部 Agent 框架对比

候选池按 `AGENTS.md`：rig-core、AgentScope、LangGraph、AutoGen/Microsoft Agent Framework、Semantic Kernel、OpenAI Agents SDK、PydanticAI、Mastra、CrewAI、LlamaIndex、Haystack；所有候选权重相同。

| 框架/项目 | 版本/提交 | 遥测/OTel 机制 | 依赖/组件 | 优势 | 代价/风险 | 对 OpenCreative 适配性 |
|---|---|---|---|---|---|---|
| AgentScope | `9c6e132513d6` | `middleware/_tracing`：全局 `trace.get_tracer("agentscope", version)`；gen_ai 属性常量来自 `opentelemetry.semconv._incubating`；每 LLM/Agent/Tool 调用生成 span 并带 gen_ai 操作名；`record_exception` | Python；`opentelemetry-api/sdk` | GenAI 属性完整；synthetic `execute_tool` 覆盖外部执行 | 全局 provider；异常记录可能携带内容 | **借鉴**：gen_ai 属性与 span 分类；**不采用**：全局 provider/异常内容记录 |
| PydanticAI | `8fef6b98b62d` | `logfire` 原生集成（OTel 兼容）并支持标准 OTel 导出；独立 Tracing 文档 | Python；Logfire/OTel | 开箱即用的 OTel 导出与语义属性 | 绑定 Logfire 生态；内容采集默认开启需显式关闭 | **不采用**：引入第三方遥测 SaaS SDK；借鉴「默认不采集内容」的显式开关 |
| OpenAI Agents SDK | `dd0cc4e44a21` | 内置 tracing（trace/span、processor、exporter），默认上传 OpenAI，可替换 exporter | Python | trace 层级清晰、可自定义 processor | 默认上传外部；无 GenAI semconv 映射 | **不采用**：默认上传策略与本项目「默认不上传」相反 |
| LangGraph | `5069018864d5` | 回调系统 + LangSmith/OTel 生态集成；无内建 OTel 适配器 | Python/JS | 生态丰富 | 需引入 LangSmith/额外包；图模型不同 | **不采用** |
| Mastra | `d4e5ca952191` | OTel tracing exporter 与 storage 域 | TypeScript | 与 Mastra 存储/观测一体 | TS 运行时、与本项目 Rust 栈不兼容 | **不采用** |
| Microsoft Agent Framework | `0a4e3ab5584a` | 内置 OTel 集成（.NET/Python） | .NET/Python | 官方可观测支持 | 架构与本地 Rust Core 不匹配 | **不采用** |
| rig-core | `96958b725c2c` | 无 OTel 适配器（本地 `rig` 未检索到） | Rust | — | — | **不采用** |
| Semantic Kernel / LlamaIndex / Haystack | 最新 HEAD 同前 | SK 有 OTel 集成；LlamaIndex 有 `llama-index-observability-otel`；Haystack 有 tracing（OpenTelemetry） | .NET/Python | 各自生态成熟 | 非 Rust 本地端口模型 | **排除**（记录理由） |

## 5. 理论基础、论文与标准映射

| 论文/标准/报告 | 作者/机构/年份 | 核心结论 | 落地映射 | 不适用边界 |
|---|---|---|---|---|
| OpenTelemetry GenAI Semantic Conventions（`semantic-conventions-genai`，Development） | OpenTelemetry 社区，2026（main） | 定义 GenAI 客户端推理/工具执行/Agent 调用的 span 名、必填属性、token 用量 counter 与 duration histogram；内容采集默认 `NO_CONTENT`，须显式 opt-in | 适配器映射表（span 名、`gen_ai.*` 属性、`gen_ai.client.inference.usage.*`、`gen_ai.client.inference.duration` 等）；不记录 `gen_ai.input.messages`/`gen_ai.tool.call.arguments` 等内容字段 | Development 状态，名称可能演进；本项目以常量映射表隔离，升级仅改映射模块 |
| OpenTelemetry Specification（Trace/Metrics API 与 SDK 规范） | OpenTelemetry 社区 | span 必须有显式结束；SDK 批处理有界队列；采样由 SDK 配置；导出失败不阻塞业务；不安装全局 provider 也可使用 SDK | `SpanHandle::finish` → `end()`；`SdkTracerProvider`/`SdkMeterProvider` 注入；默认关闭时零导出；`OtelGuard::shutdown` 刷出 | 分布式上下文传播（W3C traceparent）本批不涉及 |
| AI Agents That Matter（arXiv:2407.01502） | Kapoor 等，2024 | Agent 评测与工程需同时度量成功率、成本与延迟，避免只看单次演示 | 指标映射覆盖 token/成本/延迟（`tokens.*`、`model.latency_ms`、`turn.latency_ms`、`tool.latency_ms`），为后续 EvalRunner 与 SLO 提供基础 | 论文聚焦评测方法论，不规定遥测协议 |
| CoALA（arXiv:2309.02427） | Sumers 等，2023 | 语言 Agent 的工作记忆/情景记忆/决策循环需要模块化观测与归因 | `turn`/`model.call`/`tool.execute` 三类 span 与 `session_id` 低基数关联，形成单 turn 调用树 | 认知架构框架，不规定具体指标 |
| OpenTelemetry 环境变量规范（`OTEL_*`） | OpenTelemetry 社区 | 环境变量提供默认端点/协议/采样，程序化配置优先级高于环境变量 | 显式 `with_endpoint`/`with_protocol`/`with_timeout` 覆盖环境变量；关闭时不构造 exporter，不读取环境变量 | 不提供 `OTEL_EXPORTER_OTLP_ENDPOINT` 自动启用，避免意外上传 |
| ANTHROPIC 遥测设计参考（Claude Code `claude-code.d.ts`） | Anthropic，2026 | 遥测由 operator 配置 collector；以 `prompt.id` 关联事件与 prompt | 用 `gen_ai.conversation.id=session_id` 关联；所有配置来自配置中心，不内置上报端点 | 不复制其 `$.telemetry` 扩展机制 |

## 6. 候选开源组件成熟度矩阵

| 候选 | 版本 | 许可证 | stars/下载量/生产采用 | 最近 release/commit | 维护与安全 | 功能/协议覆盖 | 测试/文档 | 适配性 | 结论 |
|---|---|---|---|---|---|---|---|---|---|
| `opentelemetry` | 0.33.1 | Apache-2.0 | 388,569,301 下载；Grok 0.32 / Codex 0.31 / AgentScope（Python 同规范） | 2026-10-09 | 官方 OTel 项目，活跃 | Trace/Metrics API、Context、KeyValue | doctest/文档完善 | 与 `TelemetrySink` 端口一一对应 | **采用（固定 =0.33.1）** |
| `opentelemetry_sdk` | 0.33.1 | Apache-2.0 | 334,837,512 下载 | 2026-10-09 | 官方，活跃 | `SdkTracerProvider`/`SdkMeterProvider`、批处理、采样、`testing` feature（内存 exporter） | `trace`/`metrics` 测试完善 | 支持自定义 `SpanExporter`/`MetricReader` 做离线测试 | **采用（固定 =0.33.1，dev 启用 testing）** |
| `opentelemetry-otlp` | 0.33.1 | Apache-2.0 | 231,753,569 下载 | 2026-10-09 | 官方，活跃 | OTLP/HTTP(protobuf/json) 与 gRPC 导出器；重试/超时/压缩 | 完善 | 选择 `http-proto` + `reqwest-blocking-client` + `reqwest-rustls` + `tls-roots`，避免 tonic | **采用（固定 =0.33.1）** |
| `opentelemetry-semantic-conventions` | 0.33.1 | Apache-2.0 | 190,806,394 下载 | 2026-10-09 | 官方 | 主 semconv 常量（GenAI 已拆分到独立仓库、Development 状态） | 完善 | GenAI 名称仍在演进且 Python 侧用 `_incubating`；直接依赖会随版本来回变动 | **不采用**（以固定映射常量隔离；升级只改映射） |
| `tracing-opentelemetry` | 0.34.0 | MIT | 290,814,234 下载；Grok 0.33 使用 | 2026-09-23 | 活跃 | 把 `tracing` span/事件导出为 OTel span | 完善 | 与本项目显式 `TelemetrySink` 端口重复，产生重复 span；日志桥接可后续单独引入（`opentelemetry-appender-tracing`） | **不采用** |
| 自研轻量 OTLP 客户端 | — | — | 无 | — | 不可接受 | 需自写 protobuf/HTTP/重试 | — | 违反「禁止自写协议栈」规则 | **禁止** |

## 7. 方案对比与推荐

### 7.1 备选方案

1. **方案 A（推荐）：官方 OTel Rust SDK 适配器 + GenAI 映射 + 显式配置（默认关闭）+ `OtelGuard` 关闭刷出**
   - `harness/telemetry/otel/{settings,mapping,sink,exporter}.rs`；`OtelTelemetry` 持有 `SdkTracer`+`SdkMeter`，`TelemetrySink` 端口不变。
   - `OtelSettings`（7 条配置）进入配置中心/`HarnessSettings`/`RuntimeConfig`；`telemetry` 纳入 `RestartRequirements`。
   - `build_telemetry(&OtelSettings) -> (Arc<dyn TelemetrySink>, Option<OtelGuard>)` 在 `Harness::new` 装配；`CoreService::shutdown_telemetry()` + CLI 退出调用。
   - `model.call`/`tool.execute` span 增补 `session_id` 属性以映射 `gen_ai.conversation.id`；共享属性键常量集中在 `harness::telemetry`。
   - 测试：白盒映射/校验；SDK 内存 exporter 集成断言；端口契约（`InMemoryTelemetry` 与 `OtelTelemetry` 共享行为断言）；装配/关闭/重启项；全部离线。
   - 代价：新增 3 个官方 crate 与若干传递依赖（prost/reqwest 等）；`Cargo.lock` 变化；`Harness`/`CoreService` 小改。
   - 收益：生产可接入任意 OTLP Collector；默认零上传；语义映射与配置可审计；关闭刷出可控；测试无需网络。
2. **方案 B：引入 `tracing-opentelemetry`，用 `tracing` 宏替代 `TelemetrySink` 埋点**
   - 直接用 `tracing`/`tracing-subscriber` 桥接 OTel。
   - 代价：需要把现有全部指标/span 埋点从 `TelemetrySink` 迁移为 `tracing` 宏；指标（counter/histogram）仍需 OTel meter；桥接产生的 span 与现有显式 span 重复；日志可能带入敏感内容。
   - 收益：生态工具链统一；但迁移面大、与设计 11 的端口设计冲突。
3. **方案 C：自研 OTLP/HTTP JSON 导出器或仅日志输出**
   - 不引入 OTel SDK，自己拼 JSON/HTTP 或仅把指标写日志。
   - 代价：违反 `AGENTS.md` 第 10 节「禁止自写协议栈」；无批处理/采样/重试/资源属性标准语义；不算 OTel 适配器。
   - 收益：依赖最少；但属玩具实现。

### 7.2 推荐方案

- 推荐 **方案 A**：官方 SDK 复用程度最高、与现有 `TelemetrySink` 端口零冲突、默认不上传且可离线验证。
- 默认配置：`telemetry.otel.enabled=false`、`endpoint=""`、`service_name="opencreative-core"`、`genai_provider_name="openai"`、`sample_ratio_percent=100`、`export_timeout_ms=10000`、`export_interval_ms=60000`；`enabled=true` 要求 endpoint 为 `http://` 或 `https://` URL。
- 放弃 B 的原因：与端口设计重复且需要重写全部埋点；放弃 C 的原因：自写协议栈违反依赖与复用规则。
- 自研边界：仅实现领域映射（名称/属性/单位/脱敏）、配置模型与 SDK 装配适配；传输、编码、批处理、采样、重试全部复用官方 SDK。

## 8. 用户确认

- 确认方式：2026-12-29 拟用选项式 `message_user__request_user_input` 提交 Q1（方案 A/B/C）、Q2（默认导出开关：默认关闭需要显式启用 / 默认开启 / 仅内存）、Q3（协议范围：OTLP/HTTP protobuf / 同时支持 gRPC / 仅 JSON）。
- 工具返回：`request_user_input is unavailable in Default mode`。
- 处理：按 `AGENTS.md` 第 9 节第 8 条记录无法询问原因，采用推荐项——方案 A；默认关闭；仅 OTLP/HTTP protobuf（不引入 tonic/gRPC）。
- 关联 ADR：`docs/adr/0019-otel-telemetry-adapter.md`（用户已于 2026-12-29 验收通过，状态：已接受）。

## 9. 实现边界、风险与不采纳项

- 目标模块：
  - 遥测：`harness/telemetry/{mod,in_memory,noop}.rs`（由 `telemetry.rs` 目录化，导出不变）；`harness/telemetry/otel/{mod,settings,mapping,sink,exporter}.rs`。
  - 配置：`config_system/constants.rs` 7 个键；`seeds/telemetry.rs` + `seeds/mod.rs`；`runtime_config/resolver/base_settings.rs` 解析；`harness/settings/{model,error}.rs` 校验；`runtime_config/reload/{types,classify}.rs` 新增 `telemetry` 重启项。
  - 装配/生命周期：`harness/assembly/runtime.rs` 注入 `Arc<dyn TelemetrySink>`；`harness/assembly/{harness,parts}.rs` 构建 `OtelGuard`；`rpc/service.rs` 增加 `shutdown_telemetry()`；`crates/oc-cli/src/main.rs` 退出时调用。
  - 埋点补全：`driver/model_step.rs` 的 `model.call` span 与 `tool_executor/executor.rs` 的 `tool.execute` span 增加 `session_id` 属性；属性键集中为 `harness::telemetry` 常量。
- 失败/取消/并发/安全语义：
  1. 禁用：不构建任何 exporter/transport，`TelemetrySink` 为 `InMemoryTelemetry`，零网络。
  2. 启用但配置非法（endpoint 非 http(s)、比例越界、超时/间隔越界）：`HarnessSettings::validate` 拒绝启动；运行期重载检测到 `telemetry` 变化只标记需重启，不热重建导出器。
  3. 导出失败：SDK 批处理队列有界，满时丢弃并计数（SDK 内部），绝不阻塞 AgentLoop；`shutdown` 尝试 flush 并返回错误摘要由调用方记录。
  4. 并发：`OtelTelemetry` 的 instrument 缓存用 `std::sync::Mutex` 短临界区（不在 `.await` 中持有）；`SpanHandle` 为 `Send`，`finish` 消费句柄。
  5. 脱敏：不采集消息/参数/审批内容；属性键拒绝列表与值截断；`error.type` 截断到 128 字符并移除控制字符。
- 不采纳项：方案 B/C；`tracing-opentelemetry`；`opentelemetry-semantic-conventions` 直接依赖；gRPC/tonic；OTLP headers/凭据（后续经 `CredentialProvider` 引用）；日志桥接；内容采集；EvalRunner/故障注入（H6 后续项）。

## 10. 验收与回归计划

- 验收标准：
  1. `TelemetrySink` 端口行为不变；`InMemoryTelemetry`/`NoopTelemetry` 测试不回归。
  2. `OtelTelemetry` 使用 SDK 内存 exporter 断言：`turn`/`model.call`/`tool.execute` 映射后的 span 名称、SpanKind、`gen_ai.*` 属性、`gen_ai.conversation.id`、错误时 `error.type` 与 Error 状态；未知 span 保留原名。
  3. 指标：`tokens.*` → `gen_ai.client.inference.usage.*`（counter，含 `gen_ai.token.modality=text`/`gen_ai.operation.name`/`gen_ai.provider.name`/`gen_ai.request.model`）；`model.latency_ms`→`gen_ai.client.inference.duration`（秒）；`tool.latency_ms`→`gen_ai.execute_tool.duration`；`turn.latency_ms`→`gen_ai.invoke_agent.duration`；未知指标保留原名与单位。
  4. 脱敏：拒绝键名属性被丢弃、超长值被截断、`error.type` 控制字符被清理。
  5. 配置：7 个键默认/覆盖/范围校验；`enabled=true` 且 endpoint 空/非法被拒绝；`telemetry` 变化触发 `RestartRequirements.telemetry=true`。
  6. 装配：默认 `Harness` 不创建 OTel 导出器；合法 OTel 配置 `Harness::new` 成功且 `shutdown_telemetry()` 可完成；CLI 退出调用。
  7. 回归：配置总数 134、内置工具 47、协议不变（`PROTOCOL_VERSION` 保持 `2026-12-29.2`）；`cargo xtask check` 通过；生产文件 ≤400 行、测试 ≤500 行、函数 ≤50 行。
- 测试层级与失败路径：
  - 白盒 `src/testing/telemetry_otel.rs`：映射/脱敏/截断/校验/重启分类。
  - 集成 `tests/telemetry_otel.rs`：内存 exporter span/metric 断言、端口契约、配置解析、装配与关闭。
  - 既有遥测/驱动/工具测试回归。
- 可观测指标与回滚：`telemetry.otel.enabled=false` 即可完全关闭导出；无 schema/协议变更，回退仅删除配置与依赖；`OtelGuard::shutdown` 失败只影响刷出完整性不影响业务数据。

## 11. 实施结果与门禁（2026-12-29）

- 已按方案 A 落地：
  1. 遥测目录化：`harness/telemetry/{mod,in_memory,noop}.rs` + `harness/telemetry/otel/{mod,error,settings,mapping,sink,exporter}.rs`；`TelemetrySink`/`SpanHandle`/`SpanSpec` 端口签名不变；新增共享属性键常量 `ATTR_SESSION_ID`/`ATTR_MODEL`/`ATTR_TOOL`。
  2. 依赖：workspace 固定 `opentelemetry = "=0.33.1"`、`opentelemetry_sdk = "=0.33.1"`（`trace`+`metrics`）、`opentelemetry-otlp = "=0.33.1"`（`http-proto`+`reqwest-blocking-client`+`reqwest-rustls`+`tls-roots`）；`oc-core` dev-dependencies 为 `opentelemetry_sdk` 启用 `testing`；`Cargo.lock` 更新（新增 prost/opentelemetry 等传递依赖）。
  3. 映射与脱敏：`mapping.rs` 实现 `turn`/`model.call`/`tool.execute` → GenAI span（名称、SpanKind、`gen_ai.*` 属性）、`tokens.*` → `gen_ai.client.inference.usage.*`、`*.latency_ms` → GenAI duration histogram（秒、12 个桶边界）、未知名称透传；拒绝内容类属性键、截断值 1024 字符、清理 `error.type`（≤128 字符）。
  4. 适配器：`OtelTelemetry` 持有 `SdkTracer`+`Meter` 与 `gen_ai.provider.name`；instrument 按内部指标名缓存（`Mutex<HashMap<&'static str, _>>`）；span `build_with_context` + `finish` 设置状态并 `end()`；非有限/负值直方图样本忽略；不安装全局 provider。
  5. 导出与生命周期：`build_telemetry(&OtelSettings) -> TelemetrySetup { sink, guard }`；禁用时不创建 exporter；启用时 OTLP/HTTP protobuf（显式 `with_endpoint`（base + `/v1/traces`/`/v1/metrics`）、`Protocol::HttpBinary`、`with_timeout`、`Temporality::Cumulative`）、`ParentBased(TraceIdRatioBased)` 采样、`BatchSpanProcessor` 与 `PeriodicReader(export_interval_ms)`；`OtelGuard::shutdown()` 关闭 meter/tracer provider；`Harness` 持有 `telemetry_guard`；`CoreService::shutdown_telemetry()`；CLI `serve` 退出时调用并输出失败前缀。
  6. 配置：7 条 `telemetry.otel.*`（enabled/endpoint/service_name/genai_provider_name/sample_ratio_percent/export_timeout_ms/export_interval_ms，配置总数 127 → 134）；`OtelSettings::validate` 校验端点/名称/采样/超时/间隔；`HarnessSettingsError::{Telemetry,TelemetryInit}`；`RestartRequirements.telemetry` 纳入热重载分类。
  7. 埋点补全：`model.call` 与 `tool.execute` span 增加 `session_id` 属性（映射为 `gen_ai.conversation.id`）；`turn` span 复用共享常量。
- 测试与门禁结果：
  - 白盒 `testing::telemetry_otel` 10 项（模型/工具/turn/未知 span 映射、token counter、dur histogram、自定义指标、脱敏/截断/error.type、设置默认与端点/越界校验、重启项）。
  - 集成 `tests/telemetry_otel.rs` 6 项（内存 exporter 断言 span 名称/类型/属性/错误、token counter 与直方图单位换算/桶/NaN 忽略、`TelemetrySink` 端口契约在 InMemory 与 OTel 间一致）。
  - 集成 `tests/telemetry_otel_config.rs` 5 项（默认禁用、非法配置拒绝、启用时 OTLP/HTTP 导出到本地 mock collector 并在 shutdown 刷出 `/v1/metrics`、配置默认与非法比例拒绝、热重载标记 `restart_required.telemetry`、`Harness` 默认内存遥测、非法 OTel 设置拒绝装配）。
  - `cargo fmt --all`、`git diff --check`、`cargo clippy --workspace --all-targets --offline -- -D warnings`、`cargo test --workspace --offline --exclude oc-sandbox-native`、`cargo xtask schema --check`、`cargo xtask check`（含 `oc-sandbox-native` 与 `cargo doc --workspace --no-deps`）全部通过。
  - 规模检查：新增/修改文件均满足限制（最大测试文件 `tests/telemetry_otel.rs` 270 行、`tests/common/telemetry_otel.rs` 239 行、生产 `mapping.rs` 398 行；函数体 ≤50 行）。
- 已知未覆盖（留后续）：OTLP headers/凭据（经 `CredentialProvider`）、`tracing` 日志桥接（`opentelemetry-appender-tracing`）、内容采集显式开关、gRPC/tonic 导出、EvalRunner/故障注入/性能基准（H6 其余项）。
