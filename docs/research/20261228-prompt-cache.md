# 调研与决策：Prompt Cache 前缀策略与缓存 Token 统计

- 日期：2026-12-28
- 关联需求/ADR/RFC/设计：`docs/design/harness/04-Provider与模型系统.md`、`docs/design/harness/06-上下文压缩与记忆.md`、`docs/design/harness/14-配置中心与执行环境.md`
- 关联规则：`AGENTS.md` 第 9、10、15 节、`docs/rules/reference-research.md`
- 调研结论：采用可替换 `PromptCacheStrategy` 生成稳定前缀指纹与缓存计划；三协议分别映射为 OpenAI `prompt_cache_key`、Anthropic `cache_control`；统一 `TokenUsage` 的 cache read/write 字段，持久化到 `model_calls`、计入成本估算、遥测与 `runtime.cost`。新增 `harness.prompt_cache_enabled` 单一配置开关，不引入新依赖。

## 1. 问题与约束

- 要解决的问题：
  1. 系统提示与工具声明必须构成稳定前缀，动态摘要/对话内容只能位于其后；
  2. OpenAI Chat/Responses 请求需要稳定 `prompt_cache_key`，Anthropic 需要 `cache_control` 断点；
  3. Provider 返回的 cache read/write token 必须归一化、持久化、计价并暴露给客户端；
  4. 策略、开关与账本统计必须可替换、可配置、可审计。
- 约束：
  - 不引入新 crate；哈希复用 workspace 已有 `ring 0.17.14`；
  - `ChatRequest` 仍为协议无关领域模型，不能泄漏 OpenAI/Anthropic wire 字段；
  - 缓存键不得包含用户 Prompt、工具结果或密钥，只使用模型、系统提示与工具声明的稳定指纹；
  - cache token 必须作为总量 breakdown 处理，禁止重复计入输入 token 预算；
  - 所有 provider usage 映射必须有确定性测试；不访问真实网络。

## 2. 本地参考 Agent 全量调研

快照日期：2026-12-28。提交号为 `references/<project>` 当前浅克隆。

| 项目 | 提交号 | 相关性 | 证据路径 | 设计模式/算法/数据结构 | 依赖/SDK/测试 | 可借鉴与不适用项 |
|---|---|---|---|---|---|---|
| aider | `5dc9490bb35f` | 直接相关 | `references/aider/aider/coders/chat_chunks.py:28-61`；`coders/base_coder.py:426,1336,2004-2086`；`website/docs/usage/caching.md` | `add_cache_control_headers` 在示例/系统/repo/readonly/chat files 上加 `cache_control: ephemeral`；usage 读取 `cache_read_input_tokens`/`cache_creation_input_tokens` 并展示 cached | Python/LiteLLM 多 provider；缓存 token 展示与成本统计 | 借鉴稳定片段断点与 cached token 展示；不采用按消息块手工插入多断点的复杂路径，当前项目以 system+tools 稳定前缀为主 |
| claude-code | `ff48a07d3757` | 相关（类型/文档） | `references/claude-code/mods/types/claude-code.d.ts:9291,9445,9626,9708-9770,22445-22453` | `cache_control` 是内容标记；usage 暴露 `cache_read_input_tokens`/`cache_creation_input_tokens`，含 5m/1h cache_creation breakdown | 仅类型/文档，无源码 | 借鉴 usage 语义与缓存写入分档；**无源码证据**，不作为实现证据 |
| cline | `9989d14323e8` | 相关（跨厂商 usage） | `references/cline/sdk/packages/llms/src/providers/vendors/types.ts:105-144` | 统一注释 Anthropic cache_creation/cache_read、OpenAI `input_tokens_details.cached_tokens`、OpenRouter `prompt_tokens_details.cached_tokens` 等 | TypeScript；provider usage 映射 | 借鉴统一 usage breakdown 分类；不采用其 AI SDK wire DTO 作为 Core 协议 |
| codex | `c38deaad7415` | 直接相关 | `references/codex/sdk/typescript/tests/run.test.ts:92`；`sdk/typescript/tests/responsesProxy.ts:8-16` | Responses usage 读取 `input_tokens_details.cached_tokens` | TypeScript SDK；Responses 测试 | 借鉴 Responses cached token 字段；Codex 主 Rust 侧未发现通用 PromptCacheStrategy，不照搬 |
| crush | `815e0190c71d` | 低相关 | `references/crush/internal/db/stats.sql.go`、provider 统计查询 | 成本/usage 统计，未发现显式 prompt cache 策略 | Go；SQL 聚合 | 仅作为缓存统计持久化对照 |
| deepseek-harness | `e018ed8b99ec` | 直接相关 | `references/deepseek-harness/packages/llm/llm-pi-ai/src/config.ts:325-326`；`src/catalog.ts:140-158,529-544`；`llm-deepseek/src/translate.ts:38`；`tests/stream.spec.ts:17` | 配置 `cacheControlFormat`/`promptCacheKeyMode`；provider 能力门控 `cache_control` 与 `prompt_cache_key`；usage 映射 `cacheReadTokens/cacheWriteTokens` | TypeScript；provider catalog/stream 测试 | **直接借鉴**能力门控、配置模式与 cache usage 字段归一化；不采用多 provider 兼容 profile 数组 |
| gemini-cli | `65067659da4d` | 低相关 | `references/gemini-cli/packages/core/src/context/contextCompressionService.ts` | 文件级 FULL/PARTIAL/SUMMARY/EXCLUDED 压缩，非 provider prefix cache | TypeScript | 排除：不涉及 provider Prompt Cache 或 cache token |
| goose | `bdaead16541` | 直接相关 | `references/goose/crates/oi-kit-providers/src/openai.rs:458-505`；`oi-kit-provider-types/src/formats/anthropic.rs:130-137,590-617,688-720`；`src/cache_semantics.rs:100-176`；`tests/prefix_invariance.rs` | OpenAI 注入 `prompt_cache_key`；Anthropic 在最后一个 tool 与 system block 加 `cache_control`；usage 读 cache read/creation；专门测试 prefix invariance | Rust；provider format/cache semantics/prefix invariance 测试 | **主要复用来源**：三协议缓存请求字段、usage 字段与 prefix 稳定性测试；不照搬其 provider 包装层 |
| openclaude | `02223d95c6c8` | 直接相关 | `references/openclaude/src/utils/tokens.ts:21-22,93-94,446-455`；`utils/test/tokens.test.ts`；`utils/sideQuery.ts:53,250-251` | 统一 `cache_read_input_tokens` / `cache_creation_input_tokens` 为 cacheReadTokens/cacheCreationTokens；supports cache_control content blocks | TypeScript；usage 单测与 sideQuery | 借鉴 cache read/write 命名与总量分解；不采用其 API 兼容层 |
| opencode | `b12e47f12dbd` | 直接相关 | `references/opencode/specs/v2/session.md`；`packages/core/src/session/model-request.ts`；provider 目录 | provider 目录描述 prompt cache/usage；未发现通用 prefix strategy 文档级契约 | TypeScript/Effect | 作为 provider 能力目录参考；不采用其 Effect 服务边界 |
| openhands | `d013c64a6b05` | 相关（UI 统计） | `references/openhands/__tests__/utils/conversation-metrics.test.ts:12,58-68` | 前端 conversation metrics 含 cache_read_tokens | TypeScript | 借鉴 UI 汇总维度；不采用前端状态作为真相源 |
| pi | `a6f957f279b5` | 直接相关 | `references/pi/packages/ai/src/providers/compat-schema.ts:343-470,626`；`tests/cache-retention.test.ts`；`tests/openai-responses-prompt-cache.test.ts`；`tests/anthropic-sse-parsing.test.ts` | `prompt_cache_key` 模式 auto/enabled/disabled；Anthropic `cache_control` 支持 TTL；usage cacheRead/cacheWrite；OpenAI key 限 64 字符 | TypeScript；缓存 retention/SSE 测试 | **直接借鉴**配置模式、64 字符键上限、Anthropic/OpenAI 字段映射与 usage 测试 |
| qwen-code | `b41dd7011df8` | 直接相关 | `references/qwen-code/packages/settings/src/config/settingsSchema.ts:2380-2391`；`packages/qwen/.../legacy-converter.ts:98-115`；`serve/src/support/services/provider-usage.ts:44-49`；`query-diagnostics.ts:112-113` | `cache_control` 5m/1h TTL 与成本说明；OpenAI details.cached_tokens；cache_read_input_tokens 作为 input_tokens 子集 | TypeScript；settings/usage 测试 | 借鉴 TTL 成本边界与“cache read 是 input 子集”的归一化约束；不采用其旧 transcript 兼容层 |
| rig | `96958b725c2c` | 直接相关 | `references/rig/test-support/rig-test-support/src/cache_prefix.rs:1-164`；`cache_longrun.rs:313-355,480-569,1155-1166`；`crates/rig-cassette/tests/...` | prefix cache 是精确前缀匹配；缓存标记字段不参与内容比较；`prompt_cache_key` 必须跨轮稳定；cache cost 分为 uncached/read/write | Rust；prefix/cost/long-run 测试 | **直接借鉴**稳定键、缓存标记剥离比较与 cache cost 三段式；不采用其 test-support 结构 |

### 2.1 横向结论

1. **稳定前缀是缓存命中的根因**：Rig 明确按精确前缀比较；Goose/Pi 把 system 与 tools 作为断点，不能把动态内容插到前面。
2. **OpenAI 用 key，Anthropic 用断点**：OpenAI Chat/Responses 通过 `prompt_cache_key` 改善路由并依赖自动前缀缓存；Anthropic 通过 `cache_control` 显式标记。
3. **cache token 是 breakdown**：Anthropic 的 `cache_read_input_tokens`/`cache_creation_input_tokens` 与 OpenAI `cached_tokens` 必须统一存入 usage，不能只保存一个 input 总数。
4. **成本必须分三档**：uncached input、cache read、cache write 单价不同；缓存写入 5m/1h 的成本也不同。v1 先按模型目录的默认缓存档计价，不实现 TTL 细分。
5. **必须有开关**：Pi/DeepSeek Harness 都允许关闭 `prompt_cache_key`/`cache_control`，兼容不支持或拒绝缓存字段的端点。
6. **AgentScope 校准了计数边界**：其 `Model.count_tokens` 是异步、由具体 provider 适配器实现的接口；cache 字段在各厂商 model adapter 内归一化，说明精确计数应委托厂商/成熟实现，不应在通用层重写 tokenizer。

## 3. 网络检索记录

| 日期 | 查询词/目的 | 来源 URL/文献 | 版本/提交/年份 | 关键结论 | 用于决策 |
|---|---|---|---|---|---|
| 2026-12-28 | Anthropic Prompt Caching 官方行为 | `https://docs.anthropic.com/en/docs/build-with-claude/prompt-caching` | 2026-12-28 访问 | 页面因区域限制返回 App unavailable；改用本地 Goose/Pi/Aider 的一手实现与 Anthropic SDK 类型 | 记录官方文档访问失败，不据此臆造字段 |
| 2026-12-28 | OpenAI Prompt Caching 官方行为 | `https://platform.openai.com/docs/guides/prompt-caching` | 2026-12-28 访问 | 页面为 JS 应用，未返回可检索正文；改用 OpenAI Agents SDK 源码/测试与本地 Goose/Pi 实现 | 使用 `prompt_cache_key`、`input_tokens_details.cached_tokens` 与 `prompt_tokens_details.cached_tokens` 证据 |
| 2026-12-28 | OpenAI 官方 SDK prompt cache key | `https://github.com/openai/openai-agents-python`；`tests/test_prompt_cache_key.py`；`run_internal/prompt_cache_key.py` | 提交 `9c8584efba4d7831eff264f18b88fd894dc15f38`（2026-12-27） | Runner 默认生成稳定 key，支持 run/group/session 边界；跨轮复用；模型能力可禁用 | 采用稳定 key 与 provider 能力门控；不照搬 run/session 语义 |
| 2026-12-28 | PydanticAI cache 抽象 | `https://github.com/pydantic/pydantic-ai`；`pydantic_ai_slim/pydantic_ai/usage.py`；`_cache_health.py`；`models/openai/_caching.py` | 提交 `88600e393758dc71952988532c6c0a8c59f93c0c`（2026-12-28） | `cache_read_tokens`/`cache_write_tokens` 为一等字段；cache health 计算 hit ratio；OpenAI cache breakpoint 与 `prompt_cache_key` 分离 | 采用 cache read/write 字段与 hit ratio 遥测；不引入其 cache health capability |
| 2026-12-28 | AgentScope 缓存 usage 与 token count | `https://github.com/agentscope-ai/agentscope`；`src/agentscope/model/_base.py:813`；`src/agentscope/model/_model_usage.py:15-23`；`_anthropic/_model.py:46-63,781-813`；`_openai_chat/_model.py:423,659`；`_deepseek/_model.py:346,486` | 提交 `bb5f62f54bb18f3652023e675eec1ed60989375f`（2026-12-25） | `Model.count_tokens` 为异步 provider 委派接口；各厂商 adapter 归一 `cached_tokens`、`cache_read_input_tokens`/`cache_creation_input_tokens`、DeepSeek `prompt_cache_hit_tokens`；未发现通用 `cache_control`/`prompt_cache_key` 注入策略 | 作为强制外部对比基线；采用“计数委托厂商/成熟实现”与 usage breakdown，不复制其 Python 运行时 |
| 2026-12-28 | 理论来源核对 | `https://export.arxiv.org/api/query?id_list=2311.04934,2312.07104,2309.06180` | 2023 | 核实 Prompt Cache、SGLang RadixAttention、PagedAttention 标题与作者 | 支撑前缀复用与成本/延迟优化 |

## 4. 外部 Agent 框架对比

| 框架/项目 | 版本/提交 | 架构与机制 | 依赖/组件 | 优势 | 代价/风险 | 对 OpenCreative 的适配性 |
|---|---|---|---|---|---|---|
| PydanticAI | `88600e3`（MIT） | Usage 一等 cache read/write；cache health 计算命中率；OpenAI 支持 prompt cache key/breakpoint；provider profile 决定能力 | Python；model settings/capabilities | usage/成本/缓存健康模型完整 | Python 运行时，无法直接复用 Rust 请求映射 | 采用统一 usage 字段与 hit-ratio 指标；不引入其 capability |
| OpenAI Agents SDK | `9c8584e`（MIT） | Runner 生成稳定 `prompt_cache_key`，按 run/group/session 边界；跨轮复用；模型能力可禁用 | Python；OpenAI Chat/Responses | 稳定 key 生命周期清晰，测试完整 | 绑定 OpenAI；不覆盖 Anthropic cache_control | 采用稳定 key 与能力门控；Anthropic 单独映射 |
| AgentScope | `bb5f62f`（Apache-2.0） | 各厂商 model adapter 归一 cached/cache read/cache write usage；`Model.count_tokens` 异步委派具体模型；未发现通用 prompt cache 前缀策略 | Python；Pydantic；按厂商模型包/测试 | 跨厂商 usage 归一与“计数归模型实现”边界清晰 | Python 运行时；无统一 `cache_control`/`prompt_cache_key` 策略 | 采用 usage breakdown 与 provider 委派计数思想；保留本项目协议无关策略层 |
| Goose（本地参考） | `bdaead1`（Apache-2.0） | OpenAI 注入 key；Anthropic 最后 tool/system block 加 cache_control；prefix invariance 测试 | Rust provider formats | 与 Rust Core 最接近，三协议覆盖完整 | provider 包装层较重 | 作为主要实现参考，策略放在 Core 端口而非 provider 包装 |
| Rig（本地参考） | `96958b7`（MIT） | cache prefix exact match、cache marker 剥离比较、cache read/write 成本三段式 | Rust test-support | 对缓存键与比较不变量验证最严谨 | test-support 非生产 API | 借鉴键稳定性测试与成本拆分 |

## 5. 理论基础、论文与标准映射

| 论文/标准/报告 | 作者/机构/年份 | 核心结论 | 落地映射 | 不适用边界 |
|---|---|---|---|---|
| Prompt Cache: Modular Attention Reuse for Low-Latency Inference（arXiv:2311.04934） | Gim 等，2023 | 复用稳定 prompt 前缀的 attention/KV 状态可降低延迟 | `PromptCacheStrategy` 以 system+tools 稳定前缀生成 key；Anthropic 断点放在工具/系统末尾 | 当前只控制请求前缀，不实现本地 KV cache 或 inference 内核 |
| SGLang: Efficient Execution of Structured Language Model Programs（arXiv:2312.07104） | Zheng 等，2023 | RadixAttention 通过前缀树复用跨请求 KV cache | 用精确前缀指纹而非会话随机键；稳定内容变化才改变 key | 不实现 RadixAttention 服务端调度 |
| Efficient Memory Management for LLM Serving with PagedAttention（arXiv:2309.06180） | Kwon 等，2023 | 细粒度 KV cache 分页与共享可显著提高显存利用率 | 统计 cache read/write 与成本，不把缓存命中视为免费 | 本项目不控制推理服务显存，只消费厂商 usage |

## 6. 候选开源组件成熟度矩阵

> 本次不新增依赖，沿用 workspace 已有的 `ring 0.17.14` 做稳定指纹。候选矩阵用于证明未引入新的通用哈希/缓存 crate。

| 候选 | 版本 | 许可证 | stars/下载量/生产采用 | 最近 release/commit | 维护与安全 | 功能/协议覆盖 | 测试/文档 | 适配性 | 参考 Agent 采用 | 结论 |
|---|---|---|---|---|---|---|---|---|---|---|
| `ring`（现有依赖） | `0.17.14` | ISC/Apache-2.0 组合 | Rust 生态广泛使用，项目已用于随机/TLS 相关依赖 | 当前 lockfile | 长期维护，已有供应链面 | SHA-256 稳定指纹足够 | 官方文档/广泛测试 | **最高**：零新增供应链 | 本项目现有 | **采用** |
| `sha2`（RustCrypto） | 0.10.x | MIT/Apache-2.0 | 高下载量 | 2026 仍维护 | 成熟 | SHA-256 | 完整 | 高，但新增依赖无收益 | 未见参考 Agent 强制使用 | 不引入 |
| `blake3` | 1.x | CC0/Apache-2.0 | 高性能哈希，高采用 | 活跃 | 成熟 | 非 SHA-256 | 完整 | 高，但 key 格式无硬性要求，新增依赖无必要 | 未见 | 不引入 |
| `std::collections::hash_map::DefaultHasher` | std | Rust std | 广泛 | 随工具链 | 稳定 | 非加密、算法不保证跨版本稳定 | std 文档 | 低：缓存键需稳定可复现 | — | 不采用 |
| Provider SDK 原生 key | OpenAI/Anthropic SDK | SDK 许可证 | 官方 | 随 SDK | 高 | 仅对应厂商 | 官方 | 不能跨三协议统一 | PydanticAI/OpenAI Agents SDK | 仅借鉴语义，不作为 Core 依赖 |
| AgentScope provider usage/count_tokens | `bb5f62f` | Apache-2.0 | 38,081 stars；生产采用 | `bb5f62f`（2026-12-25） | 活跃；模型适配器测试完整 | Python provider 委派计数与 cache usage | 文档/测试完整 | 不能直接嵌入 Rust Core | AgentScope | 仅作为架构证据；不自研 Python 运行时适配 |

## 7. 方案对比与推荐

### 7.1 备选方案

1. **方案 A（推荐）：`PromptCacheStrategy` + 前缀指纹 + 三协议映射 + usage 统一/持久化。**
   - 收益：协议无关、可替换、可关闭；OpenAI/Anthropic 都能受益；账本与 UI 可看到 cache read/write；无新增依赖。
   - 代价：新增一个配置键、一个端口和若干 wire 字段；需要更新 schema、成本、测试。
2. **方案 B：只依赖厂商自动缓存，不发送显式策略。**
   - 收益：实现最少。
   - 代价：Anthropic 无显式断点，缓存命中不可控；OpenAI 没有稳定路由 key；无法证明前缀稳定。
3. **方案 C：直接用 session_id 作为缓存键，不计算前缀指纹。**
   - 收益：实现简单，OpenAI Agents SDK 有先例。
   - 代价：session 切换即失去跨会话复用；前缀变化与 key 变化脱节，命中率不可解释；Anthropic 仍需额外断点。
4. **方案 D：引入第三方缓存/哈希 crate 或本地 KV cache。**
   - 收益：潜在性能优化。
   - 代价：新增供应链与推理运行时复杂度；当前只消费厂商缓存，不需要本地 KV 管理。

### 7.2 推荐方案

- 推荐：**方案 A**。
- 理由：与设计中的 `PromptCacheStrategy`、`ContextFragmentProvider`、`TokenEstimator` 边界一致；复用 `ring`，不新增依赖；三协议可分别映射而不泄漏 wire 类型；缓存 token 能进入现有账单/预算/遥测/RPC。
- 默认选择/配置：`harness.prompt_cache_enabled = true`；模型 `supports_prompt_cache=false` 时策略返回 `None`；`prompt_cache_key` 使用 `opencreative:` + SHA-256 前 16 字节 hex（总长 45 字符，低于 OpenAI 64 字符上限），只覆盖模型、系统提示与工具声明。
- 放弃其他方案的原因：B 不可控；C 前缀与 key 脱节；D 超出 H3-2 边界。
- 自研边界：只实现领域策略与 wire 映射，不实现哈希算法、HTTP、SSE、成本累计或持久化 ORM。

## 8. 用户确认

- 确认方式：当前 Default 模式未提供 `ask-user-question` 工具；用户已明确要求“add commit push.然后继续后续任务”，且 `docs/design/harness/06-上下文压缩与记忆.md` 已审核要求 Prompt Cache 前缀策略与 cache 指标。依据 `AGENTS.md` 第 9.8 节记录无法询问原因并按推荐方案实施。
- 确认结果：按方案 A 实施 H3-2，完成后交用户验收；验收通过前不进入 H3-3。
- 关联 ADR/RFC：新增内部 `PromptCacheStrategy`、`TokenUsage` breakdown、`model_calls` 字段与 `runtime.cost` 字段，不改变依赖方向；协议新增字段提升 `PROTOCOL_VERSION`。

## 9. 实现边界、风险与不采纳项

- 目标/非目标：
  - 目标：稳定前缀指纹、三协议缓存字段、cache usage 归一化、持久化账本与 `runtime.cost`、遥测、配置开关、失败/禁用测试。
  - 非目标：本地 KV cache、Anthropic 1h TTL 细粒度配置、OpenAI explicit breakpoint、跨 provider cache 共享策略、Prompt Cache 评测集。
- 端口/适配器：
  - `harness/context/prompt_cache/`：`PromptCacheStrategy`、`PromptCacheRequest`、`PromptCachePlan`、`DefaultPromptCacheStrategy`、`DisabledPromptCacheStrategy`。
  - `ChatRequest.prompt_cache`：协议无关 cache plan，由 Driver 生成。
  - Provider adapters：OpenAI Chat/Responses → `prompt_cache_key`；Anthropic → `cache_control`（last tool + system）。
  - `TokenUsage`：`input_tokens` 为总输入，`cache_read_tokens`/`cache_write_tokens` 为 breakdown；Anthropic 解析时把 raw input + cache 两档归一为总量。
  - `model_calls`：新增 cache_read/write 列；`CostSummary`/`RuntimeCostResult` 与 model DTO 暴露。
- 风险：
  - 端点拒绝未知字段：配置开关可关闭；默认只对声明支持 prompt cache 的模型发送。
  - 缓存 token 语义差异：统一文档明确 `input_tokens` 为 total；成本计算使用 `uncached = input - read - write` 饱和计算。
  - hash 稳定性：使用 SHA-256；不依赖 `DefaultHasher` 或进程随机种子。
  - Anthropic 断点写入：只在 system/tools 末尾加标记，不改变消息正文。
- 不采纳项：不新增第三方哈希/缓存库；不把 `prompt_cache_key` 设为 session_id；不实现 TTL 细分或本地 prefix cache。

## 10. 验收与回归计划

- 验收标准：
  1. 同一模型/系统提示/工具声明生成相同 key，任一变化生成不同 key；关闭开关或无能力时无 plan。
  2. OpenAI Chat/Responses wire 请求含 `prompt_cache_key`；Anthropic wire 请求在最后一个 tool 与 system block 含 `cache_control: {"type":"ephemeral"}`。
  3. 三协议 usage 正确解析 cache read/write；Anthropic `input_tokens` 归一为总输入；Driver 写出 cache 指标。
  4. `model_calls` 持久化 cache read/write，`runtime.cost` 汇总与按模型明细暴露；成本计算区分 uncached/read/write。
  5. 新增配置 `harness.prompt_cache_enabled` 可解析/覆盖/校验；默认 true。
  6. `cargo xtask schema` 生成新 schema，协议版本提升；全量门禁通过。
- 测试层级：
  - `src/testing/prompt_cache.rs`：策略稳定性/开关/能力；
  - `tests/provider_protocols.rs`：三协议 wire 字段与 cache usage；
  - `tests/provider_cost.rs` / `src/testing/provider_resilience.rs`：cache 成本；
  - `tests/billing_persistence.rs` / `tests/budget_runtime.rs`：持久化与 `runtime.cost`；
  - `tests/runtime_config.rs` / `tests/config_center.rs`：新配置种子与解析；
  - `tests/provider_cassette.rs`：新 TokenUsage 往返。
- 观测与回滚：`tokens.cache_read`、`tokens.cache_write`、`tokens.cost_micros`；仅新增字段/配置，回退提交即可恢复，数据库 baseline 重建。
