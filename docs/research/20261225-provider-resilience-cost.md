# 调研与决策：Provider 限流、熔断与成本治理

- 日期：2026-12-25
- 关联方案：`docs/design/harness/04-Provider与模型系统.md`、`docs/design/harness/03-AgentLoop与运行时.md`、`docs/design/harness/14-配置中心与执行环境.md`
- 关联规则：`AGENTS.md` 第 6、9、10、15 节
- 结论：沿用已审核的 `ChatProvider` 装饰器与 trait/port 结构，H2 补齐 `RateLimiter`、`CircuitBreaker`、`CostCalculator` 与 `CostLedger`；限流复用 `governor 0.10.4` 的 GCRA 算法，熔断复用 `atomic-circuit-breaker 16.0.0` 的锁自由状态机，成本模型限定在领域计算、目录定价与进程内账本边界。所有参数进入单一 baseline 配置中心，通过 CLI/GUI/SDK 共用配置服务调整。

## 1. 问题与约束

1. Agent 会连续发起模型调用（工具循环、压缩摘要、并发会话），需要本地保护：避免瞬时打爆 Provider 配额、在连续故障时快速失败，并让成本可度量。
2. 限流必须支持全局、Provider、模型、凭据四个维度；Provider 返回的 `429`/`Retry-After` 仍由重试策略处理，本地限流只做调用准入。
3. 熔断必须区分“可重试的 Provider 故障”与认证/参数/取消等非健康问题，支持 `Closed → Open → HalfOpen → Closed`，半开探测必须限制并发，取消时不能泄漏探测名额。
4. 成本必须区分 Provider 报告的 usage 与目录估算价格，不能把估算值伪装成权威账单；金额计算必须避免浮点累计误差，单位在类型中明确。
5. 禁止硬编码默认值：重试、限流、熔断参数全部进入 `config_definitions` 种子，通过 `RuntimeConfig` 解析并校验；CLI、未来 GUI 设置页与 SDK 共用。
6. 所有跨组件能力保持端口化：`RateLimiter`、`CircuitBreaker`、`CostCalculator`、`CostLedger` 均为 trait，测试注入可控时钟与替身。
7. 优先复用生产验证过的开源 crate；仅领域组合、配置模型与 port 适配由本项目实现。

## 2. 全量参考项目调研

调研快照（2026-12-25）：

| 项目 | 提交 |
|---|---|
| aider | `5dc9490` |
| claude-code | `ff48a07` |
| cline | `9989d14` |
| codex | `c38deaa` |
| crush | `815e019` |
| deepseek-harness | `e018ed8b` |
| gemini-cli | `6506765` |
| goose | `bdaead1` |
| openclaude | `02223d9` |
| opencode | `b12e47f1` |
| openhands | `d013c64` |
| pi | `a6f957f` |
| qwen-code | `b41dd701` |
| rig | `96958b7` |

### 2.1 源码级对比

| 项目 | 证据路径 | 限流/熔断/重试设计 | 成本/用量设计 | 依赖与测试 | 借鉴与不采用 |
|---|---|---|---|---|---|
| **rig** | `references/rig/crates/rig-core/src/provider_response.rs`、`references/rig/crates/rig-core/src/provider_response/tests.rs`、`references/rig/xtask/src/cassette/spend.rs` | `FailureClass` 把 `rate_limit_error`/`rate_limit_exceeded`/`too_many_requests`/`slow_down`/`resource_exhausted`/`ThrottlingException` 与 HTTP 429 统一分类；`RetryAfter` 区分延迟与 HTTP 日期并随错误传播 | cassette 花费预算与超预算检查；usage 与请求回放分离 | Rust；`rig-core` 自建响应分类；测试覆盖 Retry-After 保留与花费阈值 | **采用**错误分类、Retry-After 传播、预算/花费可度量思想；不复制其源码与 cassette 结构 |
| **codex** | `references/codex/codex-rs/codex-api/src/telemetry.rs`、`references/codex/codex-rs/codex-api/src/files_retry_tests.rs`、`references/codex/codex-rs/codex-api/src/sse/responses_error_tests.rs` | `codex_client::RetryPolicy` + `run_with_retry` 逐次尝试遥测；Retry-After 支持毫秒/秒/HTTP-date 与 `x-ms-retry-after-ms`；terminal/quota/policy 错误不因 retry 头变为可重试；`ResponseEvent::RateLimits` | 逐次尝试遥测可关联 provider/model/错误分类 | Rust；codex-api/codex-client 分层；测试覆盖 header 优先级、畸形值、容量/overload 分类 | **采用**错误头优先、仅对可恢复错误重试、逐次尝试可观测；Retry-After HTTP-date 复用 `httpdate 1.0.3` 并补齐 `x-ms-retry-after-ms` |
| **goose** | `references/goose/crates/oi-kit-providers/src/http_status.rs`、`references/goose/crates/oi-kit-provider-types/src/retry.rs`、`references/goose/crates/oi-kit-provider-types/src/canonical.rs` | `extract_retry_after` 优先 body `error.metadata.retry_after_seconds`，回退 RFC7231 秒/HTTP-date，`MAX_RETRY_AFTER_SECS=3600` 截断；`RetryConfig` 指数退避 + 0.8~1.2 抖动；`ProviderError::RateLimitExceeded { retry_delay }` | `Pricing`/`canonical.cost` 保存 input/output/cache_read/cache_write，未知模型以 `None` 区分，不假设价格 | Rust；`http_status.rs` 单测覆盖负数/非数字/超大值/无限值；`retry.rs` 覆盖 should_retry | **采用**Retry-After 上限截断、Pricing 可缺失语义、未知价格不伪装为 0；不采用随机抖动（离线可复现优先）与 body 优先于 header 的顺序 |
| **opencode** | `references/opencode/packages/core/src/websearch.ts`、`references/opencode/packages/util/src/retry.ts`、`references/opencode/packages/data/core/src/honeycomb-backfill.ts` | per-provider cooldown map：429 使用 Retry-After/cooldown，402/432 进入 15 分钟 quota cooldown，选择时跳过冷却 provider；`retry(operation, { attempts, delay, backoff, retryIf })` + `isTransientError` | 成本以 microcents 整数列存储，避免浮点账单漂移 | TypeScript；测试覆盖 cooldown 过期、随机/顺序选择、重试谓词 | **采用**cooldown/熔断状态机与 micro 单位整数记账；不采用其 websearch 专用 cooldown 与随机选择（provider 层只做确定性重试） |
| **pi** | `references/pi/packages/ai/src/telemetry.ts`、`references/pi/packages/agent/src/agent.ts`、`references/pi/packages/ai/catalog/sources/vercel-ai-gateway.ts` | `maxRetryDelayMs` 限制 provider 建议延迟；代理层统一重试/延迟约束 | `pi.ai.cost` counter 与 usage `{input, output, cacheRead, cacheWrite, total}`；目录把 `$/token` 转 `$/M token` 并处理区间价 | TypeScript；telemetry 单测覆盖 pending/deferred 不计入 | **采用**cost counter 指标、延迟上限、USD/百万 token 统一单位；缓存 token 字段与区间价列为后续模型目录增强 |
| **openclaude** | `references/openclaude/src/cost-tracker.ts`、`references/openclaude/web/src/data/configuration.ts`、`references/openclaude/src/utils/xaiCredentials.ts` | 429/配额错误触发 `providerFallbackChain` 切换 profile；凭据刷新失败有 60s cooldown | `costUSD` 按 model/session 累计；`modelPricing` 精确 USD/1M token，含 cache 与 webSearch 单价，校验条目数/长度/价格上限（$100k/Mtoken、$1000/请求） | TypeScript；configuration 校验与 cost-tracker 累计 | **采用**成本上限校验、按模型累计、凭据失败 cooldown 思路；不默认启用 profile fallback（方案明确默认不静默切换模型） |
| **claude-code** | `references/claude-code/mods/types/claude-code.d.ts` | `rate_limit`/`overloaded`/`server_error` 可自行恢复；`SessionRateLimit` 暴露多时间窗；`modelPricing` 明确标注为估算而非权威账单 | usage 含 context/rateLimits/cost/promptCache；区分 managed/catalog/list 价格来源 | 仅类型声明快照；无公开实现源码 | **采用**明确标注“估算非权威账单”、区分价格来源、限流窗口可观测；不把类型声明当作实现证据 |
| **crush** | `references/crush/internal/workspace/client_workspace.go`、`references/crush/internal/db/sessions.sql.go`、`references/crush/internal/db/stats.sql.go`、`references/crush/internal/db/schema.json` | SSE 重连 250ms 基础/10s 上限指数退避；会话级错误恢复 | `SET cost = cost + ?` 原子累计会话成本，`SUM(cost)` 聚合统计；Pricing 落 schema | Go；SQL 与 workspace 测试 | **采用**原子加法式累计与按会话汇总的语义；当前 v1 先以实现 `CostLedger` 端口与内存实现落地，持久化模型调用表留后续阶段 |
| **cline** | `references/cline/sdk/examples/plugins/openrouter-provider.ts`、`references/cline/apps/cli/src/utils/usage-cost-display.ts` | 插件 provider 提供 pricing 元数据；CLI 按 show/hide/subscription 策略展示成本 | pricing `{input, output, cacheRead, cacheWrite}`，单位 per 1M | TypeScript；provider 插件示例与展示策略 | **采用**价格元数据随 provider/model 声明、展示策略与计算解耦；不引入其插件框架 |
| **deepseek-harness** | `references/deepseek-harness/packages/boot/remote-config/src/controller.ts`、`references/deepseek-harness/packages/llm/token-meter/src/usage-projection.ts`、`turn-usage.ts` | `retryIntervalsMs` 数组 + symmetric fractional jitter；重试事件 `llm/retry-started`/`llm/retry` 计入 usage 归属 | 按 message/retry 归属 token usage，重试同样计量 | TypeScript；usage projection 测试覆盖 retry 归属 | **采用**重试计量归属、配置化退避序列与 jitter 边界；不采用随机源（当前确定性 jitter 保持离线可复现） |
| **aider** | `references/aider/aider/exceptions.py`、`references/aider/tests/help/test_help.py` | `RateLimitError` 作为显式用户错误；测试 helper 的 `retry_with_backoff` 限制最大 15s；未发现 Provider 级熔断 | 仅用户提示，无成本累计核心实现 | Python；exception/help 测试 | 仅作为“限流错误必须可读、退避有上限”的产品语义参考；排除核心实现借鉴 |
| **openhands** | `references/openhands/__tests__/api/with-retry.test.ts`、`references/openhands/package-lock.json` | 前端 API 层 `withRetry` 仅重试 5xx/可重试错误，最终尝试后放弃；`exponential-backoff` 用于前端；有 `max_budget_per_task` 配置 | 任务级预算配置，未见成本累计核心组件 | TypeScript；withRetry 测试覆盖不重试 4xx、5xx 重试与耗尽 | 仅作为 API 重试边界参考；Provider 层限流/熔断/成本无源码级实现，排除核心借鉴 |
| **gemini-cli** | `references/gemini-cli/packages/core/src/tools/web-fetch.ts`、`packages/core/src/utils/retry.ts` | `retryWithBackoff` 与 `getRetryErrorType` 主要用于 web fetch / 工具调用；未发现 Provider 级 RateLimiter/CircuitBreaker 核心抽象 | 无独立成本账本组件 | TypeScript；retry 单测覆盖工具层 | 排除 Provider 限流/熔断核心借鉴；保留“工具层与 Provider 层重试分离”的边界 |
| **qwen-code** | `references/qwen-code/packages/core/src/utils/shell-utils.ts`、`package.json` | 仅 Web 服务层 `express-rate-limit`；Provider 侧无独立限流/熔断模块 | 有评分预算与成本展示片段，无成本累计 core | TypeScript；shell/工具测试 | 排除 Provider 限流/熔断核心借鉴 |

### 2.2 横向结论

1. **错误分类是前提**：rig/codex/goose 都把 429、Retry-After、配额/终端错误区分开；熔断只统计 `Transient`/`RateLimited`，认证/参数/上下文错误不应污染熔断状态。
2. **Retry-After 必须设上限**：goose 的 3600s 上限、pi 的 `maxRetryDelayMs` 都防止上游异常值造成长时间挂起；本项目已有 `max_delay_ms` 截断，应由配置驱动。
3. **半开探测需要并发门控**：仅布尔 `allow()` 的库在并发下半开阶段会放行过多探测；本项目选择具备 CAS/信号量探测门控的成熟实现。
4. **成本用整数微美元累计**：opencode microcents、pi/crush 的累计与汇总说明浮点仅适合单价，累计应使用整数最小货币单位；本项目采用 `micro-USD (1e-6 USD)`。
5. **估算与账单分离**：claude-code/openclaude 明确标注估算价、目录价与真实账单的差异；本项目 `CostEstimate.source` 标记 `catalog`/`unknown`，并在指标属性中保留来源。
6. **配置化与可观测**：deepseek 的重试事件、codex 的逐次尝试遥测、opencode 的 cooldown 都说明限流/重试/熔断状态必须可配置、可观测、可回放。

## 3. 候选组件/SDK 对比

版本与许可证通过 `cargo info`（rsproxy 镜像，来源 crates.io）核对：

| 能力 | 候选 | 版本/许可证/维护 | 覆盖与适配 | 结论 |
|---|---|---|---|---|
| 限流 | `governor` | `0.10.4`，MIT，boinkor-net 长期维护；GCRA 算法，支持 keyed 限流、可注入自定义 `Clock`（`FakeRelativeClock`/自定义实现），大量 Rust 服务使用 | 直接提供 quota/burst 与 keyed 状态；需要薄适配把 `Duration` 时钟映射到本项目 `Clock` | **采用**；关闭默认 `dashmap/jitter/quanta` 仅启用 `std`，降低依赖与随机性 |
| 限流 | `tower-resilience-ratelimiter` / `tower-resilience` | `0.14.0`/`0.13.0`，MIT/Apache-2.0，Tower 生态 | 面向 `Service`/中间件，需把 `ChatProvider` 包装成 Tower Service；默认使用 Tokio/系统时间，与本项目 `Clock` 和 `ChatProvider` 模型层阻抗不匹配 | 不采用为限流主实现；作为 token bucket/并发限流演进对照 |
| 限流 | `tokio-rate-limit` | `0.12.0`，MIT/Apache-2.0 | 主打 Axum/Tonic 中间件与锁自由算法，时间源与 key 维度设计以框架为中心 | 不采用；抽象层偏 HTTP 中间件 |
| 限流 | 自研 Token Bucket | 无依赖 | 需自写并发、时钟、补充速率与边界算法，容易重复造轮子 | 不采用；仅保留端口与 key 维度映射 |
| 熔断 | `atomic-circuit-breaker` | `16.0.0`，MIT，零第三方依赖，Rust 2024；提供锁自由 sliding-window、连续失败阈值、CAS 半开探测门控、显式 `*_at_ns` 时间注入、RAII guard | API 可直接传入本项目时钟纳秒值，按 key 维护 `Arc<CircuitBreaker>` 即可；生成计数器支持代际保护 | **采用**；通过领域 port 隔离第三方类型，取消探测保守重开电路 |
| 熔断 | `tower-resilience-circuitbreaker` | `0.14.0`，MIT/Apache-2.0，Tower-native，支持连续失败模型、半开信号量探测、事件监听、取消自动释放探测名额 | 功能完整，但内部使用 `std::time::Instant` 与 Tokio timer，无法注入本项目 `Clock`；需要将 Provider 包装为 `tower::Service`，与事件流/取消模型耦合 | 不采用为主实现；记录为后续若切换 Tower 中间件栈的备选 |
| 熔断 | `failsafe` | `1.3.0`，MIT，Dmexe 老牌实现；支持连续失败/成功率窗口，测试通过 thread-local `MockClock` 控时 | 半开阶段允许多个请求同时探测，无 CAS 探测门控；时间源依赖 thread-local mock 且含内部 unsafe | 不采用；半开并发语义不满足要求 |
| 熔断 | `reliakit-circuit` | `1.1.0`，MIT，零依赖 `no_std`，clock-agnostic，使用外部传入 `now: u64` | 单值状态机需外部加锁；半开阶段无探测名额限制，仅连续成功阈值 | 不采用；并发探测门控不足 |
| 重试 | 现有 `RetryPolicy` / `ExponentialBackoffRetry` | 项目内已有，已审核的 rig 风格接口；支持 `Retry-After` 与确定性抖动 | 需要重试策略接入配置、`max_attempts`/基准/上限校验；不替换公共接口 | **保留并配置化**；不引入 `backoff`/`tokio-retry`，因为两者无法自然融合 Provider 错误分类与 `Retry-After` 截断，替换会造成公共 API 破坏 |
| Retry-After HTTP-date | `httpdate` | `1.0.3`，MIT OR Apache-2.0；Codex/Rig 已在生产路径采用 | 解析 RFC HTTP-date；毫秒时间差与项目时钟/测试可解耦 | **采用**；配合 `x-ms-retry-after-ms` 与秒级 `retry-after` 优先级 |
| 成本 | 领域计算 + `ModelCatalog` | 无外部依赖 | 目录已有 `input_cost_per_million`/`output_cost_per_million`；模型定价是领域语义而非通用算法 | **领域实现** `CatalogCostCalculator` + `InMemoryCostLedger`，不引入计价框架 |

## 4. 目标设计

### 4.1 端口与类型

```rust
pub trait RateLimiter: Send + Sync {
    fn acquire(
        &self,
        keys: &[RateLimitKey],
        cancel: CancelToken,
    ) -> ProviderFuture<'_, Result<(), ProviderError>>;
}

pub trait CircuitBreaker: Send + Sync {
    fn try_acquire(&self, key: &CircuitKey, now_ms: u64) -> Result<CircuitPermit, ProviderError>;
    fn record(&self, permit: CircuitPermit, outcome: CircuitOutcome, now_ms: u64);
    fn snapshot(&self, key: &CircuitKey, now_ms: u64) -> CircuitSnapshot;
}

pub trait CostCalculator: Send + Sync {
    fn estimate(&self, model: &str, usage: TokenUsage) -> CostEstimate;
}

pub trait CostLedger: Send + Sync {
    fn record(&self, estimate: &CostEstimate);
    fn summary(&self) -> CostSummary;
}
```

- `RateLimitKey` 由 `RateLimitDimension`（`global`/`provider`/`model`/`credential`）与上下文派生；凭据维度只使用 `credential:` 引用或 `env:<NAME>` 标签，绝不包含明文密钥。
- `CircuitPermit` 为不透明许可，携带 key、代际与是否半开探测；`CircuitOutcome` 区分 `Success`、`Failure`、`Cancelled`。
- `CostEstimate` 使用 `micro_usd` 整数（1 micro-USD = 1e-6 USD），保存输入/输出/总成本、usage、`CostSource::{Catalog, UnknownModel}` 与模型标识。
- `CostSummary` 保存累计请求数、输入/输出 token、总微美元成本与按模型分组的明细。

### 4.2 装饰顺序与失败语义

```text
RateLimitedProvider
  └── CircuitBreakingProvider
        └── RetryingProvider
              └── ProviderRegistry 创建的实际协议适配器
```

- 限流位于最外层：每次逻辑模型调用先取得所有已启用维度的许可；等待超过 `max_wait_ms` 返回 `RateLimited { retry_after_ms }`，不消耗重试次数；取消立即返回 `Cancelled`。多维度按配置顺序获取，后续维度拒绝时已消耗的前置维度令牌不回退，只会更保守。
- 熔断位于重试外层：一次逻辑调用（包含重试）只计一次熔断结果，避免重试放大失败计数；`Success` 重置连续失败计数，`Failure` 仅在错误 `is_retryable()` 时记录，认证/参数/上下文错误视为上游可达；`Cancelled` 对普通调用不计数，对半开探测保守按失败处理，避免探测名额泄漏。
- 在途调用与返回流均由 RAII 许可守卫托管：调用 Future 被提前丢弃、事件流被提前 drop 或流内出现可重试错误时，守卫一定回写结果；半开探测因此不会永久占用名额。
- 重试位于最内层：仅对初始 `stream()` 失败重试，已产生流式输出后的错误不重试；`Retry-After` 受 `max_delay_ms` 截断；取消等待立即中断。
- 流式失败：熔断器包装返回的 `ProviderStream`，在流正常结束记录成功、流内可重试错误记录失败、流被提前丢弃记录取消；不会在流已产生输出后重试。

### 4.3 算法

**限流（GCRA，复用 `governor`）**

1. `Quota::per_second(max_requests_per_second).allow_burst(burst_size)` 构造 keyed limiter；
2. 自定义 `governor::clock::Clock` 适配：`Duration::from_millis(our_clock.now_ms())`；
3. 对每个 key 调用 `check_key`；首次拒绝时用 `NotUntil::wait_time_from(now)` 得到等待毫秒；
4. 若等待为 0 继续申请；等待 > 剩余预算返回 `RateLimited`；否则 `tokio::select!` 等待并响应取消；
5. 禁止固定 sleep 同步测试：测试使用 `max_wait_ms=0` 断言拒绝，或使用真实时钟与超时包裹等待路径。

**熔断（连续失败 + CAS 半开探测，复用 `atomic-circuit-breaker`）**

1. 以 `(provider, model)` 派生 `CircuitKey`，按 key 懒创建 `Arc<CircuitBreaker>`；
2. 配置连续失败阈值、冷却时长、半开最大探测数、半开成功阈值；关闭 sliding-window failure-rate 触发（避免未配置的隐性阈值）；
3. `try_acquire_at_ns` 返回决策；拒绝时把剩余冷却纳秒向上取整为毫秒并返回 `ProviderError::CircuitOpen { retry_after_ms }`；
4. 记录时先校验 permit 代际仍与当前代际一致，避免陈旧调用污染新状态；半开探测成功累计达到阈值后回路闭合；任何探测失败立即重新打开；
5. 状态快照用于测试、诊断与未来 UI 展示。

**成本（领域计算 + 目录定价）**

1. `CatalogCostCalculator` 通过 `ModelCatalog::resolve(model)` 获取 `ModelDescriptor`；
2. 微美元 = `round(tokens * price_usd_per_million)`（因为 `tokens × USD/1M × 1e6 = tokens × USD/1M`），输入/输出分别计算后饱和累加；
3. 目录未命中返回 `unknown_model`，成本为 0 但不伪装成免费；指标带 `cost_source` 区分；
4. Driver 在模型响应后计算、写入 `CostLedger`、上报 `tokens.cost_micros` 指标；`CoreService::cost_summary()` 暴露累计结果，后续由 RPC/持久化模型调用表替换内存实现；
5. 不把估算成本写入会话权威账单；真实账单需 Provider 返回或后续 `model_calls`/billing 表。

### 4.4 配置项（单一 baseline）

| key | 类型 | 默认值 | 约束 | 说明 |
|---|---|---|---|---|
| `provider.retry.max_attempts` | integer | `4` | 0..=10 | 初始请求后的最大重试次数 |
| `provider.retry.base_delay_ms` | duration_ms | `500` | 0..=60000 | 指数退避基础延迟 |
| `provider.retry.max_delay_ms` | duration_ms | `8000` | 0..=300000 | 单次退避/Retry-After 上限 |
| `provider.rate_limit.enabled` | boolean | `true` | — | 是否启用本地 Provider 限流 |
| `provider.rate_limit.max_requests_per_second` | integer | `10` | 1..=10000 | 每维度每秒补充令牌数 |
| `provider.rate_limit.burst_size` | integer | `20` | 1..=10000 | 每维度突发容量 |
| `provider.rate_limit.max_wait_ms` | duration_ms | `10000` | 0..=300000 | 准入最长等待；0 表示不等待直接返回限流错误 |
| `provider.rate_limit.dimensions` | string_list | `["global","provider","model","credential"]` | 允许项 `global/provider/model/credential` | 启用的限流维度 |
| `provider.circuit_breaker.enabled` | boolean | `true` | — | 是否启用熔断 |
| `provider.circuit_breaker.failure_threshold` | integer | `3` | 1..=1000 | 连续可重试失败阈值 |
| `provider.circuit_breaker.open_duration_ms` | duration_ms | `30000` | 1..=3600000 | 打开后冷却时长 |
| `provider.circuit_breaker.half_open_max_calls` | integer | `1` | 1..=64 | 半开最大并发探测数 |
| `provider.circuit_breaker.half_open_success_threshold` | integer | `1` | 1..=64，且不高于最大探测数 | 半开恢复所需连续成功数 |

## 5. 测试与验收

1. `src/testing/` 白盒单测：GCRA 突发/拒绝/等待/取消/维度隔离；熔断 Closed→Open→HalfOpen→Closed、冷却到期、探测并发门控、失败重开、代际保护、取消语义；成本取整（含 0 价、未知模型、溢出饱和）。
2. `crates/oc-core/tests/provider_resilience.rs`：配置种子与校验、`RuntimeConfig` 解析与非法值拒绝、MockProvider 触发限流/熔断/重试组合、流内错误、取消传播、控制器装配顺序。
3. `crates/oc-core/tests/provider_cost.rs`：Driver 模型调用后 `CostLedger` 累计、未知模型来源标注、`CoreService::cost_summary()` 可查询、重试不重复计量（只有成功响应的 usage 计量）。
4. 配置契约：`allowed_items` 校验、`base_delay_ms <= max_delay_ms`、半开成功阈值不超过最大探测数、限流维度非空且合法。
5. 全量门禁：`cargo fmt --all`、`cargo clippy --workspace --all-targets --offline -- -D warnings`、`cargo test --workspace --offline`、`cargo xtask schema --check`、`cargo xtask check`、`git diff --check`、文件/测试规模扫描。

## 6. 不采纳项与后续

- 不引入 Tower 中间件栈作为 Provider 韧性主路径：当前 Provider 是 `ChatProvider` + 事件流模型，Tower `Service` 适配会放大生命周期与取消复杂度；保留 `tower-resilience-circuitbreaker` 作为备选。
- 不引入 `backoff`/`tokio-retry` 替换现有 `RetryPolicy`：需要保留 `Retry-After` 截断与 Provider 错误分类，替换收益低于公共 API 兼容成本。
- 不实现跨进程/持久化配额与账单表：当前范围先落地进程内限流/熔断与 `CostLedger` 端口；模型调用持久化、按会话/日/项目汇总与预算硬限制留后续 H6/数据库演进。
- 不默认启用模型 fallback 或跨 Provider 自动切换：方案明确要求默认不静默切换；限流/熔断错误返回可诊断分类，由上层显式配置降级策略。
- Retry-After HTTP-date 与 `x-ms-retry-after-ms` 已按 Codex/Rig 实证落地：引入 `httpdate =1.0.3`，并补充秒/日期/毫秒头优先级与过去时间回退测试（见 `docs/research/20261225-component-reuse-audit.md`）。

## 7. 决策与确认

本记录细化的接口、配置项与依赖均落在已审核的 `04-Provider与模型系统.md` 与 `14-配置中心与执行环境.md` 边界内，未改变依赖方向、公共协议或持久化不变量，不新增 ADR/RFC。用户 2026-12-25 指示“继续按文档内容开发相关 harness 组件、方案、功能需求，并严格遵循开发规范”，本轮据此实施并记录候选组件对比决策。
