# ADR-0019：H6 OpenTelemetry TelemetrySink 适配器

- 状态：已接受（2026-12-29）
- 日期：2026-12-29
- 决策者：OpenCreative 团队（选项工具在 Default 模式不可用，已按规则记录并采用推荐方案）
- 取代：无（补全设计 11 与 H6 的 OTel Adapter 缺口）

## 背景

设计 11 要求 `TelemetrySink(port) → OTelAdapter + in-memory test sink`，并按 OpenTelemetry GenAI 语义约定统一 `gen_ai.*` span/指标属性。当前仅有 `InMemoryTelemetry`/`NoopTelemetry`：

1. 生产环境无法把 turn/model/tool span 与 token/cost/latency 指标导出到 OTLP Collector；
2. `Harness`/`CoreService` 没有遥测关闭刷出路径，长时间运行的批处理数据可能丢失；
3. `model.call`/`tool.execute` span 与 token 指标没有 `session_id` 属性，无法映射 `gen_ai.conversation.id`。

参考证据（详见 `docs/research/20261229-otel-telemetry-adapter.md`）：

- Grok Build `xai-grok-otel`：OTLP HTTP、资源属性、超时/脱敏/显式 enabled（`opentelemetry 0.32` 同族）。
- Codex `codex-rs/otel`：`OtelSettings`、OTLP HTTP binary、凭据 `[REDACTED]`、provider shutdown 测试（`opentelemetry 0.31` 同族）。
- DeepSeek Harness `packages/telemetry/otel`：不安装全局 provider、显式 endpoint、默认无 transport、关闭期限。
- AgentScope `middleware/_tracing`：GenAI 属性常量与 LLM/Agent/Tool span 分类。
- Gemini CLI `telemetry/{semantic,sanitize}.ts`：GenAI 属性映射与内容限制；Pi `packages/telemetry`：端口与适配器一致性测试。
- OpenAI Agents SDK 默认上传外部、PydanticAI 绑定 Logfire：与本项目「默认不上传、显式启用」策略相反，不采用。

## 备选方案

| 方案 | 说明 | 取舍 |
|---|---|---|
| A（推荐） | 官方 `opentelemetry/opentelemetry_sdk/opentelemetry-otlp 0.33.1` + `OtelTelemetry` 适配器 + GenAI 映射表 + 7 条显式配置（默认关闭）+ `OtelGuard` 关闭刷出 | 复用官方 SDK 的全部协议/批处理/采样/重试；端口零冲突；默认零上传；需新增 3 个官方依赖 |
| B | 引入 `tracing-opentelemetry`，把埋点迁移到 `tracing` 宏 | 与显式端口重复，需要重写全部埋点，日志可能带入内容 |
| C | 自研 OTLP/HTTP 导出器或仅日志输出 | 违反「禁止自写协议栈」与复用规则，缺少批处理/采样/标准语义 |

## 决策

采用方案 A：

1. **目录与端口**：`harness/telemetry.rs` 目录化为 `harness/telemetry/{mod,in_memory,noop}.rs` + `harness/telemetry/otel/{mod,settings,mapping,sink,exporter}.rs`；`TelemetrySink`/`SpanHandle`/`SpanSpec` 签名不变；`harness::telemetry` 导出共享属性键常量（`session_id`/`model`/`tool`）。
2. **依赖**：workspace 固定 `opentelemetry = "=0.33.1"`、`opentelemetry_sdk = "=0.33.1"`（`trace`+`metrics`）、`opentelemetry-otlp = "=0.33.1"`（`http-proto`+`reqwest-blocking-client`+`reqwest-rustls`+`tls-roots`）；`oc-core` dev-dependencies 为 `opentelemetry_sdk` 启用 `testing` feature 用于内存 exporter 测试；不引入 `tracing-opentelemetry`、`opentelemetry-semantic-conventions`、gRPC/tonic。
3. **`OtelSettings`（7 条配置，配置总数 127 → 134）**：
   - `telemetry.otel.enabled`（bool，默认 false）
   - `telemetry.otel.endpoint`（string，默认 `""`；启用时必须为 `http://` 或 `https://` URL）
   - `telemetry.otel.service_name`（string，默认 `opencreative-core`，非空 ≤128 字符）
   - `telemetry.otel.genai_provider_name`（string，默认 `openai`，非空 ≤64 字符；写入 `gen_ai.provider.name`）
   - `telemetry.otel.sample_ratio_percent`（integer 0..=100，默认 100）
   - `telemetry.otel.export_timeout_ms`（duration_ms 100..=60000，默认 10000）
   - `telemetry.otel.export_interval_ms`（duration_ms 1000..=600000，默认 60000）
   进入单一 baseline 种子、`HarnessSettings`/`RuntimeConfig` 解析与校验；热重载检测到 `telemetry` 变更时 `RestartRequirements.telemetry=true`。
4. **GenAI 映射（`mapping.rs`，纯函数）**：
   - span：`turn`→`gen_ai.invoke_agent.internal`（`invoke_agent opencreative`，SpanKind Internal）；`model.call`→`gen_ai.client.inference`（`chat <model>`，SpanKind Client，属性 `gen_ai.operation.name=chat`/`gen_ai.request.model`/`gen_ai.provider.name`/`gen_ai.conversation.id`）；`tool.execute`→`gen_ai.execute_tool`（`execute_tool <tool>`，SpanKind Internal，属性 `gen_ai.operation.name=execute_tool`/`gen_ai.tool.name`/`gen_ai.conversation.id`）；未知 span 保留原名与属性。
   - 指标：`tokens.input`/`tokens.output`/`tokens.cache_read`/`tokens.cache_write` → `gen_ai.client.inference.usage.{input_tokens,output_tokens,cache_read.input_tokens,cache_write.input_tokens}`（counter，单位 `{token}`，附 `gen_ai.operation.name=chat`、`gen_ai.provider.name`、`gen_ai.token.modality=text`、`gen_ai.request.model`）；`model.latency_ms` → `gen_ai.client.inference.duration`（histogram，秒，桶 `[0.01,0.025,0.05,0.1,0.25,0.5,1,2.5,5,10,30,60]`）；`tool.latency_ms` → `gen_ai.execute_tool.duration`（秒）；`turn.latency_ms` → `gen_ai.invoke_agent.duration`（秒）；未知指标保留原名（counter 单位 `1`，histogram 单位 `ms`）。
   - 错误：`SpanStatus::Error(code)` → `error.type=<clean(code)>` + `Status::error(clean(code))`；`clean` 去掉控制字符并截断到 128 字符。
   - 脱敏：属性键名为 `content`/`prompt`/`messages`/`arguments`/`result`/`authorization`/`api_key`/`token`/`secret`/`cookie`（大小写不敏感）时丢弃；属性值截断到 1024 字符；属性键去除控制字符。
5. **`OtelTelemetry`（`sink.rs`）**：持有 `SdkTracer`、`SdkMeter`、`gen_ai.provider.name` 配置值；`span()` 通过 `tracer.build_with_context(SpanBuilder, &Context::current())` 创建并记录起始时间，`finish()` 设置属性/状态并 `end()`；`counter()`/`histogram_ms()` 用两个 `Mutex<HashMap<&'static str, Instrument>>` 缓存 instrument（按映射后的名字与单位创建）；不安装全局 provider。
6. **导出与生命周期（`exporter.rs`）**：`build_telemetry(&OtelSettings) -> Result<TelemetrySetup, OtelSettingsError>`；启用时构建 OTLP/HTTP 导出器（`with_endpoint`/`with_protocol(Protocol::HttpBinary)`/`with_timeout` 显式覆盖环境变量）、`SdkTracerProvider`（`ParentBased(TraceIdRatioBased)` 采样 + 批处理）与 `SdkMeterProvider`（`PeriodicReader` + `Temporality::Cumulative`）；`OtelGuard` 持有两个 provider 并提供 `shutdown()`；禁用时不创建任何 exporter。`Harness` 持有 `telemetry_guard`；`CoreService::shutdown_telemetry()` 刷出并关闭；CLI `serve` 退出时调用。
7. **埋点补全**：`model.call` 与 `tool.execute` span 增加 `session_id` 属性（共享常量），供适配器映射 `gen_ai.conversation.id`。
8. **不变式**：默认关闭且零网络；配置非法启动失败；导出失败不影响业务；不采集消息正文/工具参数/审批内容；不改变配置以外的协议与工具（配置 134、工具 47、`PROTOCOL_VERSION` 保持 `2026-12-29.2`）。

## 后果

- 收益：生产可接入任意 OTLP/HTTP Collector；span/指标符合 GenAI 语义约定；默认关闭且可离线测试；关闭时刷出；配置可审计且非法 fail closed。
- 成本/约束：新增官方 OTel 依赖（含 prost/reqwest 等传递依赖）与 `Cargo.lock` 变化；`Harness`/`CoreService`/CLI 增加关闭路径；GenAI 约定为 Development 状态，升级需更新映射表；`BatchConfig::default()` 仍读取 `OTEL_BSP_*` 环境变量（端点/协议/超时已显式覆盖）。
- 后续：OTLP headers/凭据（经 `CredentialProvider` 引用）、`tracing` 日志桥接（`opentelemetry-appender-tracing`）、内容采集显式开关、EvalRunner/故障注入/性能基准。

## 验证

- 白盒：`src/testing/telemetry_otel.rs`（映射、脱敏/截断、设置校验、重启分类）。
- 集成：`tests/telemetry_otel.rs`（`InMemorySpanExporter`/`InMemoryMetricExporter` 断言映射后 span/metric；`TelemetrySink` 契约；配置解析与非法值拒绝；`Harness` 默认禁用与启用装配；`shutdown_telemetry` 完成）。
- 全量门禁：`cargo fmt --all`、`git diff --check`、`cargo clippy --workspace --all-targets --offline -- -D warnings`、`cargo test --workspace --offline --exclude oc-sandbox-native`、`cargo xtask schema --check`、`cargo xtask check`。
