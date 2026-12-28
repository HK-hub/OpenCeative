# 调研与决策：上下文溢出后的自动压缩恢复

- 日期：2026-12-28
- 关联需求/ADR/RFC/设计：`docs/design/harness/06-上下文压缩与记忆.md`、`docs/design/harness/12-重构路线图与验收门槛.md`、`docs/design/harness/03-AgentLoop与运行时.md`、`docs/design/harness/04-Provider与模型系统.md`
- 关联规则：`AGENTS.md` 第 9、10、15 节、`docs/rules/reference-research.md`、`docs/standards/research.md`
- 调研结论：采用“**单次** Provider `ContextOverflow` 压缩恢复”，由 Driver 通过新增 `CompactionTrigger` 端口判定并调用现有 `CompactionEngine`，保留原始消息、追加压缩记录与事件、计入账单和预算、记录触发原因与遥测；继续用 `harness.auto_compact` 作为自动阈值压缩与溢出恢复的统一开关，不新增外部依赖与配置键，不做无限重试。

## 1. 问题与约束

- 要解决的问题：Provider 返回 `ProviderError::ContextOverflow` 时，当前 Driver 直接失败；需要在不丢失原始历史、不产生无限循环、不绕过预算/成本/事件/遥测的前提下自动压缩并重试一次。
- 约束：
  1. 只改 `oc-core` 现有 Harness 组件，不引入新 crate；复用现有 `CompactionEngine`、`SummaryGenerator`、`CutPointSelector`、`CostRecorder`、`BudgetManager`、`TelemetrySink`。
  2. 沿用已审核设计：压缩触发必须由可替换的 `CompactionTrigger` 端口判定，原因区分 `AutoThreshold | Manual | OverflowRecovery`。
  3. 原始消息永不删除；压缩只追加记录与 `ContextCompacted` 事件，且压缩记录与事件同事务。
  4. 单次恢复，不允许循环；第二次溢出、压缩无进展、压缩失败或取消均必须终止并返回显式错误。
  5. 溢出恢复产生的摘要调用必须计入持久化账单与当前 run 预算，受墙钟预算约束。
  6. 不新增“兼容旧类型/旧字段/旧配置”分支；所有调用方同步改为新契约。
  7. 不修改 `oc-protocol` 公共 DTO，避免不必要的协议版本升级；触发原因写入既有 `Compaction.system_snapshot` 与事件 payload。
- 已有方案与不可违反的不变量：
  - `ProviderError::ContextOverflow` 已存在，且 `Transport` 仅把 HTTP 400/422 中的上下文超限映射到该分类；
  - `DefaultCompactionEngine` 已保证不在工具调用/结果之间切点，历史不可变，记录与事件同事务；
  - `harness.auto_compact`、`harness.context_window_tokens`、`harness.reserve_tokens`、`harness.keep_recent_tokens` 已在配置中心与 `HarnessSettings` 中。

## 2. 本地参考 Agent 全量调研

快照日期：2026-12-28。以下提交号来自 `references/<project>` 本地浅克隆。

| 项目 | 提交号 | 相关性 | 证据路径 | 设计模式/算法/数据结构 | 依赖/SDK/测试 | 可借鉴与不适用项 |
|---|---|---|---|---|---|---|
| aider | `5dc9490bb35f` | 相关（历史摘要） | `references/aider/aider/history.py:27-123` | `ChatSummary.summarize` 先摘要再检查预算，超限时递归 `summarize_real`；失败尝试后续模型 | Python；无统一 Provider 错误分类 | 借鉴“摘要后再校验容量、失败不写脏数据”；其递归摘要无溢出事件/预算/持久化契约，不采用 |
| claude-code | `ff48a07d3757` | 相关（仅文档/类型声明） | `references/claude-code/mods/types/claude-code.d.ts:880-884,17218,17286-17294` | `autoCompactWindow`、`autoCompactThreshold`、`SessionCompactTrigger = manual \| auto \| plugin \| precompute` | 仓库仅类型/文档，无源码；无法验证内部重试次数 | 借鉴触发原因与阈值模型；**无源码证据**，不把类型声明当作溢出恢复实现证据 |
| cline | `9989d14323e8` | 相关（自动压缩产品语义） | `references/cline/docs/features/auto-compact.mdx:7-55` | 接近窗口时生成摘要并替换历史；部分模型退化为规则截断；摘要调用计入成本 | 文档层证据；TypeScript 产品 | 借鉴摘要成本可见、可回滚；不采用“直接替换历史”的无审计语义 |
| codex | `c38deaad7415` | 直接相关 | `references/codex/codex-rs/core/src/compact.rs:137-174,321-416`；`references/codex/codex-rs/core/src/session/turn.rs` | `CompactionTrigger::Auto/Manual`、`CompactionReason`、inline auto compact；摘要请求自身溢出时移除最旧 history item 再试 | Rust；compaction 测试与 token budget 套件 | 借鉴显式触发/原因、摘要自身溢出有界降级；不照搬其复杂 rollout/remote compaction 状态 |
| crush | `815e0190c71d` | 相关（手动压缩/审计） | `references/crush/internal/workspace/workspace.go:196-203`；`references/crush/internal/workspace/client_workspace.go:580-601` | `AgentSummarize`、`Preview`、`Confirm/Discard/Restore` 形成预览-确认-回滚流程 | Go；session/compaction 测试 | 借鉴压缩可审计/可恢复；其手动预览确认不属于 H3-1 自动恢复范围 |
| deepseek-harness | `e018ed8b99ec` | 直接相关 | `references/deepseek-harness/packages/compaction/compaction-basic/src/types.ts:70-71,96,121`；`src/index.ts:231-298`；`tests/compaction-loop-repro.spec.ts:394-513` | `maxOverflowRetries` 默认 `1`；上下文溢出与瞬态重试预算独立；成功响应重置 overflow 计数；并发压缩锁与 admission | TypeScript；真实 loop + compaction 回归测试（含 thrown/failure 两种 overflow） | 借鉴溢出恢复默认单次、与瞬态重试分离、失败可预测；不引入 session 压缩锁（当前会话单活跃 turn 已串行化） |
| gemini-cli | `65067659da4d` | 相关（失败降级） | `references/gemini-cli/packages/core/src/context/chatCompressionService.ts:742-899` | 历史先按预算截断；上次摘要失败后非强制路径不再调用 LLM，只做截断；空摘要返回 `COMPRESSION_FAILED_EMPTY_SUMMARY` | TypeScript；压缩状态测试 | 借鉴摘要失败后禁止重复调用风暴、空摘要显式失败；不采用静默截断替代可审计摘要 |
| goose | `bdaead165409` | 直接相关 | `references/goose/crates/oi-kit-context-management/src/provider.rs:16-98`；`src/summarize.rs:13,145-190`；`references/goose/crates/oi-kit-providers/src/http_status.rs:144-212` | `CompactingProvider` 捕获 `ContextLengthExceeded` 后压缩并重试一次；摘要自身溢出按 `[0,10,20,50,100]` 百分比移除工具响应；成熟供应商错误短语分类 | Rust；summary/removal/Provider HTTP 状态测试 | **直接借鉴**单次捕获并重试、供应商溢出短语分类；不采用包装 Provider 的位置，因为会绕过压缩仓储/事件/预算 |
| openclaude | `02223d95c6c8` | 直接相关 | `references/openclaude/src/query.ts:492-511,1270-1272,1524-1535,2403-2435`；`src/utils/autoCompactTokenPercent.ts` | `hasAttemptedContextOverflowRecovery` 一次性标志；`context_overflow_compact_retry` 状态转换；压缩失败给出明确恢复指引 | TypeScript；query/autocompact 测试 | 借鉴一次性标志、压缩失败显式错误；不采用字符串状态迁移与内联错误文案 |
| opencode | `b12e47f12dbd` | 直接相关 | `references/opencode/packages/core/src/session/compaction.ts:40-67,296-324,514-585` | `Trigger.reason = auto \| overflow \| manual`；`settings.auto` 同时控制自动与 overflow；溢出时按 `SHRINK_STEPS` 首个比例收紧压缩预算 | TypeScript + Effect；session compaction/runner 测试 | **直接借鉴**触发原因枚举、`auto_compact` 同时门控 overflow、溢出后更保守压缩；不采用 Effect 服务模型 |
| openhands | `d013c64a6b05` | 相关（UI/事件语义） | `references/openhands/src/hooks/mutation/use-condense-conversation.ts`；`src/types/agent-server/core/events/condensation-event.ts` | 手动 condense API；`CondensationEvent` 记录被遗忘事件 ID、summary、插入偏移 | TypeScript；API/前端测试 | 借鉴压缩事件记录摘要与被替换边界；其手动 UI 流程属于后续压缩审计界面 |
| pi | `a6f957f279b5` | 直接相关 | `references/pi/packages/coding-agent/docs/compaction.md`；`src/core/agent-session.ts:459-474,1239,3209-3252`；`src/core/compaction/compaction.ts:265-267` | `_overflowRecoveryAttempted` 一次性恢复；`context overflow` 可选择一个 compact-and-retry；`settings.enabled` 门控自动阈值与 overflow；原始记录保留 | TypeScript；compaction/session 测试与文档 | **直接借鉴**单次恢复、开关门控、原始历史保留；不采用“恢复失败仍保留省略编辑”的隐式历史修改 |
| qwen-code | `b41dd7011df8` | 直接相关 | `references/qwen-code/packages/core/src/services/chatCompressionService.ts:127-159,270-385,1289-1329` | 自动压缩最多 1 次、手动 3 次；连续失败熔断；`OverflowRetry` 显式区分 retry/too-large/none；压缩输出预算按窗口动态收敛 | TypeScript；压缩阈值/溢出/熔断测试 | 借鉴自动恢复单次、失败不循环、输出预算与安全余量；不采用多模型/缓存共享压缩策略（后续 Prompt Cache 主题） |
| rig | `96958b725c2c` | 直接相关 | `references/rig/crates/rig-memory/src/compaction.rs:38-65,180-211,384-507` | `CompactionSettings { enabled, reserve_tokens, keep_recent_tokens }`；`should_compact` 阈值；单次 summary 请求、原子 splice、空摘要/工具调用摘要拒绝 | Rust；compaction 单测与存储集成 | 借鉴配置化开关/阈值、单次摘要与结果校验；其 `Conversation` splice 模型与本项目追加式 `Compaction` 仓储不兼容，不直接依赖 |

### 2.1 横向结论

1. **单次恢复是主流共识**：OpenCode、Pi、Goose、OpenClaude、PydanticAI 均只执行一次 overflow 压缩与重发；DeepSeek Harness 默认 `maxOverflowRetries = 1`。多次自动循环会放大成本、延迟与不可预测性。
2. **开关语义一致**：OpenCode、Pi、Rig 都让自动压缩开关同时控制阈值压缩与溢出恢复；手动压缩不受开关影响。本项目沿用 `harness.auto_compact` 即可，无需新增配置键。
3. **触发原因必须可观测**：Codex、OpenCode、Pi、PydanticAI 都区分 `auto/threshold/manual/overflow`；本项目应在 `Compaction.system_snapshot` 与 `ContextCompacted` 事件中记录 `trigger`。
4. **错误分类必须覆盖真实厂商**：Goose 的 `http_status.rs` 已覆盖 Anthropic `prompt is too long`、OpenAI `context_length_exceeded`、`context window` 等短语；本项目现有 4 个短语不足，需要补齐。
5. **压缩必须走既有持久化/预算链路**：参考项目中 Provider 包装器适合单进程库，但本项目要求追加记录、事件同事务、账单与预算硬限制，因此放在 Driver 编排层、复用 `CompactionEngine` 更符合现有架构。

## 3. 网络检索记录

> 说明：2026-12-28 尝试调用 `web_search` 工具时后端返回模型配额/区域错误，无法返回结果；随后改用真实网络访问 GitHub API、GitHub 仓库浅克隆与 arXiv API 获取一手证据。GitHub 公共 API 在完成前 4 个仓库元数据查询后触发共享出口 IP 速率限制，后续元数据不再重复查询，版本以浅克隆提交号和日期为准。

| 日期 | 查询词/目的 | 来源 URL/文献 | 版本/提交/年份 | 关键结论 | 用于决策 |
|---|---|---|---|---|---|
| 2026-12-28 | 外部框架上下文压缩与溢出恢复实现 | `https://github.com/pydantic/pydantic-ai`；`agent_docs/message-history/compaction.md`；`pydantic_ai_slim/pydantic_ai/_agent_graph.py` | 提交 `88600e393758dc71952988532c6c0a8c59f93c0c`（2026-12-28） | `compact_history` 原因含 `manual/model_requested/context_overflow/model_switch/threshold/cache_expiry`；`_StreamAttempt.resend_overflowed` 仅在未计费/未产生输出且未尝试过时压缩重发一次；压缩请求计入 run request limit | 采用单次恢复、原因枚举与“已产生输出/计费后不重试”边界 |
| 2026-12-28 | 外部框架阈值压缩与失败降级 | `https://github.com/agentscope-ai/agentscope`；`src/agentscope/agent/_config.py`；`_agent.py` | 提交 `bb5f62f54bb18f3652023e675eec1ed60989375f`（2026-12-25） | `trigger_ratio <= 0.9`、`reserve_ratio`、结构化摘要；摘要请求溢出时逐步移除最旧上下文再尝试；默认失败可降级截断 | 复用现有阈值与预留配置；不采纳静默截断降级 |
| 2026-12-28 | OpenAI 官方 SDK 压缩机制 | `https://github.com/openai/openai-agents-python`；`src/agents/memory/openai_responses_compaction_session.py`；`model_settings.py` | 提交 `9c8584efba4d7831eff264f18b88fd894dc15f38`（2026-12-27） | 通过 Responses `context_management.compact_threshold` 与 `responses.compact` 做服务端压缩；session 装饰器替换可审计后缀，针对 OpenAI Responses 专有 | 作为未来 provider-native 压缩扩展；不替代跨厂商通用恢复 |
| 2026-12-28 | LangGraph 长历史管理 | `https://github.com/langchain-ai/langgraph`；`libs/prebuilt/langgraph/prebuilt/chat_agent_executor.py:397-419` | 提交 `b792412387b682fae4e5468f39e197d6bafccd52`（2026-12-26） | `pre_model_hook` 可在模型调用前做消息裁剪/摘要并可只改本次输入；框架不内置溢出恢复 | 验证“模型请求前策略钩子”位置；本项目用 `CompactionTrigger` 保持可替换且不依赖图框架 |
| 2026-12-28 | 理论来源核对 | `https://export.arxiv.org/api/query?id_list=2310.08560,2309.02427,2307.03172,2407.01502` | 2023–2024 | 核实 4 篇论文标题、作者与发布时间 | 支撑工作记忆迁移、上下文排序与成本/成功率评测 |
| 2026-12-28 | 外部框架元数据（stars/许可证/活跃度） | GitHub API `repos/agentscope-ai/agentscope`、`langchain-ai/langgraph`、`openai/openai-agents-python`、`pydantic/pydantic-ai` | stars（2026-12-28）：AgentScope 38081、LangGraph 46878、OpenAI Agents SDK 31609、PydanticAI 21975；许可证 Apache-2.0/MIT | 4 个框架均高活跃、高采用；许可证与商业兼容性无阻断 | 支撑候选成熟度矩阵 |

## 4. 外部 Agent 框架对比

| 框架/项目 | 版本/提交 | 架构与机制 | 依赖/组件 | 优势 | 代价/风险 | 对 OpenCreative 的适配性 |
|---|---|---|---|---|---|---|
| PydanticAI | `88600e3`（MIT） | `compact_history` capability hook；请求前阈值/手动/溢出统一入队；`_StreamAttempt` 对 overflow 只重发一次，且 `billed` 或已有输出时拒绝 | Python；capability、模型适配器、usage limits | 边界清晰，考虑输出/计费与请求上限，原因优先级完善 | Python 运行时；能力体系与持久化模型较重；不可直接复用 Rust 组件 | 采用其单次重发与原因模型；不引入其 capability 框架 |
| AgentScope | `bb5f62f`（Apache-2.0） | Agent 内 `trigger_ratio`/`reserve_ratio` 阈值压缩；切割上下文、结构化摘要；摘要自身溢出时移除最旧消息；失败可截断 | Python；Pydantic；token count 由模型实现 | 阈值/预留比例清晰，压缩输入不足时有明确处理 | 失败降级截断会静默删去未摘要内容；与“追加可审计记录”冲突 | 借鉴阈值/预留与失败显式化；不采用隐式截断 |
| OpenAI Agents SDK | `9c8584e`（MIT） | Responses 服务端 `context_management` + `responses.compact`；`OpenAIResponsesCompactionSession` 包裹 Session 并在回合后按决策触发 | Python；OpenAI SDK；SQLite/SQLAlchemy Session | 与 OpenAI 原生压缩深度集成，回滚/快照语义完整 | 绑定 OpenAI Responses；不覆盖 Chat/Anthropic；不是通用溢出恢复 | 保留为后续 provider-native 适配方向；H3-1 仍做跨厂商通用恢复 |
| LangGraph | `b792412`（MIT） | `create_react_agent` 提供 `pre_model_hook`，应用自行裁剪/摘要；可更新 state 或只提供 `llm_input_messages` | Python（另有 JS）；LangChain 生态 | 与图状态机/检查点结合自然，钩子位置成熟 | 不提供压缩记录、预算、溢出恢复策略；这些需应用自建 | 验证请求前策略位置；不引入图运行时 |

## 5. 理论基础、论文与标准映射

| 论文/标准/报告 | 作者/机构/年份 | 核心结论 | 落地映射 | 不适用边界 |
|---|---|---|---|---|
| MemGPT: Towards LLMs as Operating Systems（arXiv:2310.08560） | Packer 等，2023 | 主上下文容量有限，需通过分层存储、分页/迁移与摘要维持长期工作 | 溢出后将较早历史压缩为摘要并保留最近尾部，原始消息仍保存在 SQLite 可重建 | v1 不实现虚拟分页、自动召回或长期记忆检索 |
| Cognitive Architectures for Language Agents（CoALA，arXiv:2309.02427） | Sumers 等，2023 | 区分工作记忆、情景记忆、语义记忆与程序记忆 | `Compaction` 只处理工作记忆投影；原始消息作为情景记录保留；长期记忆保留端口后续实现 | 不把摘要当作语义记忆库，不做 embedding/RAG |
| Lost in the Middle: How Language Models Use Long Contexts（arXiv:2307.03172） | Liu 等，2023 | 长上下文中部信息利用下降，关键指令/证据应避免被埋没 | 投影顺序保持 system → 摘要 → 最近原始尾部；摘要提示要求保留目标、决策、文件、命令、未决项与下一步 | 仅靠压缩不能替代检索排序；该问题主要留待 ContextBudgetPlanner/记忆阶段 |
| AI Agents That Matter（arXiv:2407.01502） | Kapoor 等，2024 | Agent 评测必须同时看成功率、成本与可靠性，不能只优化单一指标 | 记录溢出压缩摘要调用账单、token、遥测，并测试二次溢出/压缩失败/取消，防止无限重试 | 当前只建立契约测试；完整评测集在 H6 EvalRunner 阶段补齐 |

## 6. 候选开源组件成熟度矩阵

> 本次不新增外部依赖。候选矩阵覆盖“可直接复用的现有组件/外部实现/自研边界”。外部框架 stars 为 2026-12-28 GitHub API 元数据；本地参考项目按高星生产 Agent 快照记录。GitHub API 后续触发限流，未对全部项目重复拉取安全公告；由于不引入新依赖，本次不新增供应链面。

| 候选 | 版本 | 许可证 | stars/下载量/生产采用 | 最近 release/commit | 维护与安全 | 功能/协议覆盖 | 测试/文档 | 适配性 | 参考 Agent 采用 | 结论 |
|---|---|---|---|---|---|---|---|---|---|---|
| 本项目 `DefaultCompactionEngine` + 新增 Driver 编排 | `049858b` 基线 + 本次 | 项目许可证 | 内部组件 | 当前开发分支 | 已有仓储/事件/预算/遥测契约 | 已覆盖切点、工具对保护、摘要、持久化 | 已有 compaction/context 测试 | **最高**：直接复用追加记录与单写者事务 | 本项目自有 | **采用** |
| Goose `CompactingProvider` | `bdaead1`（2026-12-24） | Apache-2.0 | Goose 高星生产 Agent；具体 stars 未重复统计 | `bdaead1` | 活跃；摘要失败有移除工具响应降级 | 捕获 `ContextLengthExceeded` 后压缩重试一次 | 有 summarize/removal 测试 | 低：Provider 包装层无法写 `Compaction` 仓储/事件，也无法计预算 | Goose | 借鉴算法；不直接采用 |
| Rig `rig-memory` compaction | `96958b7`（2026-12-23） | MIT | Rig 高星 Rust Agent 框架 | `96958b7` | 活跃；单次摘要、原子 splice | 面向 `Conversation` 存储的 splice，不提供 overflow 重试编排 | 有 compaction 单测 | 低：数据模型/存储抽象不匹配，引入会形成双轨历史 | Rig | 不采用；借鉴配置与结果校验 |
| PydanticAI compaction capability | `88600e3`（2026-12-28） | MIT | 21,975 stars；生产采用增长中 | `88600e3` | 活跃；测试覆盖 overflow/billed/durable | Python runtime 的 capability/hook；跨 provider | 完整文档与测试 | 不可直接用于 Rust；可借鉴策略 | PydanticAI | 不采用；作为设计证据 |
| AgentScope context compression | `bb5f62f`（2026-12-25） | Apache-2.0 | 38,081 stars；生产采用 | `bb5f62f` | 活跃；失败可截断 | Python runtime；阈值/预留/摘要/溢出移除 | 完整测试 | 不可直接用；截断降级不符合审计要求 | AgentScope | 不采用；借鉴阈值与失败语义 |
| OpenAI Agents SDK compaction session | `9c8584e`（2026-12-27） | MIT | 31,609 stars；OpenAI 官方 | `9c8584e` | 活跃 | 仅 OpenAI Responses 服务端压缩 | 完整测试 | 绑定特定厂商，不能覆盖三协议 | OpenAI Agents SDK | 不采用；保留 provider-native 扩展 |
| OpenCode compaction service | `b12e47f`（2026-12-24） | 见仓库（TypeScript 生态） | OpenCode 高星生产 Agent | `b12e47f` | 活跃；背景预计算/收缩预算完善 | TS + Effect；自动/手动/溢出 | 有 session 测试 | 运行时与抽象不匹配 | OpenCode | 不采用；借鉴 reason/auto 门控 |
| 独立新写摘要/切点/触发器库 | — | — | 未发现同时覆盖本项目仓储、预算、审计、三协议的 drop-in Rust 组件 | — | — | — | — | 从零实现会重复 `DefaultCompactionEngine` | 多项目均自建编排 | **拒绝**：已有成熟内部实现与参考算法 |

## 7. 方案对比与推荐

### 7.1 备选方案

1. **方案 A（推荐）：Driver 编排 + `CompactionTrigger` 端口 + 复用 `DefaultCompactionEngine`，单次 overflow 恢复。**
   - Provider 返回 `ContextOverflow` 时，Driver 通过 `CompactionTrigger` 判定是否允许恢复；允许则调用现有压缩引擎（原因 `OverflowRecovery`），持久化摘要并计入账单/预算，重新组装上下文后仅重发一次。
   - 收益：复用既有持久化/切点/工具对/预算/遥测；原因可审计；不依赖厂商；不新增依赖。
   - 代价：需新增少量 Driver 编排与 Trigger 类型；需要补失败/二次溢出/取消测试。
   - 风险：若溢出判断短语不全，会退化为显式失败；通过补齐 Goose 已验证短语与测试缓解。
2. **方案 B：Goose 风格 Provider 装饰器 `CompactingProvider`。**
   - 收益：接入点集中，任何 Provider 调用自动恢复。
   - 代价：无法感知会话/仓储，不能写 `Compaction` 与 `ContextCompacted`，也不能可靠计入 run 预算；会形成与 Driver 自动压缩两套路径。
   - 结论：不采纳。
3. **方案 C：依赖 Provider 原生压缩（OpenAI Responses compact / Anthropic native compaction）。**
   - 收益：厂商侧实现精细。
   - 代价：三协议覆盖不一致，无法作为通用兜底；当前 Provider 适配器尚未暴露原生压缩。
   - 结论：保留为后续扩展，不作为 H3-1 通用方案。
4. **方案 D：多次循环压缩直到成功或达到重试上限。**
   - 收益：理论上可处理摘要后仍溢出的极端情况。
   - 代价：成本/延迟不可控，参考主流实现均收敛到一次自动重试；配置错误时可能形成昂贵循环。
   - 结论：不采纳；第二次溢出直接显式失败，由用户手动 `/compact` 或调整预算。

### 7.2 推荐方案

- 推荐：**方案 A**。
- 理由：与已审核设计 `CompactionTrigger (AutoThreshold | Manual | OverflowRecovery)` 完全对齐；复用成熟组件；满足持久化、预算、账单、遥测与安全不变量；不增加依赖与协议变更。
- 默认选择/配置：不新增配置键；`harness.auto_compact` 同时门控自动阈值压缩与溢出恢复，手动 `session.compact` 始终可用；单次恢复为安全不变量，不配置为可循环次数。
- 放弃其他方案的原因：B 绕过审计与预算；C 厂商绑定；D 成本/延迟风险高且与主流实现相悖。
- 自研边界：只实现领域编排（`CompactionTrigger` 默认策略、Driver 恢复状态流、错误分类补齐），不重写摘要、切点、token 估算、重试、预算或遥测组件。

## 8. 用户确认

- 确认方式：当前 Default 模式未提供 `ask-user-question` 工具；`web_search` 工具亦因后端配额/区域错误不可用。依据 `AGENTS.md` 第 9.8 节记录无法询问原因，并按推荐方案实施；用户已明确要求“按后续任务一个一个实施，实施一个我验收一个”，且 `docs/design/harness/06-上下文压缩与记忆.md` 已审核包含触发原因与溢出恢复目标。
- 确认结果：按推荐方案 A 实施 H3-1，完成后交用户验收；验收通过前不进入下一项。
- 关联 ADR/RFC：不修改公共协议、依赖方向、持久化不变量或安全模型，无需新 ADR/RFC。

## 9. 实现边界、风险与不采纳项

- 目标/非目标：
  - 目标：`CompactionTrigger` 端口与默认/禁用实现；`CompactionReason` 写入请求与压缩快照/事件；Driver 单次 `ContextOverflow` 恢复；摘要调用成本/预算/墙钟约束；补齐厂商溢出短语分类；重复压缩从上次保留边界继续；失败/取消/二次溢出测试。
  - 非目标：Prompt Cache、精确厂商 tokenizer、Memory/RAG、provider-native 压缩、压缩评测集与自动多次恢复。
- 端口/适配器与模块边界：
  - `harness/compaction/trigger.rs`：`CompactionReason`、`CompactionSignal`、`CompactionTrigger`、`ThresholdCompactionTrigger`、`DisabledCompactionTrigger`、组合根工厂。
  - `harness/compaction/types.rs`：`CompactionRequest` 增加 `reason`。
  - `harness/driver/context_step.rs`：上下文加载、触发判断、压缩执行、成本/预算记录、溢出恢复组装；Driver 不直接实现摘要或切点算法。
  - `harness/compaction/engine.rs`：快照写入 `trigger`；存在上次压缩记录时只把 `first_kept_message_id` 之后的新增消息送入摘要，避免重复摘要旧前缀。
  - `infrastructure/persistence/repositories/compaction.rs`：`ContextCompacted` payload 写入 `trigger`（从快照读取）。
  - `harness/provider/transport.rs`：按 Goose 已验证短语补全 `400/422` 溢出分类。
- 失败/取消/恢复/并发/安全风险：
  - 单次恢复：`complete` 返回溢出后仅压缩重发一次；第二次溢出、压缩无进展/失败/取消直接终止。
  - 已产生输出或已计费的响应不会进入溢出恢复分支，因为 `ChatProvider::complete` 仅在完整成功后返回 `ChatResponse`，错误路径不落 assistant 消息或工具副作用。
  - 压缩调用走与普通模型调用相同的墙钟剩余时间与预算检查；压缩成功后先持久化账单再更新 run 预算，超限则失败但账本保留。
  - 会话单活跃 turn 已由 `TurnRegistry` 保证，不新增压缩锁。
  - 错误信息不包含密钥或完整请求体。
- 不采纳方案与原因：见 7.1。

## 10. 验收与回归计划

- 验收标准：
  1. 首次请求返回 `ContextOverflow`、摘要成功、重发成功：turn 完成；Provider 共收到 3 次请求（溢出请求、摘要请求、重试请求）；投影包含摘要且不再包含被压缩旧消息。
  2. 压缩记录 `system_snapshot["trigger"] == "overflow_recovery"`；`ContextCompacted` 事件包含同一 `trigger`；持久化账单包含压缩与重试两次调用，run 快照预算用量与账本一致。
  3. 第二次 `ContextOverflow` 直接失败，不发生第二次压缩；`auto_compact=false` 时不恢复、不压缩；压缩返回无进展时保留原始 `provider_context_overflow` 错误；摘要失败返回 `compaction_error` 且不写压缩记录。
  4. `CompactionTrigger` 按阈值/溢出/禁用策略返回正确原因；`session.compact` 记录 `manual`；自动阈值压缩记录 `auto_threshold`；已有压缩记录后再次压缩的摘要输入不包含已压缩旧前缀。
  5. 厂商错误分类覆盖 Anthropic `prompt is too long`、OpenAI `context_length_exceeded`/`maximum context length`，且普通 400 不误判。
  6. 摘要调用受 run 剩余墙钟预算约束（超时返回 `wall_time_budget_exhausted`），用户取消映射为 `cancelled`；全部测试通过仓库全量门禁。
- 测试层级与失败路径：
  - `crates/oc-core/src/testing/compaction_trigger.rs`：Trigger 策略白盒测试；
  - `crates/oc-core/src/testing/provider_transport.rs`：溢出短语分类测试；
  - `crates/oc-core/tests/compaction.rs`：压缩引擎 `reason` 元数据测试；
  - `crates/oc-core/tests/context_overflow_recovery.rs`：Driver/RPC 级恢复、二次溢出、开关关闭、无进展与摘要失败测试；
  - `crates/oc-core/tests/context_overflow_abort.rs`：摘要墙钟超时与用户取消测试；
  - 既有 `harness_rpc.rs`、`provider_cost.rs`、`budget_runtime.rs` 回归。
- 可观测指标与回滚方案：
  - 指标：`compaction.auto`、`compaction.overflow`、`model.latency_ms`、现有 token/cost 指标；
  - 回滚：仅涉及 `oc-core` 内部端口与编排，回退提交即可恢复；数据格式仍为现有 `Compaction` 结构，`trigger` 位于既有权变 JSON 快照与事件 payload 中，无需数据库迁移。
