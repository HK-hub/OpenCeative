# 调研与决策：H6 EvalRunner 评测运行器

- 日期：2026-12-29
- 关联需求/设计：`docs/design/harness/11-可观测性评测与测试.md`（`EvalRunner(port) → ScenarioLoader + CassetteStore + Assertions + MetricsReport`、§5 指标体系、§6 回放/Eval、§7 验收「评测报告固定输出成功率、步数、token、成本、延迟 p50/p95；CI 不调用真实付费模型」）、`docs/design/harness/12-重构路线图与验收门槛.md`（H6：EvalRunner 待补）
- 关联规则：`AGENTS.md` 第 2、3、6、9、10、15 节；`.agents/skills/technical-selection-research/SKILL.md`
- 状态：**已按方案 A 实施完成并通过用户验收（2026-12-29）**（选项工具结果见 §8，实施结果见 §11）
- 调研结论（推荐方案 A）：
  1. **`harness/eval/` 端口与运行器**：`EvalRunner` 端口 + `DefaultEvalRunner`；`EvalProviderFactory`（默认实现 `CassetteEvalProviderFactory` 基于现有 `CassetteStore` 回放，场景结束校验 cassette 全部消费）；`EvalStoreFactory`（内存 SQLite 临时仓储，位于 `infrastructure/persistence/eval.rs`）；`ScenarioLoader` 端口 + `FileScenarioLoader`（`evals/scenarios/<id>/scenario.json` + `workspace/` 目录）。
  2. **Cassette 规范化（可移植回放）**：现有 `CassetteProvider` 回放要求 `ChatRequest` 逐字段相等，而系统提示词包含工作区绝对路径，导致录制结果不可跨目录/跨机器回放。新增 `CassetteRequestCanonicalizer` 端口与 `PathSubstitutionCanonicalizer`（把工作区路径及正斜杠变体替换为 `{{workspace}}`），`CassetteProvider::record_with`/`replay_with` 在录制存储与回放比较前统一规范化；默认 `record`/`replay` 使用恒等规范化器保持既有语义。
  3. **声明式断言**（`assertions.rs`，纯规则 + 工作区读取）：`final_response_contains`、`expected_files[{path, contains?}]`、`required_tools`、`forbidden_tools`、`required_events`（事件 kind 稳定名）、`max_model_calls`/`max_tool_calls`/`max_cost_micros`；运行失败、cassette 未消费完、turn 非完成状态均记为失败原因。
  4. **指标与报告**（`metrics.rs`）：从 `model_calls` 账本汇总每场景 `model_calls`/`tool_calls`/`input_tokens`/`output_tokens`/缓存 token/`cost_micros`/`latency_ms`；`EvalSummary` 固定输出成功率、总步数（模型调用/工具调用）、token、成本、延迟 p50/p95（nearest-rank 百分位），并提供 `render_markdown` 供 CI 产物输出。
  5. **固定任务集与离线 CI**：仓库根 `evals/` 提供 4 个固定场景（代码修复、只读问答、审批写入、长会话压缩）与对应 cassette；cassette 由 `#[ignore]` 录制测试通过 `CassetteProvider::record_with` + 脚本化 `MockProvider` 生成并提交，常规测试与 CI 仅走 `CassetteEvalProviderFactory` 回放（零网络、零模型费用）。
  6. **CLI**：`opencreative-core eval --suite <dir> --cassettes <dir> [--json] [--keep-workspaces]` 输出 markdown 或 JSON 报告；存在失败场景时返回非零退出码。
  7. **边界**：不引入新依赖（复用 `serde_json`/`uuid`/现有 cassette/driver/ledger）；不实现 LLM-as-judge、pass@k/pass^k 重复试验、隔离容器/Docker、云端评测平台；不改变协议（`PROTOCOL_VERSION` 保持 `2026-12-29.2`）、配置总数保持 134、内置工具保持 47。

## 1. 问题与约束

- 问题：设计 11 要求 `EvalRunner` 端口与固定任务集评测，但当前只有 `CassetteStore`/`CassetteProvider`（Provider 级录制回放）与零散的集成测试，缺少：场景加载、声明式断言、指标聚合（成功率/步数/token/成本/p50/p95）、机器可读报告与 CI 入口；也没有可跨机器复现的 cassette（请求包含工作区绝对路径）。
- 目标：提供可注入的 `EvalRunner` 端口与默认实现、文件场景加载器、cassette 规范化回放、声明式断言、汇总报告与 CLI 子命令；内置 4 个固定场景与 cassette，常规 CI 离线通过。
- 非目标：LLM-as-judge 自动评分；重复试验与 pass@k/pass^k（后续可基于 `trials` 扩展）；容器隔离/Docker 编排；远程评测平台；MCP 级 cassette；性能基准（H6 后续项）。
- 不可违反的不变量：
  1. 常规测试/CI 不访问真实模型或网络：`CassetteEvalProviderFactory` 缺失 cassette 即场景失败（fail closed），回放结束必须消费完全部交互。
  2. 场景工作区必须隔离且清理：每场景独立临时目录，写入前校验相对路径（拒绝绝对路径、`..`、空路径），结束删除（`--keep-workspaces` 保留用于诊断）。
  3. 评分只读持久化事实：token/成本来自 `model_calls` 账本，工具调用/事件来自事件流，最终回复来自 `TurnStartResult`，文件断言直接读工作区。
  4. 报告为确定性结构；百分位算法有明确常量与文档（nearest-rank），空集合返回 0。
  5. 日志/报告只包含场景 id、指标与断言失败摘要，不输出模型输出全文、请求内容或凭据。

## 2. 本地参考 Agent 全量调研

快照日期：2026-12-29。全部 `references/` 项目均检查并记录；`goose` 按用户要求降权。

| 项目 | 提交号 | 相关性 | 证据路径 | 设计模式/算法/数据结构 | 依赖/SDK/测试 | 可借鉴与不适用项 |
|---|---|---|---|---|---|---|
| aider | `5dc9490bb35f` | 相关（benchmark 运行器） | `aider/benchmark/benchmark.py`（exercism 风格任务集、结果目录、通过率汇总、绘图脚本 `plots.py`/`over_time.py`） | 任务目录 → 运行 → 结果 JSON → 汇总统计/趋势图 | Python；typer/pandas | **借鉴**：任务集+结果汇总+趋势对比；**不采用**：Python 绑定与 Docker 批量执行 |
| claude-code | `ff48a07d3757` | 相关（评测报告 schema） | `references/system-prompts-leaks/Anthropic/claude-code/skills/claude-api/shared/evals/report/SCHEMA.md`（`hillclimb/v2`：`metrics`/`variants`/`examples`/`summary`/`perf_fields` 默认 `cost_usd,in_tokens,out_tokens,tool_calls,latency_s`；`binary`/`float`/`judge` 指标类型与 CI/split） | 变体对比 + 每例得分 + 性能字段 + 汇总基线 | TS/Markdown | **借鉴**：报告固定性能字段（token/成本/工具调用/延迟）与变体基线思路；**不采用**：多轮 hillclimb/HTML 渲染 |
| cline | `9989d14323e8` | 直接相关 | `evals/ARCHITECTURE.md`（三层：契约/冒烟/E2E；场景目录 `config.json` + `template/` + `workspace/`；结果 `report.json`+`summary.md`；失败保留 workspace）、`evals/analysis/src/metrics.ts`（`pass@k = 1 - C(n-c,k)/C(n,k)`、`pass^k = C(c,k)/C(n,k)`、flakiness 熵） | 场景目录清单 + 多次试验 + 指标分析 + 报告/基线 | TS；vitest | **借鉴**：每场景目录 `config.json`+`template/`+`workspace/`、`report.json`+`summary.md`、失败保留现场、pass@k 公式；**不采用**：CLI 子进程驱动与外部 benchmark 子模块 |
| codex | `c38deaad7415` | 低（测试设施） | `codex-rs/otel/tests`、`codex-rs/state/src/*_tests.rs`（未见独立 eval runner/固定任务集） | 单元/集成/快照测试为主 | Rust | **不采用**：无 EvalRunner 机制；借鉴其 `#[ignore]` 真实端点契约测试分层 |
| crush | `815e0190c71d` | 低 | `internal/ui/model/*bench_test.go`（Go benchmark 仅性能） | Go benchmark | Go | **不采用**：仅微基准，无 Agent 评测 |
| deepseek-harness | `e018ed8b99ec` | 相关（基准与录制） | `benchmarks/AGENTS.md`（按用户路径组织基准、固定输入常量、禁用录制 session/网络、预算不可被环境变量覆盖、报告足够原始+聚合数据）、`vendor/.../llm-replay`（基准依赖回放） | 基准目录按用户路径、固定合成输入、原始+聚合报告、回放替代真实服务 | TS；Vitest | **借鉴**：禁用真实录制/网络用回放、固定输入、报告保留原始与聚合数据；**不采用**：浏览器/内存压测体系 |
| gemini-cli | `65067659da4d` | 直接相关 | `evals/README.md`（行为评测定位、`ALWAYS_PASSES`/`USUALLY_PASSES`、断言明确具体）、`evals/statistics-helper.ts`（平均值/舍入）、`evals/llm-judge.ts`（Yes/No judge + 自一致性多数投票）、`evals/*.eval.ts` | 行为 eval 文件 + helper 统计 + LLM judge | TS；vitest-evals | **借鉴**：断言明确具体、行为评测分层、统计辅助；**不采用**：TS eval 文件与 LLM judge（后续项） |
| goose | `bdaead165409` | 按用户要求降权 | `evals/` 存在但权重降低 | — | Go/Python | **不采用**（用户明确不作为主要参考） |
| grok-build | `2bdd1d6a6369` | 低 | 未见独立 eval runner；有 Rust benches 与 session 事件测试 | Rust 测试/bench | Rust | **不采用** |
| minimax-code | `83d6ef829e74` | 相关（eval 上报） | `packages/local-runtime/src/eval/{types,reporter,snapshot,payload,transport}.ts`（`LocalEvalReporter` 生命周期：beginTurn/reportToolCall/reportToolResult/reportAssistantMessage/reportUsage/finishTurn；轨迹步、payload 脱敏与字节上限、批量上传） | 运行时事件 → 版本化 EvalStep 轨迹 + 脱敏 + 批量上报 | TS | **借鉴**：评测轨迹按 turn/tool/message/usage 结构化、脱敏与上限；**不采用**：远端上报传输 |
| openclaude | `02223d95c6c8` | 低 | 未检索到独立 eval runner（`src/utils/telemetry` 仅有本地 tracing） | — | TS | **不采用** |
| opencode | `b12e47f12dbd` | 低 | 未检索到独立 eval suite/runner | — | TS | **不采用** |
| openhands | `d013c64a6b05` | 低（仅前端） | 无后端 eval 实现 | — | TS/React | **不采用** |
| pi | `a6f957f279b5` | 直接相关 | `packages/evals/README.md` + `src/{cli,docker,plan,report,harness}.ts`（配对臂 `without_docs`/`with_docs`、每臂独立容器、`(case, variant, repetition)` 计划、交替重复顺序降偏差、解析 Vitest JSON、缺失臂记失败继续 cohort、阻塞配对保留 headline） | 计划展开 → 隔离执行 → 报告配对 → 聚合 lift | TS；vitest-evals；Docker | **借鉴**：场景执行失败不中断其余场景、结果配对/聚合、重复交替顺序；**不采用**：Docker 双镜像与文档 lift |
| qwen-code | `b41dd7011df8` | 低 | `docs/benchmarks`、`scripts/benchmarks`（与 gemini-cli 同源基准脚本） | 基准脚本 | TS | **不采用**：与 gemini-cli 重复 |
| rig | `96958b725c2c` | 相关（回放基础） | `crates/rig-cassette`（录制/回放）、`crates/rig-core` 测试工具 | cassette 回放做确定性测试 | Rust | **借鉴**：cassette 作为离线确定性来源（本项目已有 `CassetteProvider`）；**不采用**：框架耦合 |
| system-prompts-leaks | `b805324127e6` | 相关（评测报告语料） | `Anthropic/claude-code/skills/claude-api/shared/evals/report/SCHEMA.md`、`build-eval.md`、`eval-hillclimb.md` | 报告 schema 与 hillclimb 流程 | 只读语料 | **借鉴**：报告字段清单（成本/token/工具调用/延迟）与基线对比；见 claude-code 行 |

## 3. 网络检索记录

检索日期：2026-12-29（Asia/Shanghai）。

| 日期 | 查询词/目的 | 来源 URL/文献 | 版本/提交/年份 | 关键结论 | 用于决策 |
|---|---|---|---|---|---|
| 2026-12-29 | Pydantic Evals 框架设计 | `https://ai.pydantic.dev/evals/`（HTTP 200） | 最新文档 | `Dataset`/`Case`/`Evaluator` 分层，内置 Evaluator + LLM Judge + 自定义 Evaluator、多轮评估、报告与基线、pytest 集成 | §4 外部框架对比；借鉴 Dataset/Case/Evaluator 分层与报告结构 |
| 2026-12-29 | Mastra Evals | `https://mastra.ai/docs/evals/overview`（HTTP 200） | 最新文档 | `Scorer` 内置评分器、Datasets/Experiments、CI/Vitest 集成、多轮评估 | §4：借鉴「场景批次 + 评分器 + CI」；不采用 TS 运行时 |
| 2026-12-29 | UK AISI Inspect AI | `https://inspect.aisi.org.uk/`（HTTP 200） | 最新文档 | `Task`/`Dataset`/`Solver`/`Scorer` 四元组、Log Viewer、缓存、并发、标准 Scorer 与自定义 Scorer | §4：四元组结构与本项目端口映射 |
| 2026-12-29 | Promptfoo 断言体系 | `https://www.promptfoo.dev/docs/configuration/expected-outputs/`（HTTP 200） | 最新文档 | 声明式 YAML 断言（contains/regex/json-schema 等）、CI 失败退出码 | §7 断言设计：声明式、可解释失败原因 |
| 2026-12-29 | LangSmith 评测 | `https://docs.smith.langchain.com/evaluation`（HTTP 200） | 最新文档 | 数据集 + 实验（experiment）+ 评估器 + 对比视图 | §4：实验/基线概念；不采用云端服务 |
| 2026-12-29 | DeepEval | `https://docs.confident-ai.com/`（HTTP 200） | 最新文档 | pytest 风格 LLM 评测 + 多指标（LLM-as-judge） | §4：不采用（需 LLM judge，后续项） |
| 2026-12-29 | Rust 评测工具候选 | `https://crates.io/api/v1/crates?q=llm%20eval` | `genai-agents-eval 0.3.2`（228 dl）、`tinyeval 0.13.0`（79 dl）、`warble-eval-runner 0.22.0`（571 dl）、`evalcore 0.7.5`（176 dl）等 | 均为个人/小众项目（下载量几十～几百），无生产验证，且多为特定框架绑定 | §6：不引入第三方 Rust eval crate，复用本仓库端口实现领域编排 |
| 2026-12-29 | 通用测试/基准 crate | `https://crates.io/api/v1/crates/{criterion,insta,proptest}` | `criterion 0.8.2`（3.9 亿下载）、`insta 1.49.0`（1.57 亿）、`proptest 1.12.0`（3.09 亿） | 成熟，但定位为微基准/快照/性质测试，不提供 Agent 场景/断言/报告模型 | §6：H6 后续故障注入/性能基准可用；本批 EvalRunner 不引入新依赖 |
| 2026-12-29 | HumanEval（pass@k 定义） | `https://export.arxiv.org/api/query?id_list=2107.03374` | Chen 等，2021-07-07，arXiv:2107.03374 | 无偏 pass@k 估计 `1 - C(n-c,k)/C(n,k)` | §5：重复试验与 pass@k 的公式来源（本批不做 trials，留后续扩展点） |
| 2026-12-29 | AgentBench | `https://export.arxiv.org/api/query?id_list=2308.03688` | Liu 等，2023-08-07，arXiv:2308.03688 | 多环境 Agent 基准需要统一评分与任务集 | §5：固定任务集 + 可复现评测 |
| 2026-12-29 | AI Agents That Matter | `https://export.arxiv.org/api/query?id_list=2407.01502` | Kapoor 等，2024-07-01，arXiv:2407.01502 | 评测必须同时报告成本与准确率，避免只看成功率 | §5/§7：报告固定输出 token/成本/延迟/步数 |

## 4. 外部 Agent 框架对比

候选池按 `AGENTS.md`：rig-core、AgentScope、LangGraph、AutoGen/Microsoft Agent Framework、Semantic Kernel、OpenAI Agents SDK、PydanticAI、Mastra、CrewAI、LlamaIndex、Haystack；所有候选权重相同。

| 框架/项目 | 版本/提交 | 评测机制 | 依赖/组件 | 优势 | 代价/风险 | 对 OpenCreative 适配性 |
|---|---|---|---|---|---|---|
| PydanticAI（Pydantic Evals） | `8fef6b98b62d` | `Dataset`/`Case`/`Evaluator`（内置/LLM Judge/自定义）、报告、pytest 集成 | Python；pydantic-evals | 分层清晰、报告完善、可接 LLM judge | Python 运行时；LLM judge 需真实模型 | **借鉴**：Dataset/Case/Evaluator 分层与报告字段；**不采用**：Python 框架 |
| Mastra | `d4e5ca952191` | `Scorer` + Datasets/Experiments + CI/Vitest | TypeScript | CI 友好、多轮评估 | TS 运行时 | **不采用** |
| OpenAI Agents SDK | `dd0cc4e44a21` | 内置 tracing（非评分）；评测由外部 evals 平台/工具承担 | Python | tracing 完整 | 无内建离线评测运行器 | **不采用**：与 OTel 适配器职责重叠 |
| LangGraph / LangSmith | `5069018864d5` | LangSmith 数据集 + experiment + evaluator + 对比视图 | Python/JS；云端 | 实验对比成熟 | 云服务/平台依赖，离线 CI 弱 | **不采用** |
| Inspect AI（UK AISI） | 最新文档 | `Task`/`Dataset`/`Solver`/`Scorer` 四元组 + log viewer | Python | 开源评测框架完整 | Python 运行时；与 Rust Core 无直接集成 | **借鉴**：任务/数据集/求解器/评分器四元组映射为 Scenario/Provider/Suite/Assertions |
| AgentScope | `9c6e132513d6` | 未检索到独立离线 eval runner（本地 sparse checkout 无 eval 模块） | Python | — | — | **不采用** |
| LlamaIndex / Haystack | 最新 HEAD 同前 | 偏 RAG 评估指标（faithfulness/relevancy）与流水线评测 | Python | RAG 指标丰富 | 不覆盖 Agent 工具/事件/成本评测 | **排除**（记录理由） |
| rig-core | `96958b725c2c` | `rig-cassette` 录制/回放用于确定性测试；无固定任务集/报告 | Rust | cassette 回放模型成熟 | 无 runner/断言/报告 | **借鉴**：cassette 离线回放（本项目已有并扩展规范化） |
| CrewAI / Semantic Kernel | 最新 HEAD 同前 | 无内建离线 eval runner（平台/外部工具） | Python/.NET | — | — | **排除**（记录理由） |

## 5. 理论基础、论文与标准映射

| 论文/标准/报告 | 作者/机构/年份 | 核心结论 | 落地映射 | 不适用边界 |
|---|---|---|---|---|
| HumanEval：Evaluating Large Language Models Trained on Code（arXiv:2107.03374） | Chen 等，2021 | 用 pass@k 无偏估计衡量非确定性生成：`1 - C(n-c,k)/C(n,k)` | 预留 `trials` 扩展点；当前报告以单次试验成功率 + 延迟/成本为主 | 本批不做多次采样与 pass@k 计算（后续扩展） |
| AI Agents That Matter（arXiv:2407.01502） | Kapoor 等，2024 | 评测必须同时报告成本与准确率，避免只优化成功率 | `EvalSummary` 固定输出 token、成本、模型/工具调用步数与延迟 p50/p95 | 论文关注整体评测方法论，不规定具体 DTO |
| AgentBench（arXiv:2308.03688） | Liu 等，2023 | 多环境 Agent 基准需要统一任务集与可复现评分 | 固定任务集（代码修复/只读问答/审批写入/长会话压缩）+ 离线 cassette 回放 | 不引入其 Docker 多环境 |
| OpenTelemetry GenAI 语义约定（同前） | OTel 社区 | 观测与评测需共享低基数指标名 | 评测指标字段与 OTel 适配器一致（tokens/cost/latency/model calls/tool calls） | 评测报告不直接依赖 OTel 后端 |

## 6. 候选开源组件成熟度矩阵

| 候选 | 版本 | 许可证 | stars/下载量/生产采用 | 最近 release/commit | 维护与安全 | 功能/协议覆盖 | 测试/文档 | 适配性 | 结论 |
|---|---|---|---|---|---|---|---|---|---|
| 现有 `CassetteStore`/`CassetteProvider`（本项目） | 现有 workspace | MIT | 项目内生产代码，已用于 `provider_cassette` 测试与契约测试 | 当前 HEAD | 活跃 | 录制/回放、严格请求匹配、版本/ID 校验 | 已有测试 | 新增 `canonicalizer` 后可跨目录回放 | **复用并扩展** |
| 现有 `StateMachineAgentLoop` + `MockProvider` + SQLite 内存库 | 现有 workspace | MIT | 项目内核心运行时 | 当前 HEAD | 活跃 | 完整 turn、事件、账单账本、审批/工具 | 大量测试 | 评测直接走生产代码路径 | **复用** |
| `genai-agents-eval` / `tinyeval` / `warble-eval-runner` / `evalcore` | 0.3.2 / 0.13.0 / 0.22.0 / 0.7.5 | 以 crates.io 为准 | 下载量 79～571，无生产采用证据 | 2026 | 小众，稳定性未知 | 部分提供 dataset/scorer，但绑定各自框架或外部服务 | 较少 | 与本项目端口/报告字段不匹配，引入即第二套评测体系 | **不采用** |
| `criterion` / `insta` / `proptest` | 0.8.2 / 1.49.0 / 1.12.0 | MIT/Apache-2.0 | 亿级下载，广泛生产使用 | 2026 | 活跃 | 微基准/快照/性质测试 | 完善 | 不提供 Agent 场景/断言/报告模型；H6 后续基准与性质测试可引入 | **不采用（本批）** |
| Inspect AI / Pydantic Evals / Promptfoo | 最新 | MIT/Apache-2.0 | 高 star，生产采用 | 2026 | 活跃 | 完整 eval 框架，但为 Python/Node 运行时 | 完善 | 与 Rust Core 集成需跨进程/跨语言，CI 增加运行时依赖 | **不采用**（记录理由） |

## 7. 方案对比与推荐

### 7.1 备选方案

1. **方案 A（推荐）：Rust 端口化 EvalRunner + 文件场景加载 + cassette 规范化回放 + 声明式断言 + 报告 + CLI `eval` + 内置 4 场景**
   - `harness/eval/{mod,types,ports,loader,assertions,metrics,runner}.rs`；`provider/cassette/canonical.rs` + `record_with/replay_with`；`infrastructure/persistence/eval.rs`（`InMemoryEvalStoreFactory`）；CLI `eval` 子命令；仓库根 `evals/` 提供 4 个场景与录制 cassette。
   - 代价：扩展 cassette 请求规范化 API（破坏性新增构造器，默认 `record/replay` 语义不变）；新增运行时工具（无新依赖）。
   - 收益：评测走生产 AgentLoop + 账本/事件路径；CI 离线可复现；报告字段固定；断言可解释；CLI 可直接在 CI 运行。
2. **方案 B：引入 Pydantic Evals / Inspect AI / Promptfoo 作为评测运行器**
   - 使用成熟 Python/Node 评测框架定义场景与断言，Rust Core 暴露 CLI 被其调用。
   - 代价：CI 增加 Python/Node 运行时与依赖；两套场景/报告模型；模型调用仍需离线回放（需跨进程 cassette）；与项目 Rust-only 工程约束冲突。
   - 收益：评测框架成熟、指标丰富（含 LLM judge）；但集成成本高。
3. **方案 C：仅用 Rust 集成测试，不提供 EvalRunner/报告/CLI**
   - 把每个场景写成 `#[tokio::test]`。
   - 代价：无结构化报告（成功率/成本/p50/p95）、无固定任务集加载、CI 产物不可比对，不满足设计 11 验收。

### 7.2 推荐方案

- 推荐 **方案 A**：与设计 11 的端口/报告目标一致、零新依赖、CI 完全离线，同时保留后续接入外部评测框架的端口边界。
- 默认约束：每个场景必须配置 cassette（缺失即失败）；回放结束必须 `verify_consumed`；工作区位于临时目录默认清理；`EvalRunner` 顺序执行（串行保证隔离与确定性）。
- 放弃 B 的原因：跨语言运行时与第二套评测模型，违背本地 Rust 闭包与「不引入第二套体系」原则；放弃 C 的原因：无报告与任务集，属残缺实现。
- 自研边界：仅实现场景加载、声明式断言、指标聚合/百分位与报告渲染（领域编排与端口适配）；模型回放复用 `CassetteProvider`，Agent 执行复用 `StateMachineAgentLoop`，账本复用 `model_calls` 仓储。

## 8. 用户确认

- 确认方式：2026-12-29 拟用选项式 `message_user__request_user_input` 提交 Q1（方案 A/B/C）、Q2（报告格式：Markdown+JSON / 仅 JSON / 仅 Markdown）、Q3（固定任务集范围：4 个内置场景+cassette / 仅框架无内置场景）。
- 工具返回：`request_user_input is unavailable in Default mode`。
- 处理：按 `AGENTS.md` 第 9 节第 8 条记录无法询问原因，采用推荐项——方案 A；CLI 同时支持 Markdown 与 `--json`；内置 4 个固定场景与录制 cassette。
- 关联 ADR：`docs/adr/0020-eval-runner.md`（已接受）。

## 9. 实现边界、风险与不采纳项

- 目标模块：
  - `harness/eval/{mod,types,ports,loader,assertions,metrics,runner}.rs`：`EvalSuite`/`EvalScenario`/`EvalSettingsOverride`/`EvalAssertions`/`ExpectedFile`；`EvalScenarioResult`/`EvalReport`/`EvalSummary`/`EvalError`；`EvalRunner`/`EvalProviderFactory`/`EvalProviderHandle`/`EvalStoreFactory`/`ScenarioLoader`；`FileScenarioLoader`；`DefaultEvalRunner` + `EvalRunnerOptions`；`CassetteEvalProviderFactory`；`percentile_ms`/`summarize`/`render_markdown`。
  - `harness/provider/cassette/canonical.rs`：`CassetteRequestCanonicalizer`/`IdentityCanonicalizer`/`PathSubstitutionCanonicalizer`；`CassetteProvider::{record_with, replay_with}`。
  - `infrastructure/persistence/eval.rs`：`InMemoryEvalStoreFactory`（每场景 `SqliteDatabase::open_in_memory()`）。
  - `harness/mod.rs` 导出 eval 端口与类型；`crates/oc-cli/src/main.rs` + `eval_cmd.rs`：`eval` 子命令。
  - 仓库根 `evals/`：`suite.json`、`scenarios/{code_fix,readonly_qa,approval_write,long_compaction}/`、`cassettes/*.json`。
- 失败/取消/恢复/并发/安全语义：
  1. 场景加载校验：id 仅 `[A-Za-z0-9_-]`、工作区路径相对且无 `..`、cassette 非空、断言字段类型正确（`deny_unknown_fields`）；损坏/缺失即 `EvalError`。
  2. 执行失败隔离：单场景运行错误/断言失败记录为失败结果并继续其余场景；`cancel` 置位立即返回 `EvalError::Cancelled` 并清理当前工作区。
  3. 回放完整性：场景结束调用 `finalize` 校验 cassette 全部消费；未消费或请求不匹配计入失败原因。
  4. 路径安全：`expected_files` 与 fixture 写入都拒绝绝对路径/`..`；报告不包含工作区绝对路径或模型输出全文。
  5. 工作区清理：默认删除运行目录；删除失败仅 `tracing::warn`，不覆盖评测结果。
- 不采纳项：方案 B/C；LLM-as-judge；pass@k/pass^k 重复试验；Docker/容器隔离；云端评测平台；新 crate 依赖。

## 10. 验收与回归计划

- 验收标准：
  1. 场景加载：目录布局 `<root>/suite.json?` + `<root>/scenarios/<id>/scenario.json` + `workspace/` 正确解析；非法 id/路径/未知字段被拒绝。
  2. Cassette 规范化：`PathSubstitutionCanonicalizer` 将路径（含 `\`/`/` 变体）替换为 `{{workspace}}`；同一 cassette 可在不同工作区路径下录制/回放一致；默认 `record/replay` 行为不变。
  3. Runner：成功场景给出正确 token/成本/模型调用/工具调用/延迟；断言失败（回复片段缺失、文件缺失/内容不符、缺少/禁止工具、缺少事件、超预算）全部产出明确失败原因；cassette 缺失或未消费完场景失败；`cancel` 返回 `EvalError::Cancelled`。
  4. 报告：`EvalSummary` 输出成功率、步数、token、成本、p50/p95（nearest-rank）；`render_markdown` 含每场景结果与失败原因；空套件合法（成功率 0、延迟 0）。
  5. 内置任务集：`evals/` 4 个场景在回放模式下全部通过（代码修复写文件内容正确、只读问答不调用写工具、审批写入调用 `write_file` 且文件落盘、长会话触发 `context_compacted` 事件），且不访问网络。
  6. CLI：`opencreative-core eval --suite evals --cassettes evals/cassettes` 输出报告并返回成功；场景失败时返回非零（由测试直接调用 `run_eval_command` 或验证退出码逻辑）。
  7. 回归：配置总数 134、内置工具 47、协议不变（`PROTOCOL_VERSION` 保持 `2026-12-29.2`）；`cargo xtask check` 通过；新增/修改文件满足行数与函数长度限制。
- 测试层级与失败路径：
  - 白盒 `src/testing/eval.rs`：百分位/汇总/成功率/空集合、canonicalizer 路径替换（正反斜杠）、场景 id/路径校验、断言纯规则（事件/工具/预算）。
  - 集成 `tests/eval_runner.rs`：文件加载、录制→异路径回放、失败断言与 continue-on-failure、cassette 缺失/未消费、取消、内置 `evals/` 套件离线通过；`#[ignore]` 录制测试重生成 cassette。
  - 既有 `provider_cassette`/`telemetry` 等回归。
- 可观测指标与回滚：评测为 CLI 工具，不改运行时；回滚删除 `harness/eval`、CLI 子命令与 `evals/` 即可；报告只输出指标与断言摘要。

## 11. 实施结果与门禁

- 实施结果（2026-12-29，已验收）：
  - `harness/eval/`：`types.rs`（场景/覆盖/断言/结果/报告/错误与路径校验）、`ports.rs`（`EvalRunner`/`EvalProviderFactory`/`EvalProviderHandle`/`EvalStoreFactory`/`ScenarioLoader`）、`loader.rs`（`FileScenarioLoader`，`deny_unknown_fields` + id/路径校验 + 128 场景上限）、`assertions.rs`、`metrics.rs`（nearest-rank 百分位、汇总、Markdown）、`runner.rs`（`DefaultEvalRunner`/`EvalRunnerOptions`/`CassetteEvalProviderFactory`）、`scenario_support.rs`（隔离工作区/内存会话/AgentLoop 装配/事件分页/结果构建）。
  - `harness/provider/cassette/canonical.rs`：`CassetteRequestCanonicalizer`/`IdentityCanonicalizer`/`PathSubstitutionCanonicalizer`（原始路径、规范路径 `\\?\` 与 `/` 变体按长度降序替换为 `{{workspace}}`）；`CassetteProvider::{record_with, replay_with}`；规范化同时清除依赖系统提示词路径的 `prompt_cache.key`（保留 `stable_prefix`）。
  - `infrastructure/persistence/eval.rs`：`InMemoryEvalStoreFactory`（每场景 `SqliteDatabase::open_in_memory()`，`lib.rs` 导出）。
  - CLI：`opencreative-core eval --suite <dir> --cassettes <dir> [--json] [--keep-workspaces]`；失败场景输出报告后返回非零退出码；`eval_cmd.rs` 仅做参数解析与输出。
  - 仓库 `evals/`：`suite.json` + 4 场景（`code_fix` 3 交互、`readonly_qa` 2 交互、`approval_write` 2 交互、`long_compaction` 3 交互含 1 次自动压缩摘要）；cassette 由 `#[ignore]` 录制测试通过 `record_with` + 脚本化 `MockProvider` 生成，常规测试只走离线回放。
  - 测试：白盒 `testing::eval` 6 项（百分位/汇总、规范化、id/路径校验、设置覆盖、断言规则）；集成 `tests/eval_runner.rs` 8 项 + 1 项 `#[ignore]` 录制测试（文件加载、未知字段/越界路径、跨路径回放与工作区清理、断言失败隔离、缺失/unplayed cassette、取消、保留工作区、内置 4 场景离线通过）；CLI `crates/oc-cli/tests/eval_command.rs` 2 项（JSON 报告成功退出码、失败场景非零退出码）。
  - 门禁（2026-12-29）：`cargo fmt --all`、`git diff --check`、`cargo clippy --workspace --all-targets --offline -- -D warnings`、`cargo test --workspace --offline --exclude oc-sandbox-native`、`cargo xtask schema --check`、`cargo xtask check` 全部通过；配置总数 134、内置工具 47、`PROTOCOL_VERSION` 保持 `2026-12-29.2`、无新依赖。
  - 已知边界与后续：系统提示词含 `{{platform}}`（windows/macos/linux），跨 OS 复用同一 cassette 仍会不匹配（后续按平台分目录或平台规范化）；未实现 trials/pass@k/pass^k、LLM-as-judge、故障注入 runner、性能基准与 MCP 级 cassette。
