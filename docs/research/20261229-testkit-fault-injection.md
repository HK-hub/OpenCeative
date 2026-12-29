# 调研与决策：H6 测试支撑 oc-testkit 与故障注入矩阵

- 日期：2026-12-29
- 关联需求/ADR/RFC/设计：`docs/design/harness/11-可观测性评测与测试.md` §6/§7/§8、ADR-0021
- 关联规则：`AGENTS.md` 第 9、10、15 节、`docs/rules/reference-research.md`、`docs/standards/testing.md`
- 调研结论：新增独立测试支撑 crate `oc-testkit`（端口级故障装饰器 + `FaultInjector` 触发器 + 脚本化替身 + 断言/临时目录辅助），以 `proptest 1.12.0`（仅 dev-dependency）补关键纯算法性质测试；不引入生产 failpoint，不引入 HTTP mock server 依赖。

## 1. 问题与约束

- 要解决的问题：设计 11 明确要求 `TestSupport: FakeClock/FakeId/FaultInjector/ScriptedProvider/CassetteProvider/InMemoryStores` 与故障注入矩阵（429/5xx/超时/流中断/取消/Repository 提交失败/进程崩溃/损坏 SSE/超大输出），并要求「关键纯算法有性质测试」「故障注入与恢复回放进入 CI」「断言错误分类、无脏状态、可恢复/安全终止」；当前只有零散 `tests/common/` 夹具与事件级恢复测试，缺可复用故障注入器、传输/工具/事务边界故障注入与性质测试。
- 架构与安全边界：`oc-core` 是唯一组合根与 IO 适配器层；测试替身只能实现既有端口（`ChatProvider`、`HttpTransport`、`Tool`、`UnitOfWorkFactory`、`Clock`），不得绕过端口或让生产代码感知测试；测试不依赖真实网络、真实凭据或本机工具；`oc-testkit` 只能作为开发/测试依赖存在，不得被生产二进制引用。
- 已有方案与不变量：设计 11 已审核（2026-12-25）；`docs/standards/rust-large-scale-proposal.md` 已确认测试组织方案 A（`tests/` + `src/testing/` + `oc-testkit`）；`docs/standards/testing.md` 要求确定性、无固定 `sleep`、失败用例断言错误类别与可恢复性；`cargo clippy --workspace --all-targets -- -D warnings` 与 `missing_docs` 对所有 crate 生效；配置/工具/协议不变量不得变化。

## 2. 本地参考 Agent 全量调研

快照日期：2026-12-29；提交号取自 `references/` 各仓库 `git rev-parse --short=10 HEAD`。

| 项目 | 提交号 | 相关性 | 证据路径 | 设计模式/算法/数据结构 | 依赖/SDK/测试 | 可借鉴与不适用项 |
|---|---|---|---|---|---|---|
| rig | `96958b725c` | **直接相关（最强）** | `test-support/rig-test-support/src/stream_faults.rs`、`test-support/rig-live-fakes/src/{clock,engine,net,script,protocol}.rs`、`test-support/rig-harness-test-support/src/lib.rs`、`test-support/rig-test-support/src/lib.rs` | 脚本化 SSE 流故障矩阵（切帧 `frames_before`/`SseShape`、流中断/半截帧）；`Fake` 本地脚本服务器 + `Script` as data（expect/send/wait/close）+ 虚拟 `Clock` + 帧记录 + `settled()` 同步；`rig_core::test_utils::{MockRuntime, MockScript, MockStreamEvent}` | Rust；`rig-cassette`、tokio、tungstenite；离线脚本与录制回放 | **借鉴**：故障矩阵按场景组织、脚本化响应/传输、虚拟时钟与到达同步（无固定 sleep）、严格匹配；**不采用**：Bevy/ECS 测试壳与 WebSocket 服务器，本仓库端口更窄 |
| opencode | `b12e47f12d` | **直接相关** | `packages/cli-rs/crates/service/src/testing.rs`、`packages/ai-rs/crates/opencode-ai/src/testing.rs`、`packages/ai-rs/crates/opencode-ai/examples/testing_fake_fetch.rs`、`packages/cli-rs/docs/testing.md` | 假 Transport：`Reply::{Status, Refused, Hang}`、按 URL 顺序回复、记录请求；`TestLlm`：FIFO 脚本化响应、请求捕获、arrival 通知、并发门控、`TestClient` 部分桩 | Rust；tokio `Notify/Semaphore`、futures | **借鉴**：`Hang` 模式、请求录制、到达通知、脚本化模型与部分桩；**不采用**：整仓库 parity/TUI 框架（当前非 TUI 任务） |
| deepseek-harness | `e018ed8b99` | **直接相关** | `packages/test-support/tool-testkit/src/index.ts`、`README.md`、`packages/test-support/session-snapshot/`、`benchmarks/AGENTS.md` | 独立 `test-support` 包族；工具夹具（`defineContentToolFixture`）直接走真实 `ToolExecutionPipeline` 的 prepare/dispatch/complete；会话快照套件与 fixture | TypeScript；Vitest | **借鉴**：测试支撑独立成包、夹具工具直接走生产管线、不得绕过生产阶段；**不采用**：Cordis/TS 运行时与快照套件 |
| codex | `c38deaad74` | 相关 | `codex-rs/app-server/tests/common/mock_model_server.rs`、`codex-rs/otel/src/provider_shutdown_tests.rs` | `wiremock` 顺序响应 SSE mock server；OTel 测试用 `fault_injected_mprotect` 注入系统调用故障 | Rust；`wiremock`、Tokio | **借鉴**：顺序 SSE 响应与错误分类断言；`fault_injected_mprotect` 证明系统调用级故障需专门隔离；**不采用**：`wiremock`（当前 `HttpTransport` 端口已可无 socket 注入） |
| crush | `815e0190c7` | 相关 | `internal/permission/testutil/mock.go`、`internal/agent/*_test.go` | 手写 `MockPermissionService` 实现端口接口，默认放行 | Go；testing | **借鉴**：按端口提供最小 Fake；**不采用**：Go 实现 |
| gemini-cli | `65067659da` | 相关 | `packages/test-utils/src/{test-rig,mock-utils,test-mcp-server,file-system-test-helpers}.ts`、`packages/test-utils/GEMINI.md` | 独立 `test-utils` 包：`TestRig` 启停 CLI、可编程 `TestMcpServerBuilder`、文件系统夹具 | TypeScript；Vitest、node-pty | **借鉴**：测试工具独立包、MCP fixture server 思路；**不采用**：Node 进程级 TestRig（当前 Core 进程内端口测试优先） |
| grok-build | `2bdd1d6a63` | 相关 | `crates/codegen/xai-grok-workspace/src/file_system/mock_fs.rs` | `MockFs` 实现文件系统端口；其余为常规 `#[cfg(test)]` 与 Rust 单测 | Rust | **借鉴**：端口级 Fake FS；**不采用**：未发现通用故障注入器 |
| minimax-code | `83d6ef829e` | 相关 | `packages/code-sdk-python/tests/fake_mcode.py`、`packages/local-runtime/test/unit/thread-goal/host-integration-testkit.ts`、`third_party/pi-mono/packages/agent/test/harness/session-test-utils.ts` | Fake CLI 可执行、`host-integration-testkit`、会话消息构造与临时目录清理 | TypeScript/Python；Vitest/pytest | **借鉴**：脚本化 CLI 替身、临时目录 `afterEach` 清理；**不采用**：TS/Python 运行时 |
| pi | `a6f957f279` | 低-中 | `apps/roam/test/things/{faults.ts,fake-clock.ts}`、`apps/roam/plugins/sessions/test/*` | 对写路径原型 `mock.method` 注入故障；`FakeClock` 手动推进并触发到期定时器 | TypeScript；Vitest | **借鉴**：可手动推进时钟、在写路径注入故障；**不采用**：TS 原型 mock，不迁移 App 层 |
| openclaude | `02223d95c6` | 相关 | `tests/sdk/helpers/mock-engine.ts` | `MockQueryEngine`：固定消息序列、`injectMessages`、`interrupt()` | Bun/Vitest | **借鉴**：脚本化引擎 + 中断控制；**不采用**：无故障矩阵 |
| openhands | `d013c64a6b` | 相关 | `tests/e2e/mock-llm/scripts/mock-llm-server.py`、`tests/e2e/mock-llm/utils/*` | OpenAI 兼容 mock server：脚本化 trajectory、SDK 异常→HTTP 状态码映射（429/408/503 等） | Python；`TestLLM` | **借鉴**：异常→错误分类映射、trajectory 脚本；**不采用**：Python HTTP server（端口层注入更轻） |
| qwen-code | `b41dd7011d` | 相关 | `packages/core/src/__mocks__/fs/promises.ts`、`integration-tests/hook-integration/mockHttpServer.ts`、`packages/serve/src/support/test-utils/slow-test-host.ts` | FS mock、mock HTTP server、慢宿主（流式/超时） | TypeScript；Vitest | **借鉴**：慢宿主用于超时/流式中断测试；**不采用**：TS 运行时 |
| cline | `9989d14323` | 相关 | `apps/vscode/src/test/{vscode-mock,host-provider-test-utils}.ts`、`src/test/fixtures/google-genai-mock.ts`、`sdk/packages/.../dom-test-utils.ts` | Vitest 环境 mock、外部 AI SDK mock、DOM 测试工具 | TypeScript；Vitest | **借鉴**：外部 SDK mock 夹具；**不采用**：VS Code 扩展测试壳 |
| openclaude / aider / goose / claude-code / system-prompts-leaks | 见下 | 排除/低 | aider `tests/fixtures/*`、goose `crates/goose-test-support/src/{lib,session,mcp,otel}.rs`、claude-code 仅插件/文档、system-prompts-leaks 提示词语料 | aider 使用 pytest 夹具；goose 提供 `goose-test-support`；claude-code 无源码证据；system-prompts-leaks 无代码 | Python/Go/文档 | **排除**：aider 无端口级故障注入；claude-code 无源码证据；system-prompts-leaks 仅提示词语料。goose 已降权但其 `goose-test-support`（session/mcp/otel 夹具 + MCP fixture server）作为 test-support crate 组织参考，不引入其组件 |

> 说明：`aider`、`goose`、`claude-code`、`system-prompts-leaks` 已逐项检查：无与 Rust 端口级故障注入/性质测试直接可复用的实现或依赖。

## 3. 网络检索记录

检索日期：2026-12-29（Asia/Shanghai）。`web_search` 工具在当前环境不可用（额度错误），改用直接 HTTP 检索 crates.io API、官方文档、GitHub raw 与 Crossref API，并记录 URL。

| 日期 | 查询词/目的 | 来源 URL/文献 | 版本/提交/年份 | 关键结论 | 用于决策 |
|---|---|---|---|---|---|
| 2026-12-29 | 性质测试 crate 版本/下载/许可证 | `https://crates.io/api/v1/crates/proptest` | `1.12.0`，309,143,109 下载，MIT OR Apache-2.0，更新 2026-10-10；GitHub `proptest-rs/proptest` 2346 stars，push 2026-10-10 | 活跃、主流、支持 shrink 与状态机（`proptest-state-machine` 同仓库） | §6 选型：dev-dependency `proptest` |
| 2026-12-29 | proptest 1.12.0 变更/兼容性 | `https://raw.githubusercontent.com/proptest-rs/proptest/main/proptest/CHANGELOG.md` | 1.12.0（MSRV 1.88；rand 0.10） | MSRV 1.88 ≤ 本项目 1.99；仅测试使用无生产影响 | §6 版本固定 `=1.12.0` |
| 2026-12-29 | 备选性质测试/故障注入 crate 对比 | `https://crates.io/api/v1/crates/{quickcheck,fail,wiremock,tokio-test,bolero,arbitrary,insta,proptest-state-machine}` | `quickcheck 1.1.0`（88.3M）、`fail 0.5.1`（28.1M，2022-10 后无新版）、`wiremock 0.6.5`（129.7M，806 stars）、`tokio-test 0.4.6`（121.8M）、`bolero 0.13.7`（7.6M）、`arbitrary 1.5.0`（237M）、`insta 1.49.0`（157M）、`proptest-state-machine 0.9.0`（5.1M） | quickcheck 更简单但策略/缩略弱；fail-rs 发布停滞且面向生产 failpoint；wiremock 适合真实 HTTP 但当前有 `HttpTransport` 端口；tokio-test 与现有 Tokio 原语重复；其余为 fuzz/快照专项 | §6 仅引入 `proptest`，不引入其余依赖 |
| 2026-12-29 | PydanticAI 测试模型 | `https://ai.pydantic.dev/testing/`（HTTP 200） | 最新文档（2026） | `TestModel` / `FunctionModel`、`InlineSnapshots`、pytest 集成 | §4 外部框架：借鉴脚本化模型与快照，不采用 Python 运行时 |
| 2026-12-29 | AgentScope MockModel 实现 | `https://raw.githubusercontent.com/agentscope-ai/agentscope/818e574b50e29e6336da88c00e70a3e049cb0e19/tests/utils.py`（仓库 main SHA `818e574b50e29e6336da88c00e70a3e049cb0e19`） | AgentScope `818e574b50`（2026） | `MockModel.set_responses` 支持 `ChatResponse | BaseException | list[...]`，流式可在中间抛异常；`AnyString`/`AnyValue` 通配断言；测试冻结时间 | §4：借鉴「响应脚本含异常/流中途异常」；不采用 Python |
| 2026-12-29 | LangGraph FakeChatModel | `https://raw.githubusercontent.com/langchain-ai/langgraph/main/libs/langgraph/tests/fake_chat.py`、`https://docs.langchain.com/oss/python/langgraph/test`（HTTP 200） | main（2026） | `FakeChatModel(GenericFakeChatModel)` 循环脚本消息；`bind_tools` 无操作；测试文档覆盖内存 checkpointer | §4：借鉴脚本化模型；不采用 Python |
| 2026-12-29 | OpenAI Agents SDK testing | `https://openai.github.io/openai-agents-python/testing/`（HTTP 200）、`https://raw.githubusercontent.com/openai/openai-agents-python/main/src/agents/testing/model.py` | main（2026） | 官方 `agents.testing` 提供测试模型与 sandbox/voice/realtime 测试辅助 | §4：借鉴官方独立 testing 子模块；不采用 Python |
| 2026-12-29 | QuickCheck 原始论文 | `https://api.crossref.org/works/10.1145/351240.351266` | Claessen & Hughes，ICFP 2000，DOI 10.1145/351240.351266 | 随机生成输入 + 失败收缩（shrinking）验证性质，替代逐例枚举 | §5：proptest 性质测试的理论来源 |
| 2026-12-29 | 故障注入经典综述 | `https://api.crossref.org/works/10.1109/2.585157` | Hsueh, Tsai & Iyer，IEEE Computer 30(4)，1997，DOI 10.1109/2.585157 | 故障注入按组件接口与故障类型分类（硬件/软件/瞬态），观察错误传播与失败行为 | §5：故障矩阵按端口边界分类并断言错误分类与无脏状态 |
| 2026-12-29 | 混沌工程原则 | `https://principlesofchaos.org/`（HTTP 200） | Principles of Chaos Engineering（2017） | 先定义稳态假设、注入真实世界故障、控制爆炸半径、持续自动化 | §5：测试环境内确定性故障注入与「稳态不变式」断言，不引入生产混沌 |

## 4. 外部 Agent 框架对比

候选池按 `AGENTS.md` 第 9 节：rig-core、AgentScope、LangGraph、AutoGen/Microsoft Agent Framework、Semantic Kernel、OpenAI Agents SDK、PydanticAI、Mastra、CrewAI、LlamaIndex、Haystack。所有候选权重相同；本次精读 4 个与测试支撑直接相关的框架（含 AgentScope），其余记录排除理由。

| 框架/项目 | 版本/提交 | 测试支撑机制 | 依赖/组件 | 优势 | 代价/风险 | 对 OpenCreative 的适配性 |
|---|---|---|---|---|---|---|
| AgentScope | `818e574b50`（`tests/utils.py`、`tests/agent_injection_test.py`） | `MockModel.set_responses` 接受响应/异常/流式块列表；`AnyString`/`AnyValue`；冻结时间；`Toolkit.call_tool` 直接测试 | Python；unittest/pydantic | 流中途异常、通配断言、时间冻结 | Python 运行时，无法复用代码 | **借鉴**：响应脚本含异常与流中途异常、到达/冻结语义；**不采用**：Python 实现 |
| PydanticAI（Pydantic Evals/Testing） | 最新文档（`ai.pydantic.dev/testing/`） | `TestModel`/`FunctionModel` 脚本化模型；`InlineSnapshots`；pytest 插件 | Python；pydantic | 测试模型与快照体验成熟 | Python 运行时 | **借鉴**：脚本化函数模型与内联快照理念；**不采用**：框架 |
| LangGraph | main（`tests/fake_chat.py`、LangGraph test 文档） | `FakeChatModel` 循环消息；`InMemorySaver`；状态图测试 | Python；langchain-core | 与图状态机测试结合紧密 | Python 运行时 | **借鉴**：脚本化模型；**不采用**：框架 |
| OpenAI Agents SDK | main（`src/agents/testing/model.py`、`docs/testing.md`） | 官方 `agents.testing` 测试模型、sandbox/voice/realtime 测试辅助 | Python | 官方测试模块分层清晰 | Python 运行时 | **借鉴**：独立 testing 子模块边界；**不采用**：框架 |
| Mastra / AutoGen(Microsoft Agent Framework) / Semantic Kernel / CrewAI / LlamaIndex / Haystack | 最新（未精读源码） | 均提供各自 Fake/Mock 模型或外部评测集成；无与 Rust 端口装饰器可直接复用的组件 | TS / Python / .NET | — | 跨语言运行时；测试模型绑定各自框架协议 | **排除**：不改变「端口级装饰器 + 属性测试」的决策；记录检索范围限制 |
| rig-core（本地参考） | `96958b725c` | `rig-test-support`/`rig-live-fakes`/`stream_faults` 等（见 §2） | Rust | 与项目语言/端口思想最接近 | Bevy/ECS 与本地 socket 测试壳偏重 | **借鉴**：故障矩阵与脚本化传输/时钟；**不采用**：测试壳实现 |

## 5. 理论基础、论文与标准映射

| 论文/标准/报告 | 作者/机构/年份 | 核心结论 | 落地映射 | 不适用边界 |
|---|---|---|---|---|
| QuickCheck: A Lightweight Tool for Random Testing of Haskell Programs（DOI 10.1145/351240.351266） | Claessen & Hughes，ICFP 2000 | 用随机生成的输入验证代数性质，失败时自动收缩到最小反例 | 使用 `proptest` 对 SSE 分块不变性、`AgentRun` 状态机、策略优先级、路径逃逸、token 估算、压缩切点写性质测试 | 不用于 UI/E2E；不替代契约测试；随机性固定种子可复现 |
| Fault Injection Techniques and Tools（DOI 10.1109/2.585157） | Hsueh, Tsai & Iyer，IEEE Computer 30(4)，1997 | 故障注入按组件接口与故障类型（瞬态/永久/错误返回）分类，用于评估错误检测与恢复机制 | 故障矩阵覆盖 Provider（限流/5xx/超时/流中断/挂起取消）、Transport（损坏 SSE/截断/超大事件/连接错误）、Tool（副作用前后失败/超大输出）、UnitOfWork（提交失败回滚） | 论文面向硬件/系统级可靠性；本项目只做测试环境内的确定性接口故障注入，不模拟硬件故障 |
| Principles of Chaos Engineering（principlesofchaos.org） | Principles of Chaos Engineering，2017 | 先定义稳态假设，再注入真实故障并限制爆炸半径，持续自动化 | 每个故障用例先建立「稳态不变式」（事件序号连续、无半截助手消息、无未提交脏数据），注入单一故障并断言恢复或安全终止；仅在测试进程内运行 | 不在生产环境做混沌实验；不引入随机故障频率 |

## 6. 候选开源组件成熟度矩阵

| 候选 | 版本 | 许可证 | stars/下载量/生产采用 | 最近 release/commit | 维护与安全 | 功能/覆盖 | 测试/文档 | 适配性 | 结论 |
|---|---|---|---|---|---|---|---|---|---|
| `proptest` | `1.12.0` | MIT OR Apache-2.0 | 309M 下载；GitHub 2346 stars；Rust 生态广泛使用 | 2026-10-10 | 活跃（2026-10-10 push）；无已知阻断公告 | 随机生成、收缩、`prop_compose`、状态机模块 | 完整 | 与本项目 Rust 2024/MSRV 1.99 兼容；仅 dev-dependency | **采用（dev-dependency，固定 1.12.0）** |
| `proptest-state-machine` | `0.9.0` | MIT OR Apache-2.0 | 5.1M 下载 | 2026-10-10 | 同仓库活跃 | 状态机 DSL | 文档较少 | 本批状态机性质可直接用 proptest 生成操作序列，无需额外 crate | 不采用（记录理由） |
| `quickcheck` | `1.1.0` | Unlicense OR MIT | 88.3M 下载 | 2026-10-10 | 活跃 | 基础随机测试 + shrink | 成熟但 API 较简 | 功能/策略弱于 proptest | 不采用 |
| `fail`（tikv/fail-rs） | `0.5.1` | Apache-2.0 | 28.1M 下载；377 stars | crate 2022-10，仓库 2026-12 push | 发布滞后 | 生产代码 failpoint 宏 + 运行时开关 | 中等 | 侵入生产代码、发布包含故障点，违背「测试替身仅存在于测试支撑」边界 | 不采用 |
| `wiremock` | `0.6.5` | MIT/Apache-2.0 | 129.7M 下载；806 stars；Codex 使用 | 2025-08-24 | 稳定 | 本地 HTTP mock server、匹配器、请求断言 | 完整 | 需要 socket/端口；`HttpTransport` 端口可直接注入装饰器，无需网络栈 | 不采用（保留给未来真实 HTTP 集成测试） |
| `tokio-test` | `0.4.6` | MIT | 121.8M 下载 | 2026-09-25 | 活跃 | 阻塞检查、mock IO | 完整 | 现有 `ManualClock` + Tokio `watch`/`Notify` 已满足；无额外收益 | 不采用 |
| `bolero` | `0.13.7` | MIT | 7.6M 下载 | 2026-10-03 | 活跃 | 属性测试 + fuzz 统一接口 | 中等 | 引入 cargo-fuzz/离线语料体系成本高，当前非 fuzz 任务 | 不采用 |
| `arbitrary` | `1.5.0` | MIT OR Apache-2.0 | 237M 下载 | 2026-10-06 | 活跃 | fuzz 输入派生 | 完整 | 与 fuzz 目标绑定 | 不采用 |
| `insta` | `1.49.0` | Apache-2.0 | 157M 下载 | 2026-10-03 | 活跃 | 快照测试 | 完整 | 现有确定性断言已足够；快照会引入评审噪声 | 不采用 |
| 自研 `oc-testkit` 端口装饰器 | 本项目 | MIT | 项目内测试基础设施 | 当前 | 活跃 | 领域端口级故障注入（Provider/Transport/Tool/UoW）与脚本替身 | 配套测试 | 找不到可直接复用、理解本项目端口语义的通用 Rust 故障注入组件；`fail-rs` 路径不适用 | **自研边界：仅薄装饰器 + 触发器 + 测试辅助，不重造协议/HTTP/调度** |

## 7. 方案对比与推荐

### 7.1 备选方案

1. **方案 A（推荐）：新增 `crates/oc-testkit` + `FaultInjector` 端口装饰器 + `proptest` 性质测试 + 故障矩阵测试**
   - 新增 workspace crate：`Trigger`/`FaultInjector`、`FaultInjectingProvider`、`FaultInjectingTransport`、`FaultInjectingTool`、`FaultInjectingUnitOfWorkFactory`、`ScriptedTool`、`TestDir`、事件断言；仅依赖 `oc-core`/`oc-protocol` 与既有底层 crate；`proptest` 仅 dev-dependency。
   - 收益：测试替身可跨 crate 复用；故障注入全部位于端口边界，不侵入生产代码；CI 离线确定性；与设计 11 的 TestSupport 清单一一对应。
   - 代价：新增一个仅测试用途 workspace member（不进入生产二进制）；需维护装饰器与端口签名同步。
2. **方案 B：不建新 crate，把故障注入辅助继续放进 `oc-core/tests/common/`**
   - 收益：workspace 成员最少。
   - 代价：`tests/common` 只能被 `oc-core` 集成测试引用，后续 `oc-client`/TUI/SDK 测试无法共享；目录继续膨胀已接近拆分阈值；与已确认的 `oc-testkit` 方案不一致。
3. **方案 C：生产代码引入 `fail`（fail-rs）failpoint 宏 + 外部 HTTP mock server**
   - 收益：可注入深层内部故障。
   - 代价：生产代码被故障点污染、需 feature/环境变量控制、发布包包含故障逻辑；wiremock 需 socket/端口，CI 易抖动；与「Ports & Adapters 测试替身」原则冲突。

### 7.2 推荐方案

- 推荐 **方案 A**：`oc-testkit` 提供领域端口级故障注入与脚本化替身，`proptest` 提供关键纯算法性质测试；默认不引入任何生产依赖变化与配置/协议变化。
- 默认约束：
  - `FaultInjector` 仅按确定性 `Trigger::{Once(n), First(n), Always}` 命中，记录调用与注入计数，可断言；
  - Provider 挂起故障通过 `Notify` 暴露到达信号，测试用到达通知后再取消，禁止固定 `sleep`；
  - 故障用例必须断言「错误分类 + 无脏状态（消息/事件/事务）+ 可恢复（清除故障后重试成功）或安全终止」；
  - 性质测试只覆盖纯函数/纯状态机，输入规模受限，默认确定性种子；
  - `oc-testkit` 不被任何生产 crate 依赖（仅 dev-dependency 或独立测试目标）。
- 放弃 B 的原因：与已确认测试组织方案及跨 crate 复用目标冲突；放弃 C 的原因：侵入生产代码且当前端口注入已覆盖设计 11 故障矩阵。
- 自研边界：`oc-testkit` 只实现端口装饰器、触发器与断言/临时目录辅助；HTTP/SSE 解析、Retry、AgentLoop、SQLite 事务等全部复用现有生产实现；性质测试复用 `proptest`，不自研随机生成/收缩框架。

## 8. 用户确认

- 确认方式：2026-12-29 调用选项式 ask-user-question 工具 `message_user__request_user_input`，提交 Q1（方案 A/B/C）与 Q2（性质测试依赖 proptest/quickcheck/无依赖）。
- 工具返回：`request_user_input is unavailable in Default mode`。
- 处理：按 `AGENTS.md` 第 9 节第 8 条记录无法询问原因，采用推荐项：方案 A（`oc-testkit` 端口装饰器）+ 性质测试依赖 `proptest 1.12.0`。
- 关联 ADR：`docs/adr/0021-testkit-fault-injection.md`（已接受）。

## 9. 实现边界、风险与不采纳项

- 目标模块：
  - `crates/oc-testkit/src/{lib,injector,provider,transport,repository,tool,workspace,assertions}.rs`；
  - `crates/oc-testkit/tests/{injector_contract,fault_provider,fault_transport,fault_repository,fault_tool,property_state_policy}.rs` + `tests/support/mod.rs`；
  - `crates/oc-core/src/testing/properties.rs`（白盒：SSE 分块不变性、路径解析、token 估算、压缩切点）与 `testing/mod.rs` 注册；
  - workspace `Cargo.toml` 增加 `oc-testkit` 成员与 `proptest = "=1.12.0"`（仅 dev-dependency）。
- 故障注入映射：
  1. Provider 429/5xx/过载/超时/流中断/取消：`FaultInjectingProvider` → `RetryingProvider`/`AgentLoop` 恢复与取消路径；
  2. HTTP 429+Retry-After、503、连接错误、损坏 SSE、截断流、超大 SSE 事件：`FaultInjectingTransport` + 真实 `OpenAiChatProvider`；
  3. 工具副作用前/后失败、超大输出截断/Spill：`FaultInjectingTool` + `ScriptedTool` + 生产 `ToolExecutor`；
  4. Repository 提交失败：`FaultInjectingUnitOfWorkFactory` + `with_unit_of_work`/`AgentLoop`，断言回滚原子性与可重试。
- 风险：
  - 端口签名变化会导致 `oc-testkit` 编译失败：作为契约测试的「哨兵」，随端口变更同步更新；
  - `proptest` 仅 dev-dependency，不影响生产依赖与构建时间（增量编译测试目标）；
  - 故障矩阵测试必须避免依赖真实时间：挂起用 `Notify` 到达信号、超时重试延迟设为配置允许的最小合法值（如 50ms）。
- 不采纳项：`fail-rs` 生产 failpoint、`wiremock`/`httpmock` 本地服务器、`tokio-test`/`bolero`/`arbitrary`/`insta`；性能基准（criterion）与 SLO 阈值留待 H6 后续任务。

## 10. 验收与回归计划

- 验收标准：
  1. `oc-testkit` 提供 `FaultInjector`（`Once`/`First`/`Always` 命中与计数）、Provider/Transport/Tool/UnitOfWork 故障装饰器、`ScriptedTool`、`TestDir` 与事件序号断言，公开 API 均有中文文档；
  2. 故障矩阵覆盖：Provider 429→重试成功、5xx 重试耗尽→`TurnFailed` 且无半截助手消息、流中断→恢复重试无重复文本、挂起→取消返回 `Cancelled` 且事件序号连续；HTTP 429（Retry-After）/503/损坏 SSE/截断流/超大 SSE 事件分类正确；工具副作用前/后失败与超大输出 Spill；UnitOfWork 提交失败原子回滚且后续重试成功、AgentLoop turn 启动提交失败无部分状态；
  3. 性质测试：SSE 分块边界不变性与空输入、`AgentRun` 预算/重复 ticket/序列化往返、策略优先级与同优先级更严格动作胜出、路径 `..` 逃逸拒绝、token 估算非负与消息开销、压缩切点不切断工具对；
  4. 全部测试离线确定性、无固定 `sleep`；`cargo fmt --all`、`git diff --check`、`cargo clippy --workspace --all-targets --offline -- -D warnings`、`cargo test --workspace --offline --exclude oc-sandbox-native`、`cargo xtask schema --check`、`cargo xtask check` 通过；
  5. 不变量不变：配置总数 134、内置工具 47、`PROTOCOL_VERSION = "2026-12-29.2"`；生产依赖无新增（`proptest` 仅 dev-dependency）。
- 测试层级：契约测试（`injector_contract`）、集成故障矩阵（4 个 `fault_*` 文件）、白盒性质测试（`testing/properties`）、公开 API 性质测试（`property_state_policy`）。
- 回滚方案：删除 `crates/oc-testkit`、workspace 成员与 `proptest` dev-dependency、`testing/properties.rs` 即可回滚，不影响生产代码与数据库。

## 11. 实施结果与门禁

- 实施结果（2026-12-29，已验收）：
  - `crates/oc-testkit`：`src/{lib,injector,provider,transport,repository,tool,workspace,assertions}.rs`；`FaultInjector`/`Trigger::{Once,First,Always}`；`FaultInjectingProvider`（`Error`/`AbortStreamAfter`/`Hang` + `entered()` 到达通知）；`FaultInjectingTransport`（`Error`/`Response`/`AbortBody`/`Hang`）；`FaultInjectingUnitOfWorkFactory` + `with_injected_unit_of_work_fault`；`FaultInjectingTool` + `ScriptedTool`；`TestDir`；事件断言 `assert_contiguous_event_seq`/`count_events`/`last_event`。
  - 故障矩阵测试：`crates/oc-testkit/tests/{injector_contract,fault_provider,fault_transport,fault_repository,fault_tool}.rs`；性质测试：`crates/oc-core/src/testing/properties.rs`（白盒）与 `crates/oc-testkit/tests/property_state_policy.rs`（公开 API）。
  - workspace：新增 `crates/oc-testkit` 成员（仅测试支撑，无生产 crate 依赖）；`proptest = "=1.12.0"` 仅作为 `oc-core`/`oc-testkit` 的 dev-dependency；`Cargo.lock` 新增 proptest 及其 7 个传递测试依赖。
  - 测试结果：新增 32 项测试全部通过——`oc-testkit` 27 项（契约 5、Provider 5、Transport 7、UnitOfWork 2、Tool 3、性质 5）+ `oc-core` 白盒性质 5 项（SSE 分块不变性/空流、路径 `..` 逃逸拒绝、token 估算、压缩切点不切断工具对）。
  - 门禁（2026-12-29）：`cargo fmt --all`、`git diff --check`、`cargo clippy --workspace --all-targets --offline -- -D warnings`、`cargo test --workspace --offline --exclude oc-sandbox-native`、`cargo xtask schema --check`、`cargo xtask check`（含 `cargo doc --workspace --no-deps` 与 `oc-testkit` 零文档告警）全部通过。
  - 不变量：配置总数 134、内置工具 47、`PROTOCOL_VERSION = "2026-12-29.2"` 未变；仅将 `harness/tools/mod.rs` 的 `support` 模块改为 `pub(crate)` 以支持白盒路径性质测试（无公开 API 变化，无生产依赖新增）。
  - 已知边界与后续：criterion 性能/并发基准与 SLO 阈值、fuzz（bolero/cargo-fuzz）、MCP 级故障注入、真实 HTTP 集成（wiremock）留待后续；「进程崩溃」以 `ToolFault::FailBefore` 的执行环境错误模拟，不触发真实进程崩溃。
