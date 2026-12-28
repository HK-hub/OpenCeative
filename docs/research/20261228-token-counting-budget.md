# 调研与决策：精确 Token 计数与 Context Budget Planner

- 日期：2026-12-28
- 关联需求/ADR/RFC/设计：`docs/design/harness/04-Provider与模型系统.md`、`docs/design/harness/06-上下文压缩与记忆.md`、`docs/design/harness/14-配置中心与执行环境.md`
- 关联规则：`AGENTS.md` 第 9、10、15 节、`docs/rules/reference-research.md`
- 调研结论：新增 `ContextBudgetPlanner` 端口，按模型能力、配置窗口、输出预留计算压缩阈值；新增 `ChatProvider::count_tokens` 能力，OpenAI 复用已有 `tiktoken-rs`，Anthropic 复用官方 `/v1/messages/count_tokens` API，通用层只做请求组装、结果归一化与 fallback，不实现 BPE/分词器。精确计数作为数据库配置开关启用，默认关闭以避免额外网络开销。

## 1. 问题与约束

- 要解决的问题：
  1. 当前 `TokenEstimator` 固定 `o200k_base`，对 OpenAI 可用，但不能冒充所有厂商的精确 tokenizer；
  2. Anthropic 有官方 token counting API，应优先调用官方 API，而不是在 Rust 中复刻分词算法；
  3. `context_window_tokens`、`reserve_tokens`、模型目录 `ModelCapabilities` 与 compaction 阈值缺少统一 Planner；
  4. 精确计数可能带来额外延迟/请求，必须可关闭、可回退、可观测。
- 约束：
  - 不新增 tokenizer/BPE 实现，不复制第三方源码；
  - OpenAI 继续复用 workspace 已有 `tiktoken-rs 0.12.1`；
  - Anthropic 通过 `HttpTransport` 调用官方 count_tokens，不引入未验证 SDK；
  - count API 失败不得伪造精确值；回退到 estimator 并显式记录；
  - 精确计数开关进入数据库配置中心，默认关闭；
  - Planner 必须可替换，所有阈值不得散落在 Driver。

## 2. 本地参考 Agent 全量调研

快照日期：2026-12-28。提交号来自 `references/<project>`。

| 项目 | 提交号 | 相关性 | 证据路径 | 设计模式/算法/数据结构 | 依赖/SDK/测试 | 可借鉴与不适用项 |
|---|---|---|---|---|---|---|
| aider | `5dc9490bb35f` | 低相关 | `aider/history.py`、`base_coder.py` | 以消息文本与模型价格做预算，未见精确厂商计数适配层 | Python/LiteLLM | 借鉴预算前置检查；不采用其近似计费实现 |
| claude-code | `ff48a07d3757` | 相关（类型/文档） | `mods/types/claude-code.d.ts` context/token 类型 | 上下文分类、autoCompactWindow、cache buffer 语义 | 仅文档/类型 | 借鉴窗口/预留分层；无源码，不能作为精确计数实现证据 |
| cline | `9989d14323e8` | 低相关 | `docs/features/auto-compact.mdx` | 接近上下文上限时摘要；模型能力影响策略 | TypeScript | 借鉴阈值触发；不采用其估算细节 |
| codex | `c38deaad7415` | 直接相关 | `codex-rs/utils/string/src/truncate.rs:94`；`protocol/src/protocol.rs:3961` | `approx_token_count` 用于输出截断；预算注释明确是 heuristic，不冒充精确 tokenizer | Rust；工具输出限额测试 | 借鉴“估算必须标注不是精确值”；精确模型计数另走 provider/count API |
| crush | `815e0190c71d` | 低相关 | `internal/db/stats.sql.go`、provider usage 查询 | 账单/usage 聚合，未见精确 token 计数抽象 | Go | 排除核心实现 |
| deepseek-harness | `e018ed8b99ec` | 相关 | `packages/llm`、`packages/boot` | 用量投影与 provider 归一，未见独立本地 tokenizer 适配层 | TypeScript | 借鉴用量字段归一；不采用事件投影 |
| gemini-cli | `65067659da4d` | 相关 | `packages/core/src/context` | 有 token 预算与压缩服务，具体 count 由 Gemini 客户端/usage 提供 | TypeScript | 借鉴上下文预算分离；不复制其云端实现 |
| openclaude | `02223d95c6c8` | 直接相关 | `src/services/tokenEstimation.ts:131-230,465-520,661-720`；`src/utils/analyzeContext.ts:77-100`；`src/utils/mcpValidation.ts:171`；`src/tools/FileReadTool/FileReadTool.ts:870`；`src/context/repoMap/tokenize.ts:1-15` | Anthropic SDK `beta.messages.countTokens`（`/v1/messages/count_tokens`）/ Bedrock `CountTokensCommand` 精确计数，失败回退 `js-tiktoken` 与字符估算；Repo Map 预算用 `js-tiktoken cl100k_base`；`count_tokens` 被缓存并以 memoize 降低调用次数 | TypeScript；`@anthropic-ai/sdk`、`js-tiktoken`；tokenEstimation/analyzeContext/toolSearch 测试 | **主要复用来源**：官方 count_tokens + 失败回退分层、精确计数 memoize；不复制其 VCR 与 Haiku fallback |
| opencode | `b12e47f12dbd` | 相关（无官方计数） | `packages/core/src/session/context-usage-classify.ts:18-24`；`context-usage.ts:197,260,696` | 按字符数 / 4.0（代码/工具 3.5）估算，未调用厂商 count_tokens，也未使用本地 BPE tokenizer | TypeScript/Effect | 借鉴“估算必须显式标注为估算”；不采用字符估算作为精确预算 |
| minimax-code | `83d6ef829e74` | 相关 | `packages/local-runtime*`、`packages/harness` | 上下文预算与压缩以 provider usage/字符预算为主，未见独立本地 BPE 计数适配层 | TypeScript；SQLite 工作状态 | 借鉴缓存友好压缩；不照搬其运行时 |
| grok-build | `2bdd1d6a6369` | 直接相关 | `crates/common/xai-grok-compaction/src/token.rs:1-25`；`crates/codegen/xai-grok-telemetry/src/session/session_metrics.rs` | 压缩引擎定义 `ItemTokenCounter` 端口，明确“引擎不内建计数策略”：grok-build 侧 `bytes / 4` 估算，Grok chat 侧接真实 `TextTokenizer`/`ImageTokenizer` | Rust；无 `tiktoken-rs` 依赖 | **印证本项目 `TokenEstimator` 端口设计**：计数策略注入而非写死；不引入其私有 tokenizer |
| openhands | `d013c64a6b05` | 低相关 | `conversation-metrics` | UI 指标展示 usage，不做 tokenizer | TypeScript | 排除核心实现 |
| pi | `a6f957f279b5` | 直接相关 | `packages/ai/src/providers/compat-schema.ts`、token/usage tests | provider 兼容 profile 控制 tokenizer/cache 行为；usage 来自 provider | TypeScript | 借鉴能力开关；不复制 provider 矩阵 |
| qwen-code | `b41dd7011df8` | 相关 | `services/chatCompressionService.ts`、`provider-usage.ts` | 压缩阈值、输出预算、usage 归一；provider usage 为计数来源 | TypeScript | 借鉴动态输出预算；不采用其旧 transcript 兼容层 |
| rig | `96958b725c2c` | 相关 | `test-support/rig-test-support/src/cache_longrun.rs`、provider usage | 记录 token/cost/cache，强调 provider 报告 usage | Rust test-support | 借鉴 usage 断言；不把 test-support 当生产 tokenizer |

### 2.1 横向结论

1. **不要用通用层复刻所有厂商 tokenizer**：AgentScope/PydanticAI 都把精确计数放到 model/provider 实现；Codex 明确标注 heuristic。
2. **OpenAI 可本地精确化**：`tiktoken-rs` 是 Rust 侧成熟 tiktoken 绑定（OpenClaude 在 JS 侧使用同族 `js-tiktoken`）；本项目已采用该 crate，应继续复用，不新建 BPE。
3. **Anthropic 应使用官方 API**：PydanticAI 的 `AnthropicModel.count_tokens` 调用 `client.beta.messages.count_tokens`，并明确 API 端点；本地复刻会随模型 tokenizer 演进漂移。
4. **精确计数是可选成本**：PydanticAI `count_tokens_before_request` 默认关闭，注释明确会带来额外 overhead；本项目采用同样默认。
5. **预算计划必须集中**：窗口取模型能力与用户配置的较小值，预留输出/摘要空间，只输出一个可替换 `ContextBudgetPlan` 供 Trigger/Driver 消费。

## 3. 网络检索记录

| 日期 | 查询词/目的 | 来源 URL/文献 | 版本/提交/年份 | 关键结论 | 用于决策 |
|---|---|---|---|---|---|
| 2026-12-28 | AgentScope 模型计数接口 | `https://github.com/agentscope-ai/agentscope`；`src/agentscope/model/_base.py:813-837`；`_anthropic/_model.py:781-813` | `bb5f62f54bb18f3652023e675eec1ed60989375f`（2026-12-25） | `Model.count_tokens` 默认 bytes/4，明确允许子类使用底层 API tokenizer；provider adapter 负责 usage/cache 归一 | 采用 Provider 委派精确计数，通用 estimator 仅 fallback |
| 2026-12-28 | PydanticAI 精确计数 | `https://github.com/pydantic/pydantic-ai`；`pydantic_ai_slim/pydantic_ai/models/anthropic/__init__.py:1504-1520,2239-2256,2755-2814`；`usage.py:615-624` | `88600e393758dc71952988532c6c0a8c59f93c0c`（2026-12-28） | Anthropic 精确计数调用 `messages.count_tokens` 官方 API；sentinel tools 需按端点能力裁剪；`count_tokens_before_request` 默认 false，明确额外 overhead | 设计可选精确计数开关与 Anthropic 官方端点 |
| 2026-12-28 | OpenAI Agents SDK token 行为 | `https://github.com/openai/openai-agents-python`；`src/agents/sandbox/util/token_truncation.py:209-229` | `9c8584efba4d7831eff264f18b88fd894dc15f38`（2026-12-27） | 工具输出截断使用 `approx_token_count`，不是精确模型 tokenizer；精确预算依赖 provider usage | 通用估算与精确计数分层，不把近似值伪装成精确值 |
| 2026-12-28 | `tiktoken-rs` 维护与生产采用 | `https://github.com/zurawiki/tiktoken-rs` | HEAD `72a5a800651a1cea1ad609292446ba02c80e3bcd`；417 stars（2026-12-28 API） | Rust 侧成熟 tiktoken 绑定；与 OpenClaude 使用的 `js-tiktoken` 同属 tiktoken 家族 | 继续复用 workspace 现有 `tiktoken-rs 0.12.1` |
| 2026-12-28 | OpenClaude 计数实现核对（本地源码） | `references/openclaude/src/services/tokenEstimation.ts`；`src/context/repoMap/tokenize.ts` | `02223d95c6c8`（2026-12 快照） | 上下文/工具/MCP 校验走 Anthropic 官方 `countTokens`；Repo Map 预算走 `js-tiktoken`；失败回退字符估算 | 佐证“官方 API 精确 + 本地 tiktoken 预算”分层 |
| 2026-12-28 | OpenCode 计数实现核对（本地源码） | `references/opencode/packages/core/src/session/context-usage-classify.ts`；`context-usage.ts` | `b12e47f12dbd`（2026-12 快照） | 只做字符/4.0 估算（代码 3.5），无官方 count_tokens、无本地 BPE | 排除“OpenCode 已用本地分词器/官方 API”的误判 |
| 2026-12-28 | Hugging Face `tokenizers` 候选 | `https://github.com/huggingface/tokenizers` | HEAD `b54f6462d17b09c387754d32fd86f51db597224e`；11,452 stars（2026-12-28 API） | 通用 HF tokenizer 引擎成熟，但需要模型 tokenizer 文件与映射，无法自动覆盖 OpenAI/Anthropic 私有 tokenizer | 仅作为其他模型未来候选，不引入当前依赖图 |
| 2026-12-28 | Anthropic count_tokens 规范 | `https://platform.claude.com/docs/en/api/messages/count_tokens`；PydanticAI 源码注释 | 2026-12-28 访问 | 页面为动态/区域访问，未返回可核对正文；PydanticAI 明确引用该规范并实现 `client.beta.messages.count_tokens` | 采用官方 API，不写 Anthropic tokenizer |

## 4. 外部 Agent 框架对比

| 框架/项目 | 版本/提交 | 架构与机制 | 依赖/组件 | 优势 | 代价/风险 | 对 OpenCreative 的适配性 |
|---|---|---|---|---|---|---|
| AgentScope | `bb5f62f`（Apache-2.0） | `Model.count_tokens` 异步接口，默认 bytes/4，provider 可覆盖；usage/cache 由 adapter 归一 | Python；厂商 SDK | 统一接口 + provider 扩展点清晰 | Python 运行时；默认估算是粗粒度 | 采用“Provider 委派精确计数 + 通用 fallback” |
| PydanticAI | `88600e3`（MIT） | `Model.count_tokens` 可由模型实现；Anthropic 调官方 count_tokens；启用前置计数有额外开销 | Python；Anthropic SDK | 同厂商 API 精确、默认关闭 overhead | Python 运行时，不能直接复用 | 采用可选精确计数配置与官方 API 方案 |
| OpenAI Agents SDK | `9c8584e`（MIT） | 工具输出使用 approximate count；usage 来自响应 | Python；OpenAI SDK | 区分近似截断与 provider usage | 无通用精确 tokenizer | 采用近似/精确分层，不把 estimator 冒充实测 |
| OpenClaude（本地） | `02223d9`（MIT） | 官方 `countTokens` 精确计数 + `js-tiktoken` Repo Map 预算 + 字符估算兜底 | TypeScript；`@anthropic-ai/sdk`、`js-tiktoken` | 精确与估算分层清晰，失败可降级 | 仅覆盖 Anthropic/Bedrock/Vertex 官方端点 | **借鉴** 分层与回退；Rust 侧用 `tiktoken-rs` + 官方 HTTP |
| OpenCode（本地） | `b12e47f1`（MIT） | 字符/4.0 估算 + provider usage | TypeScript | 简单、无额外请求 | 非精确 tokenizer | 仅借鉴“估算需标注” |

## 5. 理论基础、论文与标准映射

| 论文/标准/报告 | 作者/机构/年份 | 核心结论 | 落地映射 | 不适用边界 |
|---|---|---|---|---|
| Prompt Cache: Modular Attention Reuse for Low-Latency Inference（arXiv:2311.04934） | Gim 等，2023 | 缓存前缀 token 与请求预算必须精确感知，才能稳定复用并控制成本 | Planner 将缓存命中后的输入总量纳入预算；精确计数结果用于阈值判断 | 不实现本地 KV cache |
| SGLang: Efficient Execution of Structured Language Model Programs（arXiv:2312.07104） | Zheng 等，2023 | 请求前缀复用依赖稳定的 token/前缀边界 | 精确 token 计数只在策略层使用，不改变投影前缀 | 不实现推理调度 |
| Efficient Memory Management for LLM Serving with PagedAttention（arXiv:2309.06180） | Kwon 等，2023 | 准确估计请求长度是容量规划与共享 cache 的基础 | 用模型能力+provider count API 约束上下文，而非盲信配置 | 不管理推理显存 |

## 6. 候选开源组件成熟度矩阵

| 候选 | 版本 | 许可证 | stars/下载量/生产采用 | 最近 release/commit | 维护与安全 | 功能/协议覆盖 | 测试/文档 | 适配性 | 参考 Agent 采用 | 结论 |
|---|---|---|---|---|---|---|---|---|---|---|
| `tiktoken-rs`（现有） | `0.12.1` | MIT | 417 stars；tiktoken 家族被 OpenClaude（`js-tiktoken`）、Cline（`tiktoken`）采用 | 仓库 HEAD `72a5a80`（2026-09-24） | 稳定；现有依赖 | OpenAI BPE 编码 | 完整 | **最高**，零新增依赖 | OpenClaude / Cline（同族） | **采用** |
| Anthropic count_tokens API | 2026 API | Anthropic 服务条款 | 官方 API；OpenClaude 已生产使用 | 2026-12-28 规范 | provider 维护 | Anthropic 模型精确输入 token | 官方 API | 最高（协议专属） | OpenClaude / PydanticAI / AgentScope | **采用** |
| Hugging Face `tokenizers` | 最新 HEAD | Apache-2.0 | 11,452 stars | `b54f646`（2026-12-27） | 高活跃 | 通用 HF tokenizer，需要模型文件映射 | 完整 | 中：不能自动覆盖私有模型 | 非当前三协议生产路径 | 暂不引入 |
| Go `tiktoken`/JS `js-tiktoken` | 当前生态 | MIT | 多 Agent 使用 | 随生态 | 稳定 | OpenAI 编码 | 完整 | 非 Rust Core | Cline/OpenClaude | 不引入 |
| 自研 BPE/tokenizer | — | — | — | — | — | 不可接受 | — | 低：模型演进/正确性风险 | — | 禁止 |

## 7. 方案对比与推荐

### 7.1 备选方案

1. **方案 A（推荐）：`ContextBudgetPlanner` + `ChatProvider::count_tokens`。**
   - OpenAI 用现有 `tiktoken-rs`；Anthropic 用官方 count_tokens；失败回退 estimator。
   - 收益：复用成熟 crate/API；不写分词器；预算集中；可由配置关闭网络精确计数。
   - 代价：新增一个可配置开关与方法；精确计数可能增加一次 API 延迟。
2. **方案 B：只用现有 `tiktoken-rs` 估算所有模型。**
   - 收益：实现最少。
   - 代价：Anthropic/未来模型不准确，容易把 estimator 当精确值，造成压缩/预算误判。
3. **方案 C：引入 Hugging Face `tokenizers` 并本地加载各厂商 tokenizer 文件。**
   - 收益：离线、可扩展。
   - 代价：需要维护模型文件、许可、哈希和版本映射；OpenAI/Anthropic 私有 tokenizer 不保证可获得，容易漂移。
4. **方案 D：自研 tokenizer。**
   - 拒绝：违反复用与正确性要求。

### 7.2 推荐方案

- 推荐：**方案 A**。
- 默认：`harness.exact_token_counting = false`；关闭时使用 `TiktokenTokenEstimator`，开启时调用 Provider 精确计数，失败回退 estimator 并记录 `token.count.fallback`。
- 自研边界：只做请求 DTO 组装、Provider 错误分类、预算计算和配置；不实现分词算法。

## 8. 用户确认

- 确认方式：当前 Default 模式未提供 `ask-user-question` 工具；用户已明确要求继续后续任务，并强调优先复用官方/主流 tokenizer 依赖。依据 `AGENTS.md` 第 9.8 节记录原因，按方案 A 实施并交验收。
- 关联 ADR/RFC：新增内部端口、配置键与 Provider trait 方法，不改变依赖方向；无持久化表结构变更。

## 9. 实现边界、风险与不采纳项

- 目标：`ContextBudgetPlanner`/`DefaultContextBudgetPlanner`；`TokenCount`/`TokenCountSource`；`ChatProvider::count_tokens`；OpenAI tiktoken adapter；Anthropic 官方 count adapter；配置/回退/遥测/测试。
- 非目标：本地 KV cache、所有厂商 tokenizer 文件管理、计费缓存命中率重算、对非三协议模型精确计数。
- 风险：Anthropic API 不可用或区域限制；回退 estimator 并暴露来源；精确计数开关默认关闭，避免无意增加请求。
- 不采纳：HF `tokenizers` 当前不引入；不复制 OpenClaude/Python 源码；不将估算值标记为 provider-exact。

## 10. 验收与回归计划

- 验收：
  1. Planner 取配置窗口与模型能力窗口较小值，正确计算 reserve/input_limit/remaining/should_compact。
  2. OpenAI Chat/Responses `count_tokens` 使用 `tiktoken-rs`，返回来源 `local_tokenizer`。
  3. Anthropic `count_tokens` 调用 `/v1/messages/count_tokens`，不发送 stream/max_tokens/output_config，解析 `input_tokens`。
  4. 精确计数开启时 Driver 使用精确值；关闭时使用 estimator；Provider 计数失败回退且不改变审批/工具语义。
  5. 配置种子、RuntimeConfig、触发阈值与失败/取消测试通过。
- 测试：`src/testing/token_counting.rs`、`tests/provider_protocols.rs`、`tests/runtime_config.rs`、`tests/context_budget.rs`、`tests/prompt_cache.rs` 回归；`cargo xtask check`。
