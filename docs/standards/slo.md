# 性能基准与 SLO 回归规范

本规范落地设计 11 的并发/压力测试、性能基准与 SLO 回归阈值要求，遵循 Google SRE 的 SLI/SLO 思想（从用户视角定义可解释指标、保留错误预算、避免过紧阈值）与 The Tail at Scale 的尾延迟/背压原则。

## 1. Eval SLO（CI 硬门禁）

- 评测 SLI 固定取自 `EvalReport.summary`：成功率、累计估算成本（micro-USD）、场景耗时 p95（毫秒）、模型调用总次数、工具调用总次数。
- 阈值保存在仓库根 `evals/slo.json`，字段全部必填、拒绝未知字段：

```json
{
  "min_success_rate": 1.0,
  "max_cost_micros": 200,
  "max_latency_p95_ms": 10000,
  "max_model_calls": 20,
  "max_tool_calls": 12
}
```

- 当前离线基线（4 场景）：成功率 100%、成本 40 micro-USD、模型调用 10、工具调用 5、p95 通常 < 1s。阈值保留 2～5 倍成本/步数余量与慢 CI 延迟余量。
- 执行方式：
  - `opencreative-core eval --suite evals --cassettes evals/cassettes --slo evals/slo.json`：违反任一阈值时在输出报告后返回非零退出码；
  - `crates/oc-core/tests/eval_runner.rs` 中的集成测试对内置套件执行同一 SLO 校验，`cargo xtask check` 自动覆盖。
- 预算为审阅后的提交常量，禁止用环境变量覆盖；修改提示词/工具/场景导致成本或步数变化时，必须评审后更新 `evals/slo.json` 并在提交正文说明。

## 2. 并发、背压与长事件流回归（确定性集成测试）

- `crates/oc-core/tests/concurrency_stress.rs`：
  - 8 会话并发 turn：全部完成，各会话事件序号从 1 连续、消息与模型账本隔离；
  - 16 并发 `TurnRegistry::try_start`：恰一个成功，其余 `ActiveTurnExists`；
  - 12 会话取消风暴：全部 `Cancelled`、无助手消息、无未完成快照、事件序号连续；
  - 1500+1 条事件分页：无缺口/重复；RPC 超大 `limit` 被钳制到 `MAX_EVENT_PAGE_LIMIT`。
- `crates/oc-core/src/testing/ipc_backpressure.rs`：`tokio::io::duplex(64)` 制造慢客户端写回背压，第二条连接仍能完成握手；断开慢客户端后连接任务终止。
- 断言只依赖确定性不变量（序号、计数、状态、是否阻塞），不使用固定 `sleep` 作为同步手段，不设置墙钟时间阈值。

## 3. 微基准（criterion，非共享 CI 门禁）

- 依赖：`criterion = "=0.8.2"` 仅作为 `oc-core` dev-dependency（`default-features = false, features = ["cargo_bench_support"]`）。
- 基准：`crates/oc-core/benches/harness_hot_paths.rs`，覆盖 AgentRun 状态机、策略评估、Token 估算（未缓存/缓存）、上下文预算规划、压缩切点；固定合成输入、无 IO/网络。
- 基线对比（在安静机器或夜间任务运行）：

```powershell
cargo bench -p oc-core --bench harness_hot_paths -- --save-baseline main
cargo bench -p oc-core --bench harness_hot_paths -- --baseline main
```

- 回归评审：参考 Gemini CLI / Grok Build 实践，关键路径相对基线退化超过 15% 需在 PR 中解释或优化；有意改变性能特征时需重新录制基线并在提交正文附干净运行输出。共享 CI 仅保证基准编译通过（`cargo clippy --all-targets`），不运行计时。

## 4. 变更流程

1. 修改热路径后运行 `--baseline main` 对比并记录结论；
2. 修改 Eval 场景/工具/提示词后重新运行 `eval --slo evals/slo.json`，必要时评审更新阈值；
3. SLO/基准相关改动必须同步更新本规范、`docs/research/` 记录或 ADR。
