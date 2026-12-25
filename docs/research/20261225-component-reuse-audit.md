# 调研与审计：Agent 实证组件复用与无兼容治理

- 日期：2026-12-25
- 触发规则：`AGENTS.md` 第 2、9、10 节与 `docs/standards/agent-verified-components.md`
- 审计范围：Token 花费/估算、Provider 限流与重试、熔断、运行恢复；以及全仓库内部兼容层清理
- 结论：Token 花费与成本账本保留领域计算边界（与 Pi/OpenClaude/Crush/Claude Code 一致），Token 估算改用 Goose 已验证的 `tiktoken-rs 0.12.1` + `lru 0.19.2`；Retry-After 解析改用 Codex/Rig 已验证的 `httpdate 1.0.3` 并补齐 `x-ms-retry-after-ms`；限流/熔断保持 `governor`/`atomic-circuit-breaker` 并明确记录参考 Agent 未使用通用 Rust 限流/熔断 crate 的差异；恢复保持领域状态机 + SeaORM 仓储并改为严格版本校验。删除 `AgentDriver`、`Store` 门面、`PolicyEngine`、`ConfigStore`/`PersistenceError` 别名、旧 `settings`/`provider_configs` 表、旧配置键与输入别名等内部兼容债务。

## 1. 参考 Agent 依赖实证

调研快照：Codex `c38deaa`、Rig `96958b7`、Goose `bdaead1`、OpenCode `b12e47f1`、OpenClaude `02223d9`、Cline `9989d14`、Pi `a6f957f`、Crush `815e019`、DeepSeek Harness `e018ed8b`、Claude Code `ff48a07`。

| 能力 | 参考证据 | 实际依赖/实现 | 决策 |
|---|---|---|---|
| HTTP 客户端 | Codex `codex-rs/Cargo.toml:498`；Rig `Cargo.toml:354`；Goose `Cargo.toml:54` | `reqwest` | 保持 `reqwest 0.12.28` |
| 序列化/Schema | Codex `:508,:511`；Rig `:364,:365`；Goose `:56,:57` | `serde`、`schemars` | 保持 |
| HTTP-date Retry-After | Codex `codex-rs/Cargo.toml:432`；Rig `Cargo.toml:316`；Codex `files_retry_tests.rs:215-232` 覆盖 `retry-after` 与 `x-ms-retry-after-ms` | `httpdate` + 毫秒头解析 | **新增 `httpdate =1.0.3`**，补齐 `x-ms-retry-after-ms` 与 HTTP-date 测试 |
| Token 估算 | Goose `crates/goose/Cargo.toml:140`、`crates/goose/src/token_counter.rs`（`tiktoken-rs` `o200k_base` + LRU）；OpenClaude `package.json:149`（`js-tiktoken`）；Cline `evals/package.json:14`（`tiktoken`） | `tiktoken-rs` + `lru` | **新增 `tiktoken-rs =0.12.1` + `lru =0.19.2`**，替换 `ApproxTokenEstimator`（固定 2 字符/token） |
| 限流/重试 | OpenCode `packages/core/src/websearch.ts`（cooldown map + Retry-After）；DeepSeek `packages/boot/remote-config/src/controller.ts`（`retryIntervalsMs` + jitter）；Codex `async-utils/src/backoff.rs`；Goose `oi-kit-provider-types/src/retry.rs`；Rig `provider_response.rs` | 各 Agent 均按 Provider 错误分类实现重试/cooldown；未发现通用 Rust 限流 crate | 保留 `RetryPolicy`/`ExponentialBackoffRetry` 领域策略；限流使用高 star `governor =0.10.4`（GCRA keyed） |
| 熔断 | OpenCode `websearch.ts` per-provider cooldown；Codex/Goose/Pi 仅重试与延迟上限；未发现主流 Agent 使用通用 Rust 熔断 crate | 领域状态机/冷却 | 保留 `atomic-circuit-breaker =16.0.0`，并用端口隔离；候选 `tower-resilience-circuitbreaker`、`failsafe`、`reliakit-circuit` 的不选原因见 `docs/research/20261225-provider-resilience-cost.md` |
| 成本/账单 | Pi `packages/ai/src/telemetry.ts`（`pi.ai.cost` + usage cost）；OpenClaude `src/cost-tracker.ts`、`web/src/data/configuration.ts`（`modelPricing`）；Crush `internal/db/sessions.sql.go`（`cost = cost + ?`）；Cline `openrouter-provider.ts` pricing；Claude Code `claude-code.d.ts` 估算价声明 | 领域计价表 + provider-reported usage，无通用计费 crate | 保持 `CostCalculator`/`CostLedger`/`CostRecorder`（micro-USD、catalog/unknown 来源标注） |
| 恢复 | Rig `AgentRun` 可序列化状态机；Codex rollout/state；OpenCode snapshot/event；Pi JSONL 树；DeepSeek session 数据面 | 领域状态机 + 持久化/事务，无 drop-in crate | 保持 `AgentRun` + `RunSnapshot` + SeaORM；严格版本校验；不保留旧格式兼容 |
| MCP | Codex `:499`；Rig `:357`；Goose `:21`；OpenClaude `@modelcontextprotocol/sdk`；Crush `modelcontextprotocol/go-sdk` | 官方 SDK | 保持 `rmcp =3.17.0` |
| PTY/VT/which | Codex `:476,:597,:601`；OpenCode `process-daemon/Cargo.toml:16`；Rig `:414`；Goose `:75` | `portable-pty`、`vt100`、`which` | 保持 |

## 2. 审计发现与修正

### 2.1 Token 花费/估算

- **发现**：成本计算已经使用 provider-reported `TokenUsage` 与模型目录定价，符合 Pi/OpenClaude/Crush/Claude Code 的“目录估算 + 用量分离”模式；但上下文估算仍使用自定义 `ApproxTokenEstimator`（固定 2 字符/token），未复用参考 Agent 已验证的 tokenizer。
- **修正**：删除 `ApproxTokenEstimator`，新增 `TiktokenTokenEstimator`（`tiktoken-rs` `o200k_base_singleton` + 消息/工具开销 + `lru 0.19.2` 有界缓存），保持 `TokenEstimator` 端口，后续可替换 Anthropic/厂商 tokenizer。成本账本仍只使用 Provider 返回的用量，避免用估算 tokenizer 伪造账单。
- **测试**：`tests/compaction.rs`、`tests/context.rs` 改用新估算器；新增 `provider_cost.rs` 覆盖模型步、未知模型与压缩摘要记账。

### 2.2 限流与 Retry-After

- **发现**：`transport.rs` 只解析整数秒 Retry-After，缺少 Codex/Rig 支持的 HTTP-date 与 Codex 的 `x-ms-retry-after-ms`。
- **修正**：新增 `httpdate 1.0.3`；`retry_after_ms_from_headers` 优先解析 `x-ms-retry-after-ms`，回退 `retry-after` 秒/HTTP-date；HTTP-date 只接受未来时间，过去时间退回指数退避；最终等待仍受 `provider.retry.max_delay_ms` 截断。
- **合规结论**：未发现参考 Agent 使用通用 Rust 限流 crate；`governor` 是成熟 GCRA 实现，保留并记录差异。重试策略与参考 Agent 一致保留 Provider 错误分类与 Retry-After 语义，不引入额外重试框架。

### 2.3 熔断

- **发现**：参考 Agent 普遍只有 per-provider cooldown 或重试上限，没有采用通用 Rust 熔断 crate；当前 `atomic-circuit-breaker` 提供锁自由状态机、CAS 半开探测门控、显式时间注入与代际保护，并通过 `CircuitBreaker` 端口隔离。
- **合规结论**：保留 `atomic-circuit-breaker`；在调研记录中明确“参考 Agent 未采用通用 crate”的证据与候选对比，不将其伪装成 Agent 已验证依赖。半开探测取消由 RAII 守卫保守重开电路，避免名额泄漏。

### 2.4 恢复

- **发现**：恢复逻辑遵循 Rig/Codex/OpenCode/Pi/DeepSeek 的“纯状态机 + 快照/事件持久化”模式，无 drop-in Agent 恢复 crate；但内部结构使用了 `#[serde(default)]` 作为旧快照缺字段兜底，并保留 `Store` 门面与旧 `settings`/`provider_configs` 表。
- **修正**：移除 `RunSnapshot.pending_tool_calls` 与 `AgentRun.done_emitted` 的 `#[serde(default)]`，缺失字段直接拒绝；新增严格反序列化测试；删除 `Store` 门面、旧表和兼容适配器，组合根与测试直接注入 `Repositories`。
- **仍待后续**：跨仓储 `UnitOfWork` 与恢复事件/快照同事务写入属于已审核方案后续项，当前保持现有显式失败与安全终止语义，不引入旧格式兼容。

## 3. 无兼容清理清单

| 旧债务 | 处理 |
|---|---|
| `pub type AgentDriver = StateMachineAgentLoop` | 删除别名与导出，调用方统一使用 `StateMachineAgentLoop` |
| `Store` 兼容门面 + `config_adapter` + 各领域转发 | 删除 `store.rs` 与 `infrastructure/persistence/store/`；改用 `SqliteDatabase::repositories()` + `Repositories` |
| `PolicyEngine` 兼容规则封装 + `PolicyInput::simple` | 删除 `engine.rs` 与 `simple`；改为 `default_code_rules()` + `RulePolicyEvaluator` |
| `ConfigStore` 端口别名 | 统一为 `domain::repositories::ConfigRepository` |
| `PersistenceError` 导出别名 | 统一为 `StoreError` |
| 旧 `tools.web_search.base_url/api_key` 配置常量与守卫测试 | 删除常量、导出与旧键检查 |
| Web 搜索 `ddg` 别名 | 删除；只接受规范标识 `duckduckgo` |
| MCP 握手枚举 `discover`/`initialize` 输入别名 | 删除；只接受 `modern`/`legacy`/`auto` |
| 旧 `settings`、`provider_configs` 表与实体 | 删除实体、表创建、模块导出；旧多版本数据库仍由迁移 runner 明确拒绝 |
| 旧格式 `#[serde(default)]`（内部状态/快照） | 删除并新增缺失字段拒绝测试 |

外部标准兼容（JSON-RPC `PROTOCOL_VERSION` 协商、MCP Legacy/Stateless 双代协议、OpenAI 兼容端点）保留在协议/适配器边界，不属于内部兼容债务。

## 4. 验证

- 新增/修改测试：`src/testing/provider_transport.rs`、`src/testing/provider_resilience.rs`、`tests/provider_resilience.rs`、`tests/provider_cost.rs`、`tests/compaction.rs`、`tests/context.rs`、`tests/persistence_ddd.rs`、`agent_run.rs`。
- 门禁：`cargo fmt --all`、`cargo clippy --workspace --all-targets --offline -- -D warnings`、`cargo test --workspace --offline`、`cargo xtask schema --check`、`cargo xtask check`、`git diff --check`。
