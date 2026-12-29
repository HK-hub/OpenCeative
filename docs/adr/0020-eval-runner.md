# ADR-0020：H6 EvalRunner 评测运行器

- 状态：已接受（2026-12-29，用户验收通过）
- 日期：2026-12-29
- 决策者：OpenCreative 团队（选项工具在 Default 模式不可用，已按规则记录并采用推荐方案）
- 取代：无（补全设计 11 的 EvalRunner/MetricsReport 缺口）

## 背景

设计 11 要求 `EvalRunner(port) → ScenarioLoader + CassetteStore + Assertions + MetricsReport`，验收要求「评测报告固定输出成功率、步数、token、成本、延迟 p50/p95」「CI 不调用真实付费模型」，并给出固定任务集（代码修复、只读问答、审批写入、长会话压缩）。当前仅有 Provider 级 `CassetteStore`/`CassetteProvider` 与零散集成测试：

1. 没有场景加载、声明式断言、指标聚合、报告渲染与 CLI 入口；
2. `CassetteProvider` 回放要求 `ChatRequest` 逐字段相等，而系统提示词包含工作区绝对路径，录制结果无法跨目录/跨机器回放；
3. `evals/` 固定任务集与离线 cassette 尚不存在。

参考证据（详见 `docs/research/20261229-eval-runner.md`）：

- Cline `evals/ARCHITECTURE.md` + `analysis/src/metrics.ts`：场景目录 `config.json`+`template/`+`workspace/`、`report.json`+`summary.md`、失败保留现场、pass@k/pass^k 公式。
- Gemini CLI `evals/`：行为评测定位、`ALWAYS_PASSES`/`USUALLY_PASSES`、明确具体断言、统计 helper、LLM judge（后续）。
- Pi `packages/evals`：计划展开、每臂隔离运行、单个臂失败不中断 cohort、报告配对。
- MiniMax Code `packages/local-runtime/src/eval`：turn/tool/message/usage 生命周期轨迹、payload 脱敏与字节上限。
- Inspect AI / Pydantic Evals / Mastra / Promptfoo / LangSmith：Dataset/Case/Evaluator 或 Scorer/断言/CI 生态；均为 Python/Node 运行时，不直接引入。
- 论文：HumanEval（arXiv:2107.03374，pass@k）、AI Agents That Matter（arXiv:2407.01502，成本与准确率并报）、AgentBench（arXiv:2308.03688，统一任务集与评分）。

## 备选方案

| 方案 | 说明 | 取舍 |
|---|---|---|
| A（推荐） | Rust 端口化 `EvalRunner` + `FileScenarioLoader` + cassette 规范化回放 + 声明式断言 + `EvalSummary`/Markdown 报告 + CLI `eval` + 仓库 `evals/` 4 个内置场景与录制 cassette | 零新依赖、复用生产 AgentLoop/cassette/账本、CI 完全离线；需扩展 cassette 规范化 API |
| B | 引入 Pydantic Evals / Inspect AI / Promptfoo 作为运行器，Rust Core 暴露 CLI | CI 增加 Python/Node 运行时与第二套场景/报告模型；模型调用仍需离线回放，集成成本高 |
| C | 只用 Rust 集成测试，不提供 EvalRunner/报告/CLI | 无结构化报告、无固定任务集加载，不满足设计 11 验收 |

## 决策

采用方案 A：

1. **端口与类型（`harness/eval/`）**：
   - `EvalRunner::run(suite, cancel) -> EvalFuture<Result<EvalReport, EvalError>>`；`DefaultEvalRunner` 顺序执行场景，单场景错误记为失败结果并继续，`cancel` 立即返回 `EvalError::Cancelled`。
   - `EvalProviderFactory::create(scenario, workspace) -> EvalFuture<Result<EvalProviderHandle, EvalError>>`，`EvalProviderHandle { provider, finalize }`；默认实现 `CassetteEvalProviderFactory` 用 `CassetteProvider::replay_with` 回放并由 `finalize` 校验全部交互已消费。
   - `EvalStoreFactory::create() -> EvalFuture<Result<Repositories, EvalError>>`；`infrastructure::persistence::eval::InMemoryEvalStoreFactory` 为每场景创建内存 SQLite 仓储。
   - `ScenarioLoader::load(root)`；`FileScenarioLoader` 读取 `<root>/suite.json?` + `<root>/scenarios/<id>/scenario.json` + `workspace/` 文本文件；场景 id 仅 `[A-Za-z0-9_-]`，工作区路径/断言文件路径必须为相对路径且无 `..`。
   - 场景结构：`EvalScenario { id, name, description, prompt, model?, settings: EvalSettingsOverride, cassette, workspace_files, assertions }`；`EvalSettingsOverride` 可覆盖 `auto_compact`/`context_window_tokens`/`reserve_tokens`/`keep_recent_tokens`/`max_compaction_input_chars`，合并后必须通过 `HarnessSettings::validate`。
   - 断言：`final_response_contains`、`expected_files[{path, contains?}]`、`required_tools`、`forbidden_tools`、`required_events`、`max_model_calls`、`max_tool_calls`、`max_cost_micros`；失败原因明确可读。
2. **Cassette 请求规范化**：新增 `CassetteRequestCanonicalizer` 端口、`IdentityCanonicalizer`（默认）与 `PathSubstitutionCanonicalizer`（工作区路径及正斜杠变体 → `{{workspace}}`）；`CassetteProvider::record_with` 在保存前规范化请求、`replay_with` 在比较前规范化实时请求；`record`/`replay` 使用恒等规范化器。
3. **指标与报告**：从 `model_calls` 账本汇总每场景 token（input/output/cache read/cache write）、成本与模型调用数；事件流统计工具调用；`EvalSummary` 固定输出成功率、累计步数/token/成本、延迟 p50/p95（nearest-rank）；`render_markdown` 渲染报告表格与失败原因。
4. **CLI**：`opencreative-core eval --suite <dir> --cassettes <dir> [--json] [--keep-workspaces]`；输出 Markdown 或 JSON 报告，存在失败场景时返回非零退出码。
5. **内置任务集**：仓库根 `evals/` 提供 `code_fix`（修复 `calc.py`）、`readonly_qa`（只读总结）、`approval_write`（写文件）、`long_compaction`（小上下文窗口触发 `context_compacted`）四个场景与录制 cassette；cassette 由 `#[ignore]` 录制测试用 `record_with` + 脚本化 `MockProvider` 生成；常规测试/CI 只走离线回放。
6. **不变式**：不引入新依赖；不访问网络；回放未消费完/请求不匹配/cassette 缺失均失败；工作区默认清理；报告不含模型输出全文或绝对路径；协议/配置/工具数量不变。

## 后果

- 收益：评测走生产 AgentLoop/工具/事件/账本路径；报告字段与设计 11 对齐；CI 无需真实模型；场景新增只需添加目录与录制 cassette；cassette 规范化让录制结果可跨机器复现。
- 成本/约束：`CassetteProvider` 新增规范化构造器与依赖（`serde_json` 往返替换）；录制 cassette 需在修改提示词/工具/场景后重新生成；单次试验（不含 pass@k/LLM judge）。
- 后续：`trials` 与 pass@k/pass^k、LLM-as-judge、故障注入 runner、性能基准（criterion）、MCP 级 cassette、变体对比（baseline vs candidate）。

## 验证

- 白盒：`src/testing/eval.rs`（百分位/汇总/空集合、规范化器、场景 id/路径校验、断言规则）。
- 集成：`tests/eval_runner.rs`（文件加载、异路径录制→回放、断言失败 continue-on-failure、cassette 缺失/未消费、取消、内置 `evals/` 离线通过；`#[ignore]` 录制测试）。
- 全量门禁：`cargo fmt --all`、`git diff --check`、`cargo clippy --workspace --all-targets --offline -- -D warnings`、`cargo test --workspace --offline --exclude oc-sandbox-native`、`cargo xtask schema --check`、`cargo xtask check`。
