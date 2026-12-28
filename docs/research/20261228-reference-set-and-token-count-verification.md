# 调研与决策：参考集调整与 OpenCode/OpenClaude 分词核对

- 日期：2026-12-28
- 关联设计：`docs/references/agent-projects.md`、`docs/standards/agent-verified-components.md`、`docs/design/harness/02-主流Agent深度对比.md`、`docs/research/20261228-token-counting-budget.md`
- 关联规则：`AGENTS.md` 第 9、10 节、`docs/rules/reference-research.md`
- 调研结论：
  1. 参考集移出 `goose`，新增 `grok-build`（Apache-2.0）与 `minimax-code`（MIT），本地快照 15 个；候选池把 `rig-core` 提到首位作为架构抽象默认首读对象，但各候选权重不变。
  2. `opencode` 既不使用本地分词器，也不调用官方 `/v1/messages/count_tokens`，只做字符估算。
  3. `openclaude` 两者都用：`js-tiktoken` 用于 Repo Map 预算，Anthropic SDK `beta.messages.countTokens` 用于上下文/工具/MCP/文件读取的精确计数，失败回退字符估算。
  4. 本项目 H3-3 的分层（OpenAI 本地 `tiktoken-rs` + Anthropic 官方 `count_tokens` + estimator 兜底）与上述主流实践一致，无需改代码。

## 1. 问题与约束

- 要解决的问题：
  - 现有参考集中 `goose` 不属于主流 Agent 生态，占用全量调研成本但产出比低。
  - 缺少 Rust 全栈旗舰 Agent 与多端 TS Harness 样本。
  - 需要确认 `opencode`/`openclaude` 的 token 计数实现，验证 H3-3 方案是否存在更优或更省的既有实践。
- 必须遵守的边界：`references/` 只读、不入库；不复制第三方源码；参考集变更必须同步规则、Skill、组件清单与对比文档。
- 不变量：候选池权重公平；每次技术选型仍须网络核对最新版本，不得用历史快照代替当次核对。

## 2. 本地参考 Agent 全量调研

快照日期：2026-12-28（新增两项为当日克隆）。

| 项目 | 提交号 | 相关性 | 证据路径 | 设计模式/算法/数据结构 | 依赖/SDK/测试 | 可借鉴与不适用项 |
|---|---|---|---|---|---|---|
| codex | `c38deaad7415` | 相关 | `codex-rs/core`、`execpolicy`、sandbox crates | 工具编排 + 策略数据化 | Rust | 已有结论不变 |
| opencode | `b12e47f12dbd` | 直接相关（本题） | `packages/core/src/session/context-usage-classify.ts:18-24`；`context-usage.ts:197,260,696` | 字符数 / 4.0（代码与工具 3.5）估算；provider usage 归一 | TS；全仓库无 `tiktoken`/`countTokens` 命中 | 借鉴“估算必须标注为估算”；不采用字符估算做精确预算 |
| openclaude | `02223d95c6c8` | 直接相关（本题） | `src/services/tokenEstimation.ts:131-230,465-520,661-720`；`src/utils/analyzeContext.ts:77-100`；`src/utils/mcpValidation.ts:171`；`src/tools/FileReadTool/FileReadTool.ts:870`；`src/context/repoMap/tokenize.ts:1-15` | Anthropic 官方 `countTokens`（含 Bedrock `CountTokensCommand`、Vertex 端点重写）并 memoize；Repo Map 用 `js-tiktoken cl100k_base`；失败回退字符估算 | `@anthropic-ai/sdk 0.137.0`、`js-tiktoken 1.0.21` | 借鉴三层降级与缓存；不复制 VCR、Haiku fallback |
| deepseek-harness | `e018ed8b99ec` | 低相关 | `packages/llm` | 用量归一 | TS | 不变 |
| rig | `96958b725c2c` | 直接相关（架构） | `rig-agent/src/run`、`rig-core`、`rig-cassette` | 纯状态机 + driver + ticket | Rust | 架构首选参照，权重不变 |
| grok-build（新） | `2bdd1d6a6369` | 直接相关 | `crates/codegen/xai-grok-{agent,sandbox,permission-rules,tools,tools-api,mcp}`、`crates/common/xai-grok-compaction/src/token.rs`、`xai-chat-state`、`ptyctl` | Actor + 事件流；权限/沙箱/egress/工具 API 分 crate；压缩引擎用 `ItemTokenCounter` 端口（grok-build 侧 bytes/4，Grok chat 侧真实 tokenizer） | Rust；无 `tiktoken-rs`；`tokio-retry 0.3`、`rmcp 3.4`、`portable-pty 0.9` | 借鉴“计数策略端口化 + 安全边界分 crate”；不照搬私有 monorepo 耦合 |
| minimax-code（新） | `83d6ef829e74` | 直接相关 | `packages/{harness,agent-runtime,local-runtime,local-runtime-v2,code-sdk,code-sdk-python,code-acp,tui}`、`docs/architecture.md` | 单 runtime 多端；SQLite 工作状态账本；分段压缩；QuickJS/WASM 工具编排 | TS/Node 22+；Vitest/Smoke | 借鉴“单内核多客户端”与缓存友好压缩；不照搬其运行时 |
| pi | `a6f957f279b5` | 相关 | `packages/ai`、`packages/agent` | 最小内核 | TS | 不变 |
| gemini-cli | `65067659da4d` | 低相关 | `packages/core/src/context` | 预算服务 | TS | 不变 |
| aider | `5dc9490bb35f` | 低相关 | `base_coder.py` | LiteLLM 预算 | Python | 不变 |
| cline | `9989d14323e8` | 低相关 | `evals/package.json`（`tiktoken`） | eval 侧 tiktoken | TS | 仅作同族证据 |
| openhands | `d013c64a6b05` | 低相关 | `conversation-metrics` | usage 展示 | Python/TS | 不变 |
| claude-code | `ff48a07d3757` | 低相关 | `mods/types` | 类型/文档 | 文档 | 不变 |
| qwen-code | `b41dd7011df8` | 低相关 | `services/chatCompressionService.ts` | 压缩阈值 | TS | 不变 |
| crush | `815e0190c71d` | 低相关 | `internal/db/stats.sql.go` | usage 聚合 | Go | 不变 |
| goose（移出） | `bdaead165409` | 已移出 | 历史路径 `crates/goose/src/token_counter.rs` | 曾用 `tiktoken-rs` + LRU | Rust | 不再参与全量调研；历史结论须重核 |

## 3. 网络检索记录

| 日期 | 查询词/目的 | 来源 URL/文献 | 版本/提交/年份 | 关键结论 | 用于决策 |
|---|---|---|---|---|---|
| 2026-12-28 | `minimax-code` 仓库与热度 | `https://api.github.com/search/repositories?q=minimax-code` | `MiniMax-AI/minimax-code`，4191 stars（当日 API） | 官方开源 Agentic Harness，含 TUI/CLI/SDK/ACP | 纳入参考集 |
| 2026-12-28 | `grok-build` 仓库与热度 | `https://api.github.com/search/repositories?q=grok-build` | `xai-org/grok-build`，28444 stars（当日 API） | Rust 全栈 coding agent harness + TUI | 纳入参考集 |
| 2026-12-28 | MiniMax Code 技术报告 | `https://arxiv.org/abs/2612.13801` | 2026 | Harness 设计、成本与注意力约束 | 阶段 4 理论来源候选 |
| 2026-12-28 | Anthropic count_tokens 规范 | `https://platform.claude.com/docs/en/api/messages/count_tokens` | 2026 访问 | 官方端点返回 `input_tokens`，不接受空消息 | 佐证 OpenClaude 用法 |
| 2026-12-28 | `tiktoken-rs` 维护状态 | `https://github.com/zurawiki/tiktoken-rs` | HEAD `72a5a80`（2026-09-24），417 stars | Rust 侧 tiktoken 绑定 | 维持现有方案 |
| 2026-12-28 | `js-tiktoken` 来源 | `https://github.com/dqbd/tiktoken` | `1.0.21`（OpenClaude 锁定） | JS 侧同族绑定 | 佐证分层选择 |

## 4. 外部 Agent 框架对比

本决策为参考集治理，不引入新组件；以下为与“token 计数分层”直接相关的外部样本。

| 框架/项目 | 版本/提交 | 架构与机制 | 依赖/组件 | 优势 | 代价/风险 | 对 OpenCreative 的适配性 |
|---|---|---|---|---|---|---|
| AgentScope | `bb5f62f` | `Model.count_tokens` 默认 bytes/4，provider 可覆写 | Python | 统一接口 + provider 扩展点 | 默认估算粗粒度 | 与现方案一致 |
| PydanticAI | `88600e3` | Anthropic 官方 `count_tokens`，默认关闭前置计数 | Python | 精确且可选 | 额外请求开销 | 已采用同策略 |
| OpenAI Agents SDK | `9c8584e` | 截断用近似计数，预算依赖 provider usage | Python | 明确区分近似/精确 | 无精确 tokenizer | 已采用同区分 |
| rig-core | 本地 `96958b7` + 最新核对 | 计数交给 provider，run 只消费 usage | Rust | 与状态机解耦 | 无本地分词器 | 与现架构一致 |

## 5. 理论基础、论文与标准映射

| 论文/标准/报告 | 作者/机构/年份 | 核心结论 | 落地映射 | 不适用边界 |
|---|---|---|---|---|
| MiniMax Code Technical Report（arXiv:2612.13801） | MiniMax，2026 | 上下文工程与缓存友好压缩直接影响成本与质量 | 佐证“压缩需保持前缀稳定、计数需可解释” | 不引入其运行时 |
| Anthropic Messages count_tokens 规范 | Anthropic，2026 | 精确输入 token 由官方端点给出 | `ChatProvider::count_tokens` 的 Anthropic 分支 | 不覆盖非 Anthropic 协议 |
| PagedAttention（arXiv:2309.06180） | Kwon 等，2023 | 请求长度估计是容量规划基础 | 预算取“配置窗口与模型能力窗口”较小值 | 不管理推理显存 |

本次为参考集治理与既有实现核对，不新增算法；理论维度仅用于确认现方案方向。

## 6. 候选开源组件成熟度矩阵

本次不新增依赖，仅核对现用组件。

| 候选 | 版本 | 许可证 | stars/生产采用 | 最近 release/commit | 维护与安全 | 功能覆盖 | 结论 |
|---|---|---|---|---|---|---|---|
| `tiktoken-rs` | `0.12.1` | MIT | 417 stars；tiktoken 家族被 OpenClaude/Cline 采用 | `72a5a80`（2026-09-24） | 稳定 | OpenAI BPE | 维持 |
| `js-tiktoken` | `1.0.21` | MIT | OpenClaude 生产使用 | 随 OpenClaude 锁定 | 稳定 | JS 侧 OpenAI BPE | 仅参考，不引入 |
| Anthropic count_tokens API | 2026 | 服务条款 | OpenClaude/PydanticAI 采用 | 官方维护 | provider 维护 | Anthropic 精确计数 | 维持 |

## 7. 方案对比与推荐

| 方案 | 内容 | 代价/风险 | 结论 |
|---|---|---|---|
| A（推荐） | 移出 goose；新增 grok-build、minimax-code；rig-core 列首位默认精读但权重不变 | 需同步 6 处规则/清单/对比文档；本地残留 `references/goose` 需手工清理 | **采用** |
| B | 保留 goose 并降低其调研优先级 | 仍占用全量调研成本，且非主流样本价值低 | 不采用 |
| C | 只新增不删除 | 参考集膨胀，“逐个覆盖”导致成本线性上升 | 不采用 |

用户已明确要求执行方案 A，故不再重复询问。

## 8. 落地清单与验收

1. `scripts/agent-references.json`：移除 goose，新增 grok-build、minimax-code。
2. `AGENTS.md`、`docs/rules/reference-research.md`、`docs/rules/harness-design-gate.md`、`docs/standards/research.md` 与三份 Skill：同步参考集与候选池顺序（权重不变），三份 Skill SHA256 一致。
3. `docs/references/agent-projects.md`：快照表、变更记录、历史 Goose 证据处置说明。
4. `docs/standards/agent-verified-components.md`：Goose 证据替换为 OpenClaude/Grok Build 等现存参考。
5. `docs/design/harness/02`、`13`、`README`、`06`、`12`、`docs/design/v3/03`：同步对比列与 tiktoken 表述。
6. `docs/research/20261228-token-counting-budget.md`：按本次核对结果修正 OpenCode/OpenClaude 行。
7. 验收：`rg -n "goose" AGENTS.md docs/rules docs/standards` 无命中；三份 Skill 哈希一致；`cargo fmt/clippy/test/xtask` 全绿。
