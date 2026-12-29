# ADR-0022：H6 性能/并发基准与 SLO 回归阈值

- 状态：已接受（2026-12-29，用户验收通过）
- 日期：2026-12-29
- 决策者：OpenCreative 团队（选项工具在 Default 模式不可用，已按规则记录并采用推荐方案）
- 取代：无（补全设计 11 的并发/压力测试、性能基准与 SLO 阈值缺口）

## 背景

设计 11 要求：

1. 并发/压力层覆盖多会话并发、单会话冲突、慢消费者、工具批并行、取消风暴与长事件流，并断言有界内存/队列、无死锁、无事件丢失/重复；
2. 验收项「定义 SLO 与回归阈值（成功率不下降、成本/延迟不超预算、错误率门槛）」；
3. 路线图 H6 明确「性能/并发/慢消费者/大输出/跨平台基准；SLO 与回归阈值」。

现状：工具批并行已有 `tests/tool_scheduling.rs`；EvalRunner 输出成功率/步数/token/成本/p50/p95；但缺少性能基准、并发/取消风暴/慢消费者/长事件流回归测试，以及可审阅、可执行的 SLO 阈值与门禁。

参考证据（详见 `docs/research/20261229-perf-concurrency-slo.md`）：

- Grok Build `Cargo.toml` 使用 `criterion 0.6`，PTY 基线按平台保存、15% 回归容差；
- Codex/Rig/OpenCode 使用 `divan`（`benches/` 在 CI 编译不运行）；Codex `code-mode-host` 有界通道背压与取消测试；OpenCode `plugin-browser` socket 背压不聚合无界流；Cline `hub-run-queue` 有界准入背压；
- Gemini CLI `PerfTestHarness`（预热 + 多样本 + IQR 过滤 + 中位数 + 15% 容差 + `baselines.json`）；DeepSeek Harness `benchmarks/AGENTS.md`（固定合成输入、预算为审阅常量且环境变量不可覆盖、失败重跑一次）；
- 理论：Google SRE SLO（SLI/SLO/错误预算、避免过紧 SLO）；The Tail at Scale（DOI 10.1145/2408776.2408794，尾延迟与背压隔离）。

## 备选方案

| 方案 | 说明 | 取舍 |
|---|---|---|
| A（推荐） | `criterion 0.8.2`（dev-dependency）微基准 + 确定性并发/背压/长事件流测试 + `EvalSloThresholds`/`evals/slo.json`/CLI `eval --slo` SLO 门禁 | 离线确定性 SLO 硬门禁；微基准支持基线对比但不进入共享 CI 时间门禁；新增 dev-dependency |
| B | 用 `divan` 取代 criterion | 参考 Agent 使用更多、更轻；内置基线持久化/统计比较较弱 |
| C | 不引入基准依赖，只做并发测试与 Eval SLO | 依赖最少，但缺少性能基准与热路径回归对比 |

## 决策

采用方案 A：

1. **微基准（criterion）**：
   - workspace 固定 `criterion = "=0.8.2"`（`default-features = false, features = ["cargo_bench_support"]`），仅 `oc-core` dev-dependency；
   - `crates/oc-core/benches/harness_hot_paths.rs` 覆盖 `AgentRun` 状态机、`RulePolicyEvaluator` 策略评估、`TiktokenTokenEstimator`（未缓存/缓存路径）、`DefaultContextBudgetPlanner`、`RecentTokenCutPointSelector` 压缩切点；
   - 仅通过 `cargo bench -p oc-core --bench harness_hot_paths -- --save-baseline <name>` 与 `--baseline <name>` 做人工/夜间基线对比；共享 CI 不在 `cargo test`/`xtask check` 中运行基准计时（遵循 Rig 的「CI 编译基准不运行」实践）。
2. **并发/压力与慢消费者测试**：
   - `tests/concurrency_stress.rs`：8 会话并发 turn（各自事件连续、消息/账本隔离）、16 并发 `TurnRegistry::try_start` 竞争（恰一个成功）、12 会话取消风暴（全部 `Cancelled`、无助手消息、无未完成快照、事件连续）、1500+1 条事件分页（无缺口/重复 + RPC 大 `limit` 钳制到 `MAX_EVENT_PAGE_LIMIT`）；
   - `src/testing/ipc_backpressure.rs`：将 `ipc::handle_connection` 设为 `pub(crate)`，用 `tokio::io::duplex(64)` 制造握手响应写回背压，断言第二条连接仍可完成握手；断开慢客户端后慢连接任务终止；不使用固定 `sleep`。
3. **SLO 阈值与门禁**：
   - `harness/eval/slo.rs`：`EvalSloThresholds { min_success_rate, max_cost_micros, max_latency_p95_ms, max_model_calls, max_tool_calls }`，`deny_unknown_fields`，`validate`/`from_json`/`evaluate(&EvalReport) -> Vec<String>`；`EvalError::Slo`；
   - `evals/slo.json` 提交审阅阈值（成功率 1.0、成本 ≤200 micro-USD、p95 ≤10_000ms、模型调用 ≤20、工具调用 ≤12；相对当前 40 micro-USD/10/5/p95<1s 留余量）；阈值禁止被环境变量覆盖；
   - CLI `opencreative-core eval --slo <FILE>`：先输出报告，再校验阈值，违反项导致非零退出码；`tests/eval_runner.rs` 对内置 4 场景强制执行 `evals/slo.json`；
   - `docs/standards/slo.md` 记录 SLI/SLO 定义、预算、更新流程与基准基线对比命令。
4. **不变式**：配置 134、工具 47、`PROTOCOL_VERSION = "0.1.0"` 不变；除 `criterion`（仅 dev-dependency）外无新依赖；慢消费者测试仅在测试内使用 `duplex`，不改变 IPC 协议/实现语义（仅 `handle_connection` 可见性改为 `pub(crate)`）。

## 后果

- 收益：SLO 有可审阅、可离线执行的硬门禁；并发/取消/慢消费者/长事件流回归进入 CI；热路径有可复现基线对比，定位退化。
- 成本/约束：criterion 仅测试/基准依赖；基准文件需随 API 演进维护；SLO 延迟阈值需容忍慢 CI（10s），成本/步数为确定性数值；性能回归对比需在安静机器上人工/夜间运行并评审基线更新。
- 后续：criterion 夜间 CI 作业与平台基线、divan 低开销备选、跨平台 IPC/PTY 基准、真实模型延迟 SLO、内存峰值（RSS）基准。

## 验证

- 白盒/集成：`src/testing/ipc_backpressure.rs`、`src/testing/eval.rs`（SLO 校验/评估）、`tests/concurrency_stress.rs`、`tests/eval_runner.rs`（内置套件满足 `evals/slo.json`）、`crates/oc-cli/tests/eval_command.rs`（`--slo` 成功/失败退出码）；
- 基准：`cargo bench -p oc-core --bench harness_hot_paths -- --quick` 可运行；
- 全量门禁：`cargo fmt --all`、`git diff --check`、`cargo clippy --workspace --all-targets --offline -- -D warnings`、`cargo test --workspace --offline --exclude oc-sandbox-native`、`cargo xtask schema --check`、`cargo xtask check`。
