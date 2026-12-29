# 调研与决策：H6 性能/并发基准与 SLO 回归阈值

- 日期：2026-12-29
- 关联需求/ADR/RFC/设计：`docs/design/harness/11-可观测性评测与测试.md` §5/§6/§7、`docs/design/harness/12-重构路线图与验收门槛.md` Phase H6、ADR-0022
- 关联规则：`AGENTS.md` 第 9、10、15 节、`docs/rules/reference-research.md`
- 调研结论：采用 **criterion 0.8.2**（仅 dev-dependency）建立 `harness_hot_paths` 微基准并以 `--save-baseline/--baseline` 做基线对比；新增并发/压力/慢消费者确定性集成测试；在 `harness/eval` 增加 `EvalSloThresholds` + `evals/slo.json` + CLI `eval --slo`，以离线 EvalRunner 报告（成功率/成本/延迟 p95/模型与工具步数）作为 SLO 门禁；不在共享 CI 中设置脆弱的微基准时间阈值，微基准以基线对比与评审为准。

## 1. 问题与约束

- 要解决的问题：设计 11 的「并发/压力」行（多会话并发、单会话冲突、慢消费者、工具批并行、取消风暴、长事件流）与验收项「定义 SLO 与回归阈值（成功率不下降、成本/延迟不超预算、错误率门槛）」尚未落地；缺少可复现的性能基准与性能回归对比流程；路线图 H6 明确「性能/并发/慢消费者/大输出/跨平台基准；SLO 与回归阈值」。
- 架构与安全边界：性能基准与并发测试不得改变生产协议/配置/工具语义；不得引入真实网络、真实模型或真实外部凭据；SLO 阈值必须是可审阅的提交文件（禁止用环境变量绕过预算）；慢消费者测试必须断言「其他连接不受影响」而非依赖固定 `sleep`。
- 已有不变量：设计 11 已审核（2026-12-25）；`docs/standards/rust-large-scale-proposal.md` 记录「criterion 暂不引入 CI 门禁，后续按需要评估」，本任务按设计 11 要求以 **dev-dependency + 基线对比** 引入，不作为共享 CI 的硬时间门禁；`tests/eval_runner.rs` 已有离线 4 场景与 stable 指标；`EvalReport` 非协议 DTO，可扩展 SLO 评估；0.x 开发期 `PROTOCOL_VERSION` 固定 `0.1.0`。

## 2. 本地参考 Agent 全量调研

快照日期：2026-12-29。提交号取自 `references/` 各仓库 `git rev-parse --short=10 HEAD`。

| 项目 | 提交号 | 相关性 | 证据路径 | 设计模式/算法/数据结构 | 依赖/SDK/测试 | 可借鉴与不适用项 |
|---|---|---|---|---|---|---|
| grok-build | `2bdd1d6a63` | **直接相关** | `Cargo.toml:155`（`criterion = "0.6"`）、`crates/codegen/xai-fsnotify/benches/startup.rs`、`xai-grok-markdown/benches/bench.rs`、`xai-grok-pager-pty-harness/benches/pty_baselines/README.md` | criterion 微基准；PTY 基准按平台（linux-x86_64/linux-aarch64/macos-aarch64）保存 JSON 基线，p99 帧耗时增长 >15% 失败；`--threshold` 可覆盖；更新基线需在 PR 附干净运行输出 | Rust；criterion；pty-bench | **借鉴**：criterion 使用、按平台基线、15% 回归容差与「变更后重录基线需评审」流程；**不采用**：PTY 帧渲染基准与平台 CI 作业 |
| codex | `c38deaad74` | **直接相关** | `codex-rs/Cargo.toml:414`（`divan = "0.1.21"`）、`codex-rs/utils/image/Cargo.toml`、`codex-rs/tools/Cargo.toml`、`codex-rs/code-mode-host/src/grpc/robustness_tests.rs`（`execution-backpressure`）、`codex-rs/utils/pty/src/tests.rs`（output/input backpressure） | divan 微基准；有界 outgoing channel 满时 `dispatch_tool` 阻塞、取消释放；PTY 输出/输入背压测试 | Rust；divan；Tokio | **借鉴**：divan 作为低开销微基准备选；有界队列 + 背压 + 取消测试（慢消费者/慢工具）；**不采用**：gRPC/code-mode 特定栈 |
| rig | `96958b725c` | **直接相关** | `Cargo.toml:287-289`（divan 0.1.15，注释：`benches/` 在 CI 编译但不运行；`AllocProfiler` 计时）、`crates/rig-core/Cargo.toml`、`rig-sqlite`/`rig-tools`/`rig-memory`/`rig-markdown` benches、`crates/rig-cassette/tests/providers/gemini/cassette/hook_stress.rs` | divan 微基准；CI 仅编译基准不执行（避免噪声）；分配计数；hook 压测 | Rust；divan | **借鉴**：CI 编译基准`--all-targets`、基准不进入共享 CI 时间门禁；**不采用**：Bevy/ECS bench 结构 |
| opencode | `b12e47f12d` | **直接相关** | `packages/core/perf/{session,snapshot,location}.bench.ts`、`packages/ai-rs/crates/opencode-ai-bench/Cargo.toml`（divan 0.1.21）、`packages/plugin-browser/src/{tunnel,stream-mux}.ts` | 脚本化 agent 会话基准（固定 400ms 模型延迟、snapshot on/off 对比、固定 fixture 重置）；socket 背压（读侧不聚合无界流）；credit backpressure | TS/Bun + Rust(divan) | **借鉴**：按用户路径组织会话基准、固定合成输入与重置、特性开关对比；**不采用**：TS bench 运行时 |
| gemini-cli | `65067659da` | **直接相关** | `packages/test-utils/src/perf-test-harness.ts`、`perf-tests/README.md`、`perf-tests/baselines.json` | 基线 JSON + 预热 1 次 + 5 样本 + IQR 离群过滤 + 中位数 + 默认 15% 容差；CPU/event-loop delay p50/p95/p99；超限失败 | TypeScript；Vitest | **借鉴**：预热/中位数/IQR 过滤与 15% 容差思想；基线文件入库；**不采用**：Node 事件循环指标 |
| deepseek-harness | `e018ed8b99` | **直接相关** | `benchmarks/AGENTS.md`、`benchmarks/{web-startup,tool-history-browser,terminal-io,user-text}/*.bench.ts`、`scripts/run-memory-pressure-bench.ts` | 按用户路径一目录；固定合成输入、禁止录制会话/真实网络；子进程隔离计时与峰值 RSS；预算为审阅常量且环境变量不可覆盖；共享 CI 时间缩放与方差余量分离；失败重跑一次；原始+聚合报告 | TypeScript；Vitest | **借鉴**：固定合成输入与预算常量、禁止环境变量覆盖、原始+聚合数据、失败重跑一次；**不采用**：Web/浏览器基准与 TS 运行时 |
| cline | `9989d14323` | 相关 | `sdk/packages/core/src/hub/server/hub-run-queue.ts`、`hub-run-queue.test.ts` | 每会话有界 queue（`DEFAULT_MAX_PENDING_PER_SESSION=32`），满时以可重试 `run_admission_rejected` 拒绝，拒绝无界入队 | TypeScript | **借鉴**：有界准入 + 背压拒绝；**不采用**：持久运行队列（本项目 turn 单活 + IPC 请求/响应） |
| openhands | `d013c64a6b` | 相关 | `__tests__/scripts/tunnel-client.test.ts` | 4MiB 负载在双向背压下完整回显，验证 pause/resume 不匹配会挂起超时 | TypeScript | **借鉴**：大负载双向背压完整性测试；**不采用**：WebSocket 隧道 |
| qwen-code | `b41dd7011d` | 相关 | `docs/e2e-tests/2026-05-21-qwen-0.15.11-default-heap-oom-stress-report.md`、`packages/serve/src/support/test-utils/slow-test-host.ts` | 默认 heap 压测、长任务多 agent 并发、放大 stdout 128MiB~2GiB、进程树/根进程 RSS；慢宿主 | TypeScript | **借鉴**：大输出/长会话内存压力维度；**不采用**：V8 heap 特定报告 |
| pi | `a6f957f279` | 相关 | `packages/chord/test/delta-traversal.bench.ts`、`packages/durable/test/storage.bench.ts` | TS bench 文件 | TypeScript | **借鉴**：纯存储/遍历微基准分层；**不采用**：TS 运行时 |
| openclaude | `02223d95c6` | 低 | `tests/sdk/helpers/mock-engine.ts` | 仅功能 mock，无 perf/benchmark/SLO | Bun/Vitest | **排除**：无性能基准实现 |
| crush | `815e0190c7` | 低-中 | `internal/ui/model/perf_bench_test.go`、`renderbench_test.go`、`internal/config/*_bench_test.go` | Go `testing.B` 微基准 | Go | **借鉴**：按模块保留可重复微基准；**不采用**：Go UI 渲染基准 |
| aider | `5dc9490bb3` | 低 | `benchmark/benchmark.py`、`benchmark/test_benchmark.py` | Python benchmark 任务集与统计脚本 | Python | **排除**：面向 Exercism 任务评测（EvalRunner 已覆盖），无 in-process 性能/SLO 门禁 |
| minimax-code | `83d6ef829e` | 排除 | 已检查 `packages/**/test`、`benchmarks` 检索无 perf/SLO 基准 | — | TS | **排除**：未发现性能基准/SLO 机制 |
| goose | `bdaead1654` | 排除 | `crates/goose-test-support/src/*`（session/mcp/otel 夹具）无 perf 基准 | — | Rust | **排除**：无性能/SLO 实现 |
| claude-code | `ff48a07d37` | 排除 | 仓库仅文档/插件，无源码 | — | — | **排除**：无源码证据 |
| system-prompts-leaks | `b805324127` | 排除 | 提示词语料 | — | — | **排除**：无代码 |

## 3. 网络检索记录

检索日期：2026-12-29。`web_search` 工具不可用（额度错误）；GitHub API 部分查询触发 403 速率限制；改用 crates.io API、官方文档页面、Crossref API 与 raw.githubusercontent 直接检索。

| 日期 | 查询词/目的 | 来源 URL/文献 | 版本/提交/年份 | 关键结论 | 用于决策 |
|---|---|---|---|---|---|
| 2026-12-29 | Rust 基准 crate 候选 | `https://crates.io/api/v1/crates/{criterion,divan,iai-callgrind,criterion-perf-events}` | `criterion 0.8.2`（Apache-2.0 OR MIT，391,954,445 下载，2026-04-02）；`divan 0.1.21`（MIT OR Apache-2.0，13.3M，2025-04-10）；`iai-callgrind 0.16.2`（Apache-2.0 OR MIT，2.56M，2026-12-04）；`criterion-perf-events 0.4.0`（0.85M，2023-05 停滞） | criterion 主流且基线/统计功能完整；divan 轻量并被 Codex/Rig/OpenCode 采用；iai-callgrind 依赖 Valgrind 计数（Linux 专属）；criterion-perf-events 停滞 | §6 选型：criterion dev-dependency；divan 记录为备选 |
| 2026-12-29 | criterion 文档与变更 | `https://docs.rs/criterion/latest/criterion/`（HTTP 200）、`https://raw.githubusercontent.com/bheisler/criterion.rs/master/CHANGELOG.md` | 文档最新；changelog 可见 0.5~0.7 变更（MSRV 1.80，`std::hint::black_box`，Tokio Handle 异步基准） | 支持基线保存/对比与统计离群处理；MSRV 兼容本项目 1.99 | §6/§7 采用 criterion 0.8.2 |
| 2026-12-29 | SRE SLO 定义与实践 | `https://sre.google/workbook/implementing-slos/`（HTTP 200）、`https://sre.google/sre-book/service-level-objectives/`（HTTP 200） | Google SRE Book / Workbook | 从用户视角定义 SLI/SLO 与错误预算；避免过紧 SLO；用滚动窗口与可审阅阈值 | §5/§7 SLO 字段与宽松预算设计（离线评测确定性指标做硬门禁，微基准不设脆性时间阈值） |
| 2026-12-29 | 尾延迟理论 | `https://api.crossref.org/works/10.1145/2408776.2408794` | Dean & Barroso，CACM 2013，DOI 10.1145/2408776.2408794 | 分布式系统请求会被慢组件放大；平均值掩盖尾延迟，需度量 p95/p99；通过背压/队列隔离抑制尾延迟 | §5：报告固定 p50/p95；慢消费者隔离与背压测试；取消风暴测试 |
| 2026-12-29 | 外部 Agent 框架测试/评测文档 | `https://ai.pydantic.dev/testing/`（200）、`https://openai.github.io/openai-agents-python/testing/`（200）、`https://docs.langchain.com/oss/python/langgraph/test`（200）、`https://raw.githubusercontent.com/agentscope-ai/agentscope/818e574b50e29e6336da88c00e70a3e049cb0e19/README.md`（200，benchmark/perf/slo 命中 0） | 最新文档 / AgentScope `818e574b50` | 这些框架公开文档以功能测试/评测（假模型、快照、轨迹）为主，未提供 Rust 端口级性能基准或 SLO 门禁实现 | §4：不采用其运行时，仅吸收「确定性假模型/固定输入」原则 |

## 4. 外部 Agent 框架对比

候选池按 `AGENTS.md` 第 9 节：rig-core、AgentScope、LangGraph、AutoGen/Microsoft Agent Framework、Semantic Kernel、OpenAI Agents SDK、PydanticAI、Mastra、CrewAI、LlamaIndex、Haystack。权重相同。

| 框架/项目 | 版本/提交 | 性能/并发/测试机制 | 依赖/组件 | 优势 | 代价/风险 | 对 OpenCreative 的适配性 |
|---|---|---|---|---|---|---|
| PydanticAI | 最新文档（`ai.pydantic.dev/testing/`） | `TestModel`/`FunctionModel`、`InlineSnapshots` 用于确定性测试；未见 SLO/性能门禁文档 | Python | 假模型与快照成熟 | 无性能/SLO 门禁可复用；Python 运行时 | **借鉴**：确定性假模型驱动 SLO 评测；**不采用**：框架 |
| OpenAI Agents SDK | 最新文档（`openai.github.io/openai-agents-python/testing/`） | `agents.testing` 假模型/沙箱/语音测试辅助；无公开性能基准/SLO 套件 | Python | 官方 testing 模块 | Python 运行时；无 SLO 研究 | **借鉴**：独立 testing 模块边界；**不采用**：框架 |
| LangGraph | 最新文档（LangGraph test 文档） | 假模型 + 内存 checkpointer 功能测试；未见 SLO/基准套件 | Python | 状态图测试友好 | 无性能/SLO 门禁；Python 运行时 | **借鉴**：确定性假模型；**不采用**：框架 |
| AgentScope | `818e574b50` | `tests/utils.py` MockModel 等测试夹具；README 无 benchmark/perf/slo 命中 | Python | 测试夹具完整 | 无性能/SLO 门禁 | **借鉴**：MockModel 确定性；**不采用**：框架 |
| rig-core（本地参考） | `96958b725c` | divan 微基准 + CI 仅编译；hook 压测；无 SLO 门禁 | Rust | 与项目技术栈一致 | Bevy/ECS 结构不适用 | **借鉴**：基准组织与 CI 仅编译策略；**不采用**：bench 具体代码 |
| Mastra / AutoGen(Microsoft Agent Framework) / Semantic Kernel / CrewAI / LlamaIndex / Haystack | 最新（未精读源码） | 公开文档以评测/功能测试为主，未发现 Rust 端口级性能基准或 SLO 门禁 | TS / Python / .NET | — | 运行时不同 | **排除**：不改变「criterion + 确定性并发测试 + Eval SLO」决策；检索范围以外记录排除 |

## 5. 理论基础、论文与标准映射

| 论文/标准/报告 | 作者/机构/年份 | 核心结论 | 落地映射 | 不适用边界 |
|---|---|---|---|---|
| Implementing SLOs / Service Level Objectives（Google SRE Workbook/Book） | Google SRE，2017/2016 | 从用户视角定义可度量的 SLI 与 SLO，使用错误预算，避免过紧与不可解释指标 | `EvalSloThresholds` 固定评估成功率、成本、p95 延迟、模型/工具步数；`evals/slo.json` 作为可审阅阈值；`eval --slo` 与集成测试形成门禁 | 不引入多窗口燃烧率告警/线上错误预算系统（本地单机 Agent 无云服务 SLO 平台） |
| The Tail at Scale（DOI 10.1145/2408776.2408794） | Dean & Barroso，CACM 2013 | 尾延迟决定大规模体验，需观测 p95/p99 并以隔离/背压抑制慢组件影响 | `EvalSummary` 固定 p50/p95；慢 IPC 消费者不阻塞其他连接；取消风暴与多会话并发隔离；基准基线对比关注尾部分布 | 论文面向大规模分布式服务；本项目面对本地单进程多连接/多会话，不引入跨机队列与服务网格 |
| Fault Injection Techniques and Tools（DOI 10.1109/2.585157，已用于 ADR-0021） | Hsueh 等，1997 | 故障按接口注入并观察传播与恢复 | 取消风暴/提交失败/慢消费者用例沿用确定性故障注入原则 | 本任务不新增故障类型 |

## 6. 候选开源组件成熟度矩阵

| 候选 | 版本 | 许可证 | stars/下载量/生产采用 | 最近 release/commit | 维护与安全 | 功能/覆盖 | 测试/文档 | 适配性 | 结论 |
|---|---|---|---|---|---|---|---|---|---|
| `criterion` | `0.8.2` | Apache-2.0 OR MIT | 391.9M 下载；Grok Build `Cargo.toml` 使用 0.6；社区标准基准库 | 2026-04-02 | 活跃；无已知阻断公告 | 预热、样本统计、离群检测、`--save-baseline`/`--baseline` 基线对比、HTML/JSON 报告、`black_box` | 完善 | 仅 dev-dependency；与 Rust 2024/MSRV 1.99 兼容；可关闭 plots 依赖 | **采用（dev-dependency，固定 0.8.2）** |
| `divan` | `0.1.21` | MIT OR Apache-2.0 | 13.3M 下载；Codex 0.1.21、Rig 0.1.15、OpenCode ai-bench 0.1.21 使用 | 2025-04-10 | 活跃度一般但稳定 | 极低开销微基准、分配计数；内置基线对比能力弱于 criterion | 良好 | 适合低开销高频基准；后续可作为 `bench` 备选 | 不采用（记录理由；保留后续替换） |
| `iai-callgrind` | `0.16.2` | Apache-2.0 OR MIT | 2.56M 下载 | 2026-12-04 | 活跃 | 基于 Valgrind 的指令计数、低噪声 | 完整但依赖 Valgrind | Linux 专属工具链，Windows 本地开发不可跑 | 不采用 |
| `criterion-perf-events` | `0.4.0` | MIT OR Apache-2.0 | 0.85M 下载 | 2023-05 停滞 | 停滞 | 硬件性能计数器 | 少 | 依赖平台 perf 权限与陈旧维护 | 不采用 |
| 自研计时测试（`std::time::Instant`） | — | — | 项目内 | — | — | 仅墙钟耗时，无统计/基线/离群处理 | 易抖动 | 共享 CI 上不稳定，不能作为 SLO 门禁 | 不采用 |

## 7. 方案对比与推荐

### 7.1 备选方案

1. **方案 A（推荐）：criterion 基线微基准 + 并发/压力/慢消费者确定性测试 + Eval SLO 阈值门禁**
   - workspace 增加 `criterion = "=0.8.2"`（仅 `oc-core` dev-dependency，`default-features = false, features = ["cargo_bench_support"]`）；新增 `crates/oc-core/benches/harness_hot_paths.rs`（AgentRun 状态机、策略评估、Token 估算、预算规划、压缩切点）。
   - 新增 `crates/oc-core/tests/concurrency_stress.rs`（多会话并发 turn、单会话 TurnRegistry 竞争、取消风暴、长事件流分页）与 `src/testing/ipc_backpressure.rs`（慢 IPC 消费者不阻塞其他连接，基于 `tokio::io::duplex` 与 `handle_connection`）。
   - `harness/eval/slo.rs` 新增 `EvalSloThresholds`（`min_success_rate`/`max_cost_micros`/`max_latency_p95_ms`/`max_model_calls`/`max_tool_calls`）、`validate`/`from_json`/`evaluate`；`evals/slo.json` 提交审阅阈值；CLI `eval --slo <FILE>` 违反即非零退出；`tests/eval_runner.rs` 对内置套件强制执行 SLO；新增 `docs/standards/slo.md`。
   - 收益：SLO 字段与设计 11 验收对齐、离线确定性、可审阅；微基准可基线对比且不拖累共享 CI；并发/背压测试无固定 `sleep`。
   - 代价：新增 criterion dev-dependency（不进入生产二进制）；基准文件需随 API 演进维护；SLO 阈值调整需评审（常量入库，禁止环境变量覆盖）。
2. **方案 B：采用 divan 取代 criterion 做微基准**
   - 收益：更轻量、被 Codex/Rig/OpenCode 采用。
   - 代价：内置基线持久化/统计比较较弱，不便形成可复现性能回归对比流程；仍需要自建报告解析。
3. **方案 C：不引入基准依赖，只写并发测试与 Eval SLO**
   - 收益：依赖最少。
   - 代价：无微基准与基线对比，无法定位热路径退化，不满足路线图「性能基准」项。

### 7.2 推荐方案

- 推荐 **方案 A**：criterion 负责热路径基线对比；并发/背压/长事件流用确定性集成测试；SLO 以 `evals/slo.json` + `eval --slo` + 集成测试落地，共享 CI 不设置脆性微基准时间阈值（按 DeepSeek Harness / Rig 的「CI 编译基准不运行」与 Gemini CLI / Grok 的「基线 + 15% 容差」组合实践）。
- 默认约束：
  - `EvalSloThresholds` 全部字段必填且 `deny_unknown_fields`，`min_success_rate` 必须有限且位于 `0.0..=1.0`；预算值禁止环境变量覆盖；
  - `evals/slo.json` 当前预算（成功率 1.0、成本 ≤200 micro-USD、p95 ≤10_000ms、模型调用 ≤20、工具调用 ≤12）相对现有基线（40 micro-USD/10/5/p95<1s）留出 2～5 倍余量与慢 CI 延迟余量；
  - 微基准只测纯 CPU/无 IO 路径，固定合成输入；并发测试只断言不变量（无丢事件/无重复/无脏状态/不阻塞），不以墙钟阈值作为通过条件；
  - 慢消费者测试用 `tokio::io::duplex` 小缓冲制造写背压 + 第二条连接独立完成握手，取消任务不遗留。
- 放弃 B 的原因：基线对比与统计能力弱于 criterion；放弃 C 的原因：缺少性能基准覆盖。自研边界仅限领域 SLO 阈值评估与确定性并发测试，不重造基准统计/离群处理框架。

## 8. 用户确认

- 确认方式：2026-12-29 调用选项式 ask-user-question 工具 `message_user__request_user_input`，提交 Q1（方案 A/B/C）与 Q2（基准依赖 criterion / divan）。
- 工具返回：`request_user_input is unavailable in Default mode`。
- 处理：按 `AGENTS.md` 第 9 节第 8 条记录无法询问原因，采用推荐项：方案 A + criterion 0.8.2。
- 关联 ADR：`docs/adr/0022-perf-concurrency-slo.md`（已接受）。

## 9. 实现边界、风险与不采纳项

- 目标模块：
  - `crates/oc-core/benches/harness_hot_paths.rs`、`crates/oc-core/Cargo.toml`（criterion dev-dependency + `[[bench]]`）、workspace `Cargo.toml`（criterion 版本固定）；
  - `crates/oc-core/tests/concurrency_stress.rs`、`crates/oc-core/src/testing/ipc_backpressure.rs`（`ipc::handle_connection` 改为 `pub(crate)` 供白盒测试）；
  - `crates/oc-core/src/harness/eval/slo.rs`、`eval/{mod,types}.rs`（`EvalError::Slo`）、`harness/mod.rs` 导出、CLI `eval_cmd.rs` `--slo`、`evals/slo.json`、`tests/eval_runner.rs` 与 `testing/eval.rs` 测试；
  - `docs/standards/slo.md`、设计 11 §12、设计 12 H6、Harness README、`agent-verified-components.md`。
- 风险：
  - 微基准在共享机器上波动：仅通过 `criterion --baseline` 人工/夜间任务对比，不作为默认 `cargo test`/`xtask check` 门禁；
  - SLO 延迟阈值受机器负载影响：p95 阈值放宽至 10s（当前 <1s），其他指标为确定性计数/估算成本；
  - 基准依赖版本漂移：workspace 固定 `=0.8.2`；
  - 白盒慢消费者测试依赖 `duplex` 缓冲大小：使用 64 字节缓冲确保握手响应写回触发背压，非定时同步。
- 不采纳项：divan、iai-callgrind、criterion-perf-events、自研计时框架；不引入外部 SLO 平台、不设 CI 硬时间阈值；不做跨进程/跨平台真实压测（留后续 CI 三平台作业）。

## 10. 验收与回归计划

- 验收标准：
  1. 微基准可编译并运行（`cargo bench -p oc-core --bench harness_hot_paths -- --quick` 可执行），覆盖 AgentRun、策略、Token 估算、预算规划、压缩切点 5 组；基线对比命令写入 `docs/standards/slo.md`；
  2. 并发/压力：8 会话并发 turn 全部完成且各自事件序号连续、消息与账本隔离；16 个并发 `TurnRegistry::try_start` 恰有一个成功；12 会话取消风暴全部 `Cancelled`、无助手消息、无未完成快照、事件连续；1500+1 条事件分页无缺口/重复，RPC 大 `limit` 被钳制到 `MAX_EVENT_PAGE_LIMIT`；
  3. 慢消费者：小缓冲 duplex 上第一条连接在握手响应写回处背压阻塞时，第二条连接仍能完成 `initialize` 握手；断开慢客户端后连接任务终止；无固定 `sleep`；
  4. SLO：`EvalSloThresholds` 校验/解析/评估（通过、各项超限、非法字段）；`evals/slo.json` 对内置 4 场景报告通过；CLI `eval --slo evals/slo.json` 退出码 0，超限阈值（如 `max_cost_micros=0`）返回非零；`EvalError::Slo` 错误语义正确；
  5. 回归：配置 134、工具 47、`PROTOCOL_VERSION = "0.1.0"` 不变；`cargo fmt --all`、`git diff --check`、`cargo clippy --workspace --all-targets --offline -- -D warnings`、`cargo test --workspace --offline --exclude oc-sandbox-native`、`cargo xtask schema --check`、`cargo xtask check` 全通过；`criterion` 仅 dev-dependency。
- 回滚方案：删除 bench、SLO 模块/CLI 参数/`evals/slo.json`、并发测试与 criterion dev-dependency 即可回滚；不影响生产协议/配置/数据库。

## 11. 实施结果与门禁

- 实施结果（2026-12-29，已验收）：
  - `crates/oc-core/src/harness/eval/slo.rs`：`EvalSloThresholds`（`min_success_rate`/`max_cost_micros`/`max_latency_p95_ms`/`max_model_calls`/`max_tool_calls`，`deny_unknown_fields`、`from_json`/`validate`/`evaluate`）；`EvalError::Slo`；`harness/mod.rs` 导出；`evals/slo.json`（成功率 1.0、成本 ≤200 micro-USD、p95 ≤10_000ms、模型调用 ≤20、工具调用 ≤12）；CLI `eval --slo <FILE>` 违反任一阈值返回非零退出码；`docs/standards/slo.md` 定义 SLI/SLO、预算与基线对比流程。
  - `crates/oc-core/benches/harness_hot_paths.rs`（`[[bench]] harness = false`）：criterion `0.8.2`（仅 `oc-core` dev-dependency，`default-features = false, features = ["cargo_bench_support"]`）；`cargo bench -p oc-core --bench harness_hot_paths --offline -- --quick` 实测：`agent_run/single_final_turn` 149ns、`policy/evaluate/read_file` 155ns、`policy/evaluate/write_file` 160ns、`token_estimator/estimate_text_uncached` 28.0µs、`token_estimator/estimate_text_cached` 563ns、`context_budget/plan` 4.9ns、`compaction/cut_point_128_messages` 4.13µs。
  - `crates/oc-core/tests/concurrency_stress.rs`（4 项）：8 会话并发 turn（事件连续、消息/账本隔离）、16 并发 `TurnRegistry::try_start`（恰一成功）、12 会话取消风暴（全部 `Cancelled`、无助手消息、无未完成快照、事件连续）、1500+1 条事件分页（无缺口/重复 + RPC 大 `limit` 钳制到 `MAX_EVENT_PAGE_LIMIT`）。
  - `crates/oc-core/src/testing/ipc_backpressure.rs`（1 项）：`ipc::handle_connection` 改为 `pub(crate)`；`tokio::io::duplex(64)` 制造握手响应写回背压，第二条连接仍可完成握手；断开慢客户端后连接任务以 IO 错误结束，无固定 `sleep`。
  - 测试补充：`testing/eval.rs` 新增 SLO 解析/校验/5 类违反项测试；`tests/eval_runner.rs` 新增内置 4 场景满足 `evals/slo.json` 的集成测试；`crates/oc-cli/tests/eval_command.rs` 新增 `--slo` 成功与违反非零退出码测试。
  - 门禁（2026-12-29）：`cargo fmt --all`、`git diff --check`、`cargo clippy --workspace --all-targets --offline -- -D warnings`（含 bench 目标编译）、`cargo test --workspace --offline --exclude oc-sandbox-native`、`cargo xtask schema --check`、`cargo xtask check`（含 `cargo doc --workspace --no-deps`）全部通过。
  - 不变量：配置总数 134、内置工具 47、`PROTOCOL_VERSION = "0.1.0"` 未变；生产依赖无新增（`criterion` 仅 `oc-core` dev-dependency）；`Cargo.lock` 新增 criterion 及其测试依赖。
  - 已知边界与后续：共享 CI 仅编译微基准不运行计时；跨平台基准基线、内存峰值（RSS）基准、真实模型延迟 SLO、夜间性能作业与 15% 回归容差自动对比留待后续。
