# 调研与决策：Harness 错误处理与恢复（s11）

- 日期：2026-12-29
- 关联需求/设计：`learn.shareai.run/zh/s11/`（Error Recovery）、`docs/design/harness/15-错误处理与恢复.md`、`docs/design/harness/03-AgentLoop与运行时.md`、`docs/design/harness/04-Provider与模型系统.md`、`docs/design/harness/06-上下文压缩与记忆.md`、`docs/design/harness/11-可观测性评测与测试.md`
- 关联规则：`AGENTS.md` 第 2、3、6、9、10、15 节；`.agents/skills/technical-selection-research/SKILL.md`
- 状态：**已完成并经用户验收（2026-12-29）**（实施结果见 §11）
- 调研结论（推荐方案 A）：
  1. 保留 Provider 层作为 429/瞬态/限流/熔断的唯一线级重试所有者；新增 Harness 恢复层负责结构性恢复：输出截断升级/续写、上下文超限 reactive compact、529 过载 fallback、流中断重试、空响应纠正与工具失败环护栏。
  2. 引入 `FailureClassifier`/`RecoveryPolicy` 端口与 `RecoveryState`，默认分类器归一化 `ProviderErrorKind` 与 `ChatResponse.finish_reason`；默认策略执行“升级 → 续写 → compact → fallback → fail-closed”，所有动作有界、可取消、可观测。
  3. Provider 事实层补齐 `ChatResponse.finish_reason`、`ChatRequest.max_output_tokens`、`ProviderError::{Overloaded,Timeout,StreamAborted}`；529 映射 Overloaded 并携带 RetryingProvider 尝试次数；SSE 传输中断映射 StreamAborted。
  4. 新增 `RecoveryAttempted` 事件与 `recovery.attempted/exhausted` 指标；9 条 `recovery.*` 配置进入配置中心（配置总数 118 → 127）；协议版本提升为 `2026-12-29.1`。
  5. 不新增通用重试/恢复依赖；复用现有 `thiserror`、Tokio、SSE/HTTP 基础设施与 Provider RetryPolicy。不自动重试已部分输出的工具调用，不重放崩溃后的非幂等工具。

## 1. 问题与约束

- 问题：Provider 层已有 Retry-After/限流/熔断/瞬态重试，但 AgentLoop 对 `max_tokens` 截断、529 过载、流中途中止、空响应和重复工具失败没有统一处理；`ChatResponse` 甚至丢弃了 Provider finish reason，导致无法区分正常结束与 `length`。生产环境这些是常态，当前会直接失败或无限重复工具调用。
- 目标：统一分类与恢复状态；输出截断可升级一次并可续写有限次；上下文超限复用已有压缩；529 在 Provider 重试耗尽后按阈值 fallback；流中止可重试；空响应可纠正一次；相同工具参数失败可终止；恢复动作产生事件/指标且不泄漏秘密；阈值可配置、可热加载。
- 非目标：分布式恢复、多写者一致性、无界重试、无条件 fallback、自动重放有副作用工具、UI 错误恢复面板、厂商精确 tokenizer/max output 能力表。
- 不可违反的不变量：
  1. Provider 层是 429/瞬态/限流/熔断的唯一重试所有者，Harness 恢复不得重复同一策略。
  2. 恢复必须有界；不可恢复时保留原始错误或按明确截断语义收尾，不伪装成功。
  3. 已输出部分内容不能安全重放整段；max_tokens 首次升级不得把截断输出写入历史，续写才写入部分输出 + 提示。
  4. 恢复等待必须可取消并受 turn 墙钟约束；恢复状态不跨 turn 持久化；崩溃恢复不自动重放非幂等工具。
  5. 事件/指标/错误只包含稳定 reason/action/model/attempt；prompt、工具参数、凭据与完整错误正文不得进入恢复事件。
  6. 开发期不做内部兼容：`ChatRequest`/`ChatResponse`/`ProviderError`/`RecoveryAction` 等类型破坏性演进，同步更新全部调用方、测试、schema；不保留别名。

## 2. 本地参考 Agent 全量调研

快照日期：2026-12-29。全部 `references/` 项目均检查；`goose` 按用户要求降权，`system-prompts-leaks` 仅作提示词语料。

| 项目 | 提交号 | 相关性 | 证据路径 | 设计模式/算法/数据结构 | 依赖/SDK/测试 | 可借鉴与不适用项 |
|---|---|---|---|---|---|---|
| aider | `5dc9490` | 低 | `aider/exceptions.py`、`aider/tests/help/test_help.py` | `RateLimitError` 用户错误；测试 helper 有有限 backoff；无 Provider 级统一恢复状态 | Python | **不采用**：无运行中恢复子系统 |
| claude-code | `ff48a07` | 高（派生） | `mods/types/claude-code.d.ts`、`CHANGELOG.md`；实际可执行实现见 OpenClaude 镜像 | 13+ transition、withheld streaming error、stop hook blocking、fallback、continuation | TypeScript mods | **借鉴**：max tokens 升级/续写、reactive compact、529 fallback、恢复状态；**不采用**：巨型 query 状态机与环境开关 |
| cline | `9989d14` | 中 | `sdk/packages/core/src/runtime/*`（supervision/restart）、`extensions/config/unified-config-file-watcher.ts` | worker restart backoff、配置失败保留旧状态、运行恢复通知 | TypeScript | **借鉴**：重启退避、last-good、失败可见；不采用 Node 运行时 |
| codex | `c38deaa` | 高 | `codex-rs/core/src/responses_retry.rs`（流错误重试状态）、`core/src/session/turn.rs`（continuation/resampling、历史 predecessor 修正）、`codex-api/src/telemetry.rs`（逐次尝试遥测） | 流错误状态机、HTTP fallback、重试后历史一致性、逐次尝试指标 | Rust；retry/stream 测试 | **采用**：流级重试 + 历史一致性 + 尝试遥测；**不采用**：WebSocket/HTTP 双传输 |
| crush | `815e019` | 中 | `internal/workspace/client_workspace.go`（SSE 250ms/10s 退避）、`internal/config/store.go`（失败保留旧配置） | SSE 重连指数退避、last-good 配置 | Go | **借鉴**：有界退避、last-good；不采用 Go/配置存储 |
| deepseek-harness | `e018ed8b` | 高 | `packages/llm/token-meter/tests/{turn-usage,token-usage-projection}.spec.ts`（retry 归属 usage）、`packages/boot/hmr`（失败收敛） | 重试与 usage 归属、失败事件、配置 HMR | TypeScript | **借鉴**：每次尝试计费归属、失败不拖垮主循环；不采用 Cordis |
| gemini-cli | `6506765` | 高 | `packages/core/src/utils/retry.ts`（429/5xx、Retry-After、网络码、持久 429、fallback handler、jitter） | 重试分类器、最大延迟、fallback、无人值守策略 | TypeScript；retry 单测 | **采用**：错误分类/退避/fallback 思路；**不采用**：交互 fallback 与无限无人值守 |
| goose | `bdaead1` | 按用户要求降权 | `crates/oi-kit-provider-types/src/retry.rs`、`provider_response.rs` | 指数退避 + 抖动、Pricing 可缺失 | Rust | **不采用**为主要参考；仅佐证 Retry-After 截断/未知价格语义 |
| grok-build | `2bdd1d6` | 中 | `crates/codegen/xai-grok-tools/src/implementations/grok_build/scheduler/*`、`common/xai-tool-runtime/src/streaming.rs` | 持久收据/重启对账、流式工具状态 | Rust | **借鉴**：流中断/持久收据、取消隔离；不采用 scheduler actor |
| minimax-code | `83d6ef8` | 中 | `packages/local-runtime-v2/src/service/model-system/common-config-store.ts`（失败保留 last values）、`resolution/model-resolver-byok.ts`（fallback model limits） | last-good 配置、fallback model 元数据 | TypeScript | **借鉴**：失败保留 last-good、模型 limit fallback；不采用 Apollo 远端配置 |
| openclaude | `02223d9` | 直接相关 | `src/services/api/withRetry.ts`（`MAX_529_RETRIES=3`、`withRetry`、Retry-After、OAuth/连接错误、persistent retry）、`src/query.ts`（`max_output_tokens_escalate/recovery`、`reactive_compact_retry`、`withheld` 流错误、fallback）、`src/query/transitions.ts` | 恢复 transition 状态机、升级一次/续写 3 次、529 fallback、流式暂扣错误、恢复计数 | TypeScript/Bun；大量 retry/query 测试 | **直接采用其语义**：截断/压缩/529/流中断/恢复上限；**不采用**：巨型单文件、feature flag/环境变量与 provider 专属逻辑 |
| opencode | `b12e47f1` | 高 | `packages/core/src/session/runner/retry.ts`（`SessionRunnerRetry`）、`step.ts`（Retry/OutputLimit/RecoverFull）、`model-retry.ts`（2s→10s、Retry-After≤15m、timeout 3 次、证书失败不重试） | step outcome、重试策略端口、输出截断独立、部分输出不重试 | TypeScript/Effect；retry/step 测试 | **采用**：action/outcome 分离、部分输出不重试、重试所有权；不采用 Effect |
| openhands | `d013c64` | 低 | `__tests__/api/with-retry.test.ts`、`src/api/*` | 前端 API retry 5xx、max budget per task | TypeScript | **不采用**核心恢复；仅佐证 4xx 不重试/5xx 有界 |
| pi | `a6f957f` | 中 | `packages/coding-agent/src/core/resource-loader.ts`（reload 失败保护）、`packages/durable`（提交后发布/恢复） | durable session、资源 reload、失败保留 | TypeScript | **借鉴**：提交后发布/恢复、重载失败边界；不采用完整 Chord 引擎 |
| qwen-code | `b41dd701` | 中 | `docs/design/hot-reload/settings-change-detection.md`（失败保留旧状态）、`docs/design/hooks-core-disable-and-resilience.md` | 配置/核心能力失败隔离 | TypeScript | **借鉴**：失败保留旧状态、能力禁用隔离；不采用文件 watcher |
| rig | `96958b7` | 低 | `references/rig` 的 provider response/retry 相关实现；库级按请求配置 | 领域 RetryPolicy、按请求配置 | Rust | **不采用**统一恢复层：库不负责 runtime recovery；Provider RetryPolicy 已有本实现 |
| system-prompts-leaks | `b805324` | 低 | 提示词语料（无运行时源码） | — | 文档 | **不采用** |

## 3. 网络检索记录

检索日期：2026-12-29（Asia/Shanghai）。`web_search` 工具仍受上游供应商错误影响；使用直接 HTTP/官方源码与仓库 API 检索并记录 URL。

| 日期 | 查询词/目的 | 来源 URL/文献 | 版本/提交/年份 | 关键结论 | 用于决策 |
|---|---|---|---|---|---|
| 2026-12-29 | s11 Error Recovery 教学需求 | `https://learn.shareai.run/zh/s11/`（HTTP 200，直接抓取正文） | 2026 页面 | 三种核心故障：输出截断（8K→64K、续写≤3）、上下文超限（reactive compact 一次）、429/529（指数退避+抖动；连续 3 次 529 fallback）；演示 `withRetry`/`RecoveryState` | §1/§5；采用其语义但不照抄教学 demo |
| 2026-12-29 | OpenClaude 最新源码与恢复实现 | `https://github.com/shareAI-lab/openclaude`（本地 `02223d9`）；`src/services/api/withRetry.ts`、`src/query.ts`、`src/query/transitions.ts` | `02223d9`（2026-12-23） | 400+ 行 withRetry：429/529/Retry-After/OAuth/连接错误/持久重试；query 有 `max_output_tokens_escalate/recovery`、`reactive_compact_retry`、`withheld` 流错误、fallback；`MAX_529_RETRIES=3` | §2/§5：采用“恢复 transition + 有界计数 + 部分输出不重放” |
| 2026-12-29 | AgentScope 最新错误模型 | `https://github.com/agentscope-ai/agentscope`（临时浅克隆 commit `ea173db`）；`src/agentscope/exception/_model.py` | `ea173db`（2026-12-29） | `ModelGenerationError` 归一化 provider/reason/retryable/fallback_allowed/partial_output；`ContentBlockedError` 有 phase/requires_review，部分输出/审核要求时禁止自动重试/fallback | §4：分类事实归一化、内容阻断 fail-closed |
| 2026-12-29 | PydanticAI 重试/fallback 理论 | `https://github.com/pydantic/pydantic-ai`（临时浅克隆 commit `4a2e9d7`）；`docs/retries.md`、`pydantic_ai_slim/pydantic_ai/models/fallback.py`、`settings.py` | `4a2e9d7`（v2.85 线，2026-12） | 明确九层重试会相乘；建议只选一个重试所有者；`FallbackModel`/`ModelRetry`/`max_tokens`/输出截断异常；fallback 记录失败尝试 | §1/§7：Provider 唯一线级重试、Harness 只做结构恢复 |
| 2026-12-29 | LangGraph 重试策略 | `https://github.com/langchain-ai/langgraph`（临时浅克隆 commit `5069018`）；`libs/langgraph/langgraph/types.py`、`pregel/_retry.py` | `5069018`（main，2026-12-29） | `RetryPolicy(initial_interval/backoff_factor/max_interval/max_attempts/jitter/retry_on)`；节点级重试与错误谓词 | §7：有界指数退避 + 最大间隔 + 可配置谓词 |
| 2026-12-29 | 现有 Provider 重试/限流/熔断基线 | `docs/research/20261225-provider-resilience-cost.md`、`crates/oc-core/src/harness/provider/{retry,resilience}` | 本仓库已验收 H2 | Provider 已有 429/瞬态 Retry-After、governor、atomic-circuit-breaker；重试是领域策略而非通用 crate | §1/§6：不重复实现 Provider 重试；不新增通用重试依赖 |
| 2026-12-29 | 错误恢复候选 crate 对比 | `https://crates.io/api/v1/crates/backoff`、`https://crates.io/api/v1/crates/tokio-retry`（参考本地既有调研与当前依赖树） | 既有调研 `20261225-component-reuse-audit.md` | 通用 backoff/tokio-retry 无法融合 Provider 错误分类、Retry-After、部分流输出与恢复状态；Provider 已有验证策略 | §6：不新增通用重试 crate；自研边界仅领域策略/编排 |

## 4. 外部 Agent 框架对比

候选池（权重相同，逐项记录）：rig-core、AgentScope、LangGraph、AutoGen/Microsoft Agent Framework、Semantic Kernel、OpenAI Agents SDK、PydanticAI、Mastra、CrewAI、LlamaIndex、Haystack。

| 框架/项目 | 版本/提交 | 机制 | 优势 | 代价/风险 | 对 OpenCreative 的适配性 |
|---|---|---|---|---|---|
| rig-core | `v0.47.2`；本地 `96958b7` | 库级 Provider/RetryPolicy、按请求配置；无 Agent 级恢复状态 | Rust 抽象干净 | 不负责 runtime recovery；需要应用层编排 | **排除**统一恢复层；Provider RetryPolicy 已借鉴 |
| AgentScope | `v2.0.13`/`ea173db` | `ModelGenerationError` 归一化 retryable/fallback_allowed/partial_output；内容阻断 phase/review；fallback model 配置 | 归一化事实、部分输出禁重试、fail-closed | Python/SDK；无统一跨工具恢复环 | **采用**错误事实归一化与部分输出约束；不引入框架 |
| LangGraph | `main`/`5069018` | 节点级 `RetryPolicy`（max attempts/backoff/jitter/retry_on） | 有界退避、可配置谓词、节点隔离 | 图运行时；恢复语义粗粒度 | **借鉴**退避字段与边界；不引入 LangGraph |
| AutoGen / Microsoft Agent Framework | `python-1.29.0` | 会话存储/agent 运行配置；未检索到统一错误恢复子系统 | 会话/配置边界清晰 | 本主题无直接成熟恢复层 | **排除**直接借鉴；仅作为会话恢复对照 |
| Semantic Kernel | `python-1.48.0` | Kernel services/plugins 组合；错误处理偏调用层 | 组合清晰 | 无统一 retry/fallback 状态 | **排除**恢复层 |
| OpenAI Agents SDK | `v0.30.0` | SDK-wide 默认/Agent/RunConfig；无内置 529 fallback 文档 | 配置边界清晰 | 无统一恢复编排 | **排除**直接借鉴；采用“run 级配置”边界 |
| PydanticAI | `v2.85.0`/`4a2e9d7` | FallbackModel/ModelRetry/retries/max_tokens/output truncation；文档明确单一重试所有者 | 重试层/预算/失败尝试记录 | Python；durable engine 可选 | **重点借鉴**：唯一重试所有者、fallback、输出截断 |
| Mastra | `@mastra/core@1.91.0` | 构造期 agents/storage/backgroundTasks；运行期 processors/workflow 恢复 | 持久 workflow 思路 | TS；无统一 LLM recovery | **排除** |
| CrewAI | `v1.10.0.1` | Agent/Crew 构造配置 | 多 Agent 编排 | 无恢复子系统证据 | **排除** |
| LlamaIndex | `v0.14.26` | 索引/查询引擎按构建/调用配置 | RAG 生态 | 无统一 Agent 恢复 | **排除** |
| Haystack | `v3.7.0-rc0` | Pipeline 组件构建期连接 | 管道编排 | 无统一 Agent 恢复 | **排除** |

## 5. 理论基础、论文与标准映射

| 论文/标准 | 作者/机构/年份 | 核心结论 | 落地映射 | 不适用边界 |
|---|---|---|---|---|
| ReAct（arXiv:2210.03629） | Yao et al., 2022 | 推理与行动交替，观察/错误反馈进入下一轮 | 工具错误作为 observation 回传模型自纠；重复失败环检测后终止 | 不把恢复当作无限观察循环 |
| Reflexion（arXiv:2303.11366） | Shinn et al., 2023 | 语言反馈可改进后续尝试，但需有界与评估 | 截断续写提示、空响应纠正、失败事件反馈；有界重试 | 不做无上限自我反思 |
| AI Agents That Matter（arXiv:2407.01502） | Kapoor et al., 2024 | 成功率必须与成本/步数一起报告；避免只优化单次成功率 | 恢复动作计 token/成本、`recovery.*` 配置上限、测试覆盖成本/次数 | 不构建独立评测平台 |
| SWE-agent ACI（arXiv:2405.15793） | Yang et al., 2024 | 工具接口与反馈质量决定 Agent 效果 | 工具错误结构化回传、相同指纹失败环、不可信输出边界 | 不引入其容器/ACI 实现 |
| PydanticAI Retries 文档 | PydanticAI 2026 | 多层重试相乘，必须选择唯一重试所有者 | Provider 负责 429/瞬态，Harness 负责结构性恢复 | 不把 SDK 重试与 Harness 重试叠加 |
| LangGraph RetryPolicy | LangGraph 2026 | 重试需最大次数/指数退避/最大间隔/可配置谓词 | `recovery.retry_*` 配置、取消感知等待、失败分类 | 不用图运行时替代 Harness |

## 6. 候选开源组件成熟度矩阵

| 候选 | 版本 | 许可证 | 生产/维护 | 功能覆盖 | 结论 |
|---|---|---|---|---|---|
| 现有 `Provider RetryPolicy`/`RetryingProvider` | 本仓库已验收 | 本项目 | 已验证 429/5xx/Retry-After/确定性抖动/取消 | Provider 线级重试 | **保留**，扩展 Overloaded attempts/StreamAborted 分类 |
| `governor` | 0.10.4（既有） | MIT | 高 star/生产使用 | 限流 | **保留** |
| `atomic-circuit-breaker` | 16.0.0（既有） | MIT | 生产使用 | 熔断/半开 | **保留** |
| `backoff`/`tokio-retry` | 通用 crate | MIT/Apache | 活跃 | 通用退避 | **不新增**：无法融合 Provider 分类/Retry-After/部分流语义，且会与现有策略重复 |
| `thiserror` | 2.0（既有） | MIT/Apache | 高采用 | 错误类型 | **保留** |
| Tokio `select!/sleep` | 1.54（既有） | MIT | 高采用 | 取消感知等待 | **保留** |
| `sse-stream`/`httpdate` | 既有 | 既有 | 既有验收 | SSE/Retry-After | **保留** |

自研边界：仅实现领域分类、恢复策略、turn 状态与编排；不重写退避/限流/熔断/SSE/错误框架。恢复动作不引入新外部依赖。

## 7. 方案对比与推荐

1. **方案 A（推荐）**：Provider 负责线级瞬态重试；Harness 新增分类器/策略/状态，执行结构性恢复（截断升级/续写、compact、fallback、stream retry、空响应、工具环）；事件/指标/配置贯通。已实施。
2. **方案 B**：所有错误上移 AgentLoop，包括 429/5xx。会与 Provider 现有 `governor`/熔断/Retry-After 叠加，重试次数相乘，不采用。
3. **方案 C**：只保留现有 context overflow 单次恢复。无法覆盖 s11 的 max_tokens/529/stream abort/工具环，不采用。

推荐 A：与 PydanticAI “单一重试所有者”、AgentScope 部分输出约束、OpenClaude transition 语义一致；保留已验证 Provider 基础设施，恢复有界可观测。

## 8. 用户确认

- 确认方式：`message_user__request_user_input` 在 Default 模式不可用（已多次记录）；用户明确要求“research 实施最全面的错误处理恢复”，按推荐方案 A 实施。
- 关联 ADR：`docs/adr/0017-error-recovery-subsystem.md`。

## 9. 实现边界、风险与不采纳项

- 目标/非目标：见设计 15；不实现持久化恢复状态/fallback 链/跨进程恢复/工具幂等重放/UI。
- 端口/模块：`harness/recovery/{types,settings,ports,classifier,policy}`；`driver/recovery_step`；Provider 事实扩展；`RecoveryAttempted` 事件。
- 失败/取消/并发：恢复串行、可取消、有界；Provider 与 Harness 重试不共享状态；不跨 await 持 std 锁（恢复无 std 锁）；恢复等待受墙钟预算约束；事件写失败只告警不阻断。
- 安全：事件只写 reason/action/model/attempt；不写 prompt/参数/凭据/完整错误；内容阻断 fail-closed。
- 不采纳：无界 persistent retry、429 双重重试、未完成输出整段重试、自动重放非幂等工具、通用 retry crate 替换已有领域策略。

## 10. 验收与回归计划

- 分类器：ProviderError/finish reason 映射。
- 策略：max output 升级/续写/耗尽；context compact 一次；529 阈值 fallback；stream 重试上限；空响应一次；禁用恢复。
- 状态：升级/续写/压缩/流重试/空响应/工具失败计数；工具成功清除。
- 集成：截断升级不重复写历史；续写写入部分输出+提示；529 切换 model；流中止重试；相同工具参数三次失败终止；9 条配置解析/默认值。
- 回归：既有 Provider 429/Retry-After、限流/熔断、上下文压缩、预算/取消、全量 workspace。
- 门禁：`cargo fmt --all`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`、`cargo xtask schema --check`、`cargo xtask check`。

## 11. 实施结果与门禁

- 依赖：未新增依赖；复用现有 `thiserror`、Tokio、`sse-stream`、`httpdate`、Provider `RetryPolicy`/`governor`/`atomic-circuit-breaker`。
- 代码：
  - Provider 事实层：`ChatResponse.finish_reason`、`ChatRequest.max_output_tokens`；三协议适配器透传/发送；`ProviderError::{Overloaded{retry_after_ms,attempts},Timeout,StreamAborted}`；HTTP 529→Overloaded、408/504→Timeout、SSE 传输错误→StreamAborted；`RetryingProvider` 最终失败回填 attempts。
  - `harness/recovery/{types,settings,ports,classifier,policy}.rs`：`FailureKind`、`RecoveryAction/Reason/Decision`、`RecoveryState`（turn 内升级/续写/压缩/流重试/空响应/工具失败计数）、`RecoverySettings`（9 条配置）、`DefaultFailureClassifier`、`DefaultRecoveryPolicy`（升级→续写→compact→fallback→fail-closed）与确定性退避。
  - `driver/recovery_step.rs` + `model_step.rs`：模型错误/截断恢复循环；首次升级不写截断输出，续写写部分输出+续写提示；reactive compact 复用既有引擎；529 fallback 切换请求 model；流中止可取消等待重试；空响应纠正；不可恢复保留原错误或截断收尾。
  - `tool_step.rs`：同 `tool_name + arguments_digest` 连续失败达到阈值返回 `HarnessError::ToolFailureLoop`，并追加 `RecoveryAttempted`。
  - 协议/事件：`EventKind::RecoveryAttempted`（reason/action/attempt/model，脱敏），`PROTOCOL_VERSION = 2026-12-29.1`，schema 已重生成；`ChatRequest/ChatResponse` 破坏性字段演进，未保留兼容别名。
  - 配置：新增 `seeds/recovery.rs` 9 条（enabled/escalated_max_output_tokens/max_output_continuations/overload_fallback_threshold/fallback_model/tool_failure_threshold/max_stream_retries/retry_base_delay_ms/retry_max_delay_ms），配置总数 118 → 127；`HarnessSettings`/`RuntimeConfig`/baseline 贯通并校验。
- 测试：
  - 白盒 `src/testing/recovery.rs` 7 项：分类、max output 升级/续写/耗尽、overload fallback 阈值、流重试/工具失败计数、延迟上限、禁用恢复、Provider kind；
  - 集成 `tests/error_recovery.rs` 7 项：截断升级不重复写历史、续写保留部分输出与提示、529 fallback 切换 model、流中止重试、相同工具参数三次失败终止、恢复配置默认/覆盖、默认设置合法；
  - 现有全量测试（Provider 429/Retry-After/限流/熔断、压缩、预算、取消、团队/子代理等）无回归。
- 门禁（2026-12-29）：
  - `cargo fmt --all`、`git diff --check`、`cargo clippy --workspace --all-targets --offline -- -D warnings` 通过；
  - `cargo test --workspace --offline --exclude oc-sandbox-native` 通过（lib 120 项，新增 7 项恢复单元测试；新增 7 项集成测试）；
  - `cargo xtask schema --check` 通过（schema 已同步）；
  - `cargo xtask check` 通过（fmt/clippy/全量测试含 `oc-sandbox-native`/doc）。
- 规模/边界：新增生产模块 28–279 行，`driver/recovery_step` 187 行，`tests/error_recovery.rs` 273 行；生产 .rs 均 ≤400 行、测试 ≤500 行；内置工具保持 47；未实现持久化恢复状态/fallback 冷却链/跨进程恢复/工具幂等重放/UI。
