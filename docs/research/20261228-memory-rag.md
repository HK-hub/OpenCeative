# 调研与决策：Memory/RAG 端口与最小实现

- 日期：2026-12-28
- 关联设计：`docs/design/harness/06-上下文压缩与记忆.md`、`docs/design/harness/01-总体架构与接口目录.md`、`docs/design/harness/14-配置中心与执行环境.md`
- 关联规则：`AGENTS.md` 第 9、10 节、`docs/rules/reference-research.md`、`docs/rules/harness-design-gate.md`
- 调研结论：
  1. v1 采用 **SQLite 记忆表 + 候选过滤 + Rust 侧加权排序**（词面覆盖 × 重要性 × 时间衰减 × 使用频次，pinned 强制注入），复用现有 SeaORM/SQLite，零新增重型依赖。
  2. 端口按已审核设计落地：`MemoryStore`（写/读/删/列举）、`MemoryRetriever`（检索）、`MemoryRanker`（排序算法可替换）、`MemoryDecayPolicy`（时间衰减），并在 `ContextFragmentProvider` 上新增显式 `MemoryFragment`。
  3. 不实现 embedding/向量检索，也不自写分词器；检索词面采用“按非字母数字/CJK 连续段切分 + SQL LIKE 子串匹配”，语义检索留给 `MemoryRetriever` 的后续实现。
  4. 记忆写入必须经过策略端口：显式 `remember` 工具（agent 主动）+ 敏感信息脱敏（`regex` 复用，已在依赖树中）+ 去重（内容哈希）。

## 1. 问题与约束

- 要解决的问题：H3-4 要求 Memory/RAG 端口与最小实现，让跨会话事实真正进入模型上下文，并且可审计、可删除、可重建。
- 必须遵守的边界：
  - 原始历史不可变；记忆是**追加/覆盖的旁路数据**，不修改 `messages`/`compactions`。
  - 记忆注入必须受 token 预算约束，且不能破坏 Prompt Cache 的稳定前缀（动态记忆放在稳定前缀之后）。
  - Harness 组件必须 100% 接口化；默认实现可替换（SQLite / 文件 / 向量库）。
  - 不新增未验证的重型依赖；不复制第三方源码。
  - 禁止自写分词器/协议栈；仅在领域排序与编排层自研。
- 已有方案与不变量：`ContextAssembler` + `ContextFragmentProvider` 已存在，Driver 不做字符串拼接；`ContextBudgetPlanner` 已统一预算；配置必须进配置中心（category/tags/key/type/default/desc/constraints）。

## 2. 本地参考 Agent 全量调研

快照日期：2026-12-28。

| 项目 | 提交号 | 相关性 | 证据路径 | 设计模式/算法/数据结构 | 依赖/SDK/测试 | 可借鉴与不适用项 |
|---|---|---|---|---|---|---|
| codex | `c38deaad7415` | 直接相关 | `codex-rs/ext/memories/src/{backend.rs,extension.rs,prompts.rs,local.rs}`；`codex-rs/state/memory_migrations/0001_memories.sql`；`codex-rs/codex-api/src/endpoint/memories.rs` | `MemoriesBackend` trait（add_ad_hoc_note/list/read/search，带 cursor/max_results/truncated）；`memory_summary.md` 作为 developer instructions 注入并按 token 上限截断；`stage1_outputs` + `jobs` 表做两阶段摘要与后台任务租约 | Rust；`schemars` 生成工具 schema；本地文件后端 + 远程 summarize 端点 | **采用**“读路径注入 + 写路径工具 + 后端 trait”；不采用两阶段后台 job 队列（超出 v1 规模） |
| openclaude | `02223d95c6c8` | 直接相关 | `src/services/SessionMemory/sessionMemory.ts`；`src/utils/memory/types.ts` | 会话记忆 markdown 由 forked subagent 在 post-sampling hook 中周期更新；记忆类型 `User/Project/Local/Managed/AutoMem/TeamMem`；有 `memory-bench` 评测脚本 | TypeScript；`lodash-es` memoize；hook 机制 | **采用**记忆类型分层与“异步摘要不阻塞主循环”的思想；v1 不做后台 fork，避免并发写冲突 |
| gemini-cli | `65067659da4d` | 直接相关 | `docs/cli/auto-memory.md`；`packages/core/src/commands/memory.ts`；`packages/core/src/services/memoryService.ts` | Auto Memory 后台挖掘历史会话 → 候选写入项目 inbox（`.patch`/`SKILL.md`）→ **人工确认**后才生效；锁文件 + 状态文件防止重复扫描；资格门槛（≥10 条用户消息、空闲 3 小时） | TypeScript；diff/patch 工具；锁与状态文件 | **采用**“候选需审核 + 去抖/节流”的治理思想；v1 先做显式 `remember`，自动提炼留待 H6 评测后开启 |
| rig | `96958b725c2c` | 直接相关 | `crates/rig-memory/{README.md,src/session.rs,src/store.rs}`；`corpus/base/src/long_term_memory.rs`；`crates/rig-{lancedb,qdrant,milvus,mongodb,neo4j,postgres,sqlite,s3vectors,surrealdb,helixdb}` | 会话日志追加式存储（`rig-session/4`，长度 CAS 检查后再追加）；长期记忆是 markdown `- fact` 行，id = 作用域字母 + 归一化文本哈希，`[pinned]` 每轮召回，其余按**词重叠**取前 10，注入到 cache point 之后 | Rust；`serde`；`test-utils` 提供 store 契约测试套件 | **采用** pinned + 词面重叠 + 上限 10 的召回骨架，以及“存储契约测试”；不采用 JSONL 全会话日志（我们已有 SQLite 消息表） |
| grok-build | `2bdd1d6a6369` | 直接相关 | `crates/codegen/xai-grok-memory/src/{lib.rs,schema.rs,search.rs,embedding.rs,v2_capture.rs,v2_consolidation.rs}` | 两套隔离管线：legacy markdown 树（`~/.grok/memory/` + 每工作区 hash）与 v2（topics + observation inbox + 生成 `MEMORY.md`）；SQLite `chunks` + `chunks_fts(fts5)` + 可选 `chunks_vec(vec0)`；混合检索后做**时间衰减**（会话 chunk 指数半衰；evergreen 源豁免）、来源权重、访问频次加权、MMR 去冗余 | Rust；`rusqlite` bundled + `sqlite-vec`；`EmbeddingProvider` port（批量/重试/维度） | **采用** 时间衰减 + 来源/使用频次加权 + 兜底降级（无向量则纯词面）；不采用 FTS5/sqlite-vec 依赖（见 §6 风险） |
| minimax-code | `83d6ef829e74` | 直接相关 | `packages/local-runtime-v2/src/service/memory-system/{contracts.ts,config.ts,secret-redactor.ts,adapters/*}`；`src/infra/db/migrations/memory/*` | 记忆系统按 contracts/adapters 分层；capture → consolidation 两段；**写入前密钥脱敏**（`sk-`/`Bearer`/`api_key=` 三类正则 + `[REDACTED]` 标记并对齐截断）；rollout 开关与诊断；执行台账 | TypeScript；SQLite 迁移；Vitest | **采用** 写入脱敏 + 开关/诊断 + 契约分层；不采用其 capture/consolidation 后台流水线 |
| qwen-code | `b41dd7011df8` | 直接相关 | `packages/core/src/memory/*`；`docs/design/2026-05-15-async-memory-recall-design.md`；`docs/design/2026-11-07-managed-user-memory.md` | 异步召回：UserQuery 时发起 preflight 不等待，用 `settledAt` 在两个消费点机会式注入；100ms 预算内未就绪则用确定性快路径，pending 结果留到 ToolResult 注入；托管记忆按 `(tenantId, actorId)` 归属、会话绑定、owner-only 可见 | TypeScript；每会话策略元数据；候选有界 | **采用** 候选有界 + 预算内注入 + 会话级开关；v1 用同步检索（本地 SQLite 延迟可控），异步预取留待后续 |
| cline | `9989d14323e8` | 相关（方法论） | `docs/best-practices/memory-bank.mdx` | Memory Bank 是**约定式 markdown 文件层级**（projectbrief/productContext/activeContext/systemPatterns/techContext/progress），非代码机制 | 文档/规则 | 借鉴“分层记忆文档”的命名与用途；不采用（我们要可检索、可审计的结构化存储） |
| aider | `5dc9490bb35f` | 不相关 | `aider/*.py` 无 memory 模块（仅 repomap） | — | — | 已检查，无对应实现 |
| pi | `a6f957f279b5` | 不相关 | `packages/*` 无长期记忆模块 | — | — | 已检查，无对应实现（仅有压缩与 session 树） |
| openhands | `d013c64a6b05` | 不相关 | `src/**` 中 memory 命中均为进程/存储/性能语义 | — | — | 已检查，无 agent 记忆实现 |
| deepseek-harness | `e018ed8b99ec` | 不相关（核心） | `packages/` 无 memory 能力族；`context` 包仅注入 workspace/instructions/time 等 | — | — | 已检查，记忆外置给宿主；不采用 |
| crush | `815e0190c71d` | 不相关 | `internal/**` memory 命中为 db/session/log 语义 | — | — | 已检查，无 agent 记忆实现 |
| claude-code | `ff48a07d3757` | 低相关 | 仓库以插件/hook 文档与类型为主 | — | — | 无源码可核对，排除实现参考 |

## 3. 网络检索记录

| 日期 | 查询词/目的 | 来源 URL/文献 | 版本/提交/年份 | 关键结论 | 用于决策 |
|---|---|---|---|---|---|
| 2026-12-28 | 外部框架 memory 实现（AgentScope） | `https://github.com/agentscope-ai/agentscope`；`src/agentscope/middleware/_longterm_memory/**` | `77accf02e76f`（2026-12-28 浅克隆 HEAD） | 长期记忆做成 middleware：`agentic_memory` 用工作区 Markdown（frontmatter 带 type/mtime）+ 有界 `MEMORY.md` 索引注入 system prompt + 推理中异步 hint block；另提供 mem0 / reme 适配 | 采用“middleware/片段注入 + 有界索引”的形态 |
| 2026-12-28 | LangGraph 长期记忆 | `https://github.com/langchain-ai/langgraph`；`libs/checkpoint/langgraph/store/base/__init__.py` | `b792412387b6` | `BaseStore`：分层 namespace + key-value + `search`，可选向量检索；`Item` 带 created_at/updated_at | 采用 namespace 化作用域（user/project/session）与 get/put/search 契约 |
| 2026-12-28 | CrewAI 统一记忆 | `https://github.com/crewAIInc/crewAI`；`lib/crewai/src/crewai/memory/{unified_memory.py,types.py}` | `7122963e4f05` | `MemoryRecord` 含 scope 分层路径、categories、importance(0~1)、last_accessed、embedding；检索先**超额取样 ×2** 再做复合打分/去重/过滤 | 采用 importance + last_accessed 参与排序、先取候选再重排 |
| 2026-12-28 | Mastra memory | `https://github.com/mastra-ai/mastra`；`packages/memory/src/index.ts`、`processors/observational-memory/ARCHITECTURE.md` | `4d9a1747204b` | 线程/分支 + working memory + observational memory（observer/reflector 两段模型调用）+ 嵌入缓存 + token 边界 | 借鉴“观测→反思”的分层压缩思路；v1 不实现 |
| 2026-12-28 | LlamaIndex memory blocks | `https://github.com/run-llama/llama_index`；`llama-index-core/llama_index/core/memory/memory_blocks/{fact.py,vector.py}` | `84453fa82764` | `FactExtractionMemoryBlock`（LLM 抽取/压缩事实，`max_facts` 上限）与 `VectorMemoryBlock`（向量库 + top_k + 上下文窗口）作为可组合块 | 采用“记忆形态可组合、各有 token 上限”的设计 |
| 2026-12-28 | mem0 记忆抽取 | `https://github.com/mem0ai/mem0`；`mem0/memory/main.py` | `01e71093f862` | LLM 抽取 + 向量存储 + 历史 + BM25 词形处理 + 实体加权 | 仅作形态参考；不引入（Python 服务化） |
| 2026-12-28 | Letta 记忆 | `https://github.com/letta-ai/letta` | `8816d3a85168` | 浅克隆文件树无 memory 命中（仓库结构以 monorepo 服务为主），本轮无法取到可引用证据 | 记录为“本轮无法核对”，不作为依据 |
| 2026-12-28 | `sqlite-vec` 成熟度 | `https://crates.io/api/v1/crates/sqlite-vec` | 0.1.10-alpha.4；5,274,019 下载；2026-05-18 | 仍是 **alpha** 版本号 | 不作为 v1 默认依赖 |
| 2026-12-28 | `tantivy` 成熟度 | `https://crates.io/api/v1/crates/tantivy` | 0.27.0；26,118,792 下载；2026-10-17 | Rust 全文检索事实标准，但引入独立索引与 schema 管理 | v1 不引入；留作 FTS 升级候选 |
| 2026-12-28 | `fastembed` 成熟度 | `https://crates.io/api/v1/crates/fastembed` | 8.1.2；7,835,006 下载；2026-12-25 | 本地 ONNX embedding，可离线；但需模型下载与数百 MB 依赖 | 作为后续 embedding 候选 |
| 2026-12-28 | `bm25` crate | `https://crates.io/api/v1/crates/bm25` | 2.3.2；10,738,711 下载；2025-09-07 | 纯内存 BM25，需自建索引与持久化 | 不采用（与 SQLite 存储重复） |
| 2026-12-28 | 论文核对（arXiv 元数据） | `https://arxiv.org/abs/2309.02427`、`2310.08560`、`2304.03442`、`2005.11401`、`2502.12110`、`2405.14831`、`2410.10813` | 2020–2025 | 见 §5 | 理论映射 |

未完成项：GitHub REST API 与 crates.io 已触发限流（`rate_limit.remaining=0`），stars 数值本轮无法复核；仓库版本以上述 commit 为准。`jieba-rs` 等中文分词 crate 因限流未能核对元数据，v1 不引入（也不自写分词器）。

## 4. 外部 Agent 框架对比

| 框架/项目 | 版本/提交 | 架构与机制 | 依赖/组件 | 优势 | 代价/风险 | 对 OpenCreative 的适配性 |
|---|---|---|---|---|---|---|
| AgentScope | `77accf0` | 长期记忆 middleware：文件/索引注入 + 异步 hint + mem0/reme 适配 | Python；mem0 可选 | 与上下文组装天然解耦 | Python 运行时；默认文件存储检索弱 | **高**：middleware 即我们的 Fragment/Provider 位置 |
| LangGraph | `b792412` | `BaseStore` 分层 namespace + KV + 可选向量 search | Python | 契约极简、可换后端 | 无排序/衰减语义，需上层补 | **高**：作用域与 get/put/search 直接映射 |
| CrewAI | `7122963` | UnifiedMemory：importance/scope/复合打分 + 超额取样 | Python；lancedb/qdrant | 打分维度完整 | 绑定向量存储 | **中高**：打分维度可借鉴，存储不采用 |
| Mastra | `4d9a174` | 线程/分支 + working memory + observational memory | TypeScript | 记忆层级最完整 | 复杂度高、模型调用多 | **中**：v1 只取分层思想 |
| LlamaIndex | `84453fa` | 可组合 memory blocks（fact/vector/static） | Python | 组合性强、块级 token 上限 | Python；块间共享状态需自管 | **中高**：块级上限映射到我们的 token 预算 |

## 5. 理论基础、论文与标准映射

| 论文/标准/报告 | 作者/机构/年份 | 核心结论 | 落地映射 | 不适用边界 |
|---|---|---|---|---|
| Generative Agents（arXiv:2304.03442） | Park 等，2023 | 记忆检索按 **recency（指数衰减）+ importance + relevance** 三因子加权 | `DefaultMemoryRanker` 的三因子加权与 pinned 强制召回 | 不实现反思循环与记忆流模拟 |
| CoALA（arXiv:2309.02427） | Sumers 等，2023 | 工作/情景/语义/程序记忆分层，动作空间模块化 | `MemoryScope`（User/Project/Session）与 `MemoryKind`（Preference/Fact/Decision/Procedure） | 不做完整认知架构 |
| MemGPT（arXiv:2310.08560） | Packer 等，2023 | 分层存储 + 虚拟上下文管理，满时迁移 | 记忆与上下文压缩分工：记忆负责跨会话事实，压缩负责会话内历史 | 不做自管理页表/中断调度 |
| RAG（arXiv:2005.11401） | Lewis 等，2020 | 检索增强生成需“检索→拼接→生成”显式分离 | `MemoryRetriever` 端口与 Fragment 注入分离 | v1 不做 embedding 训练/向量库 |
| A-MEM（arXiv:2502.12110） | Xu 等，2025 | Agentic memory 需可组织、可链接、可演化 | 记忆条目带 kind/source/importance 元数据，支持后续演化 | 不实现链接图与自动重构 |
| HippoRAG（arXiv:2405.14831） | Gutiérrez 等，2024 | 长时记忆可用图结构提升多跳检索 | 记录为未来图检索方向 | 不引入图数据库 |
| LongMemEval（arXiv:2410.10813） | Wu 等，2024 | 长程记忆须按信息抽取/多会话推理/时间推理等维度评测 | 后续评测集设计依据（H6） | 本轮不实现评测集 |

## 6. 候选开源组件成熟度矩阵

| 候选 | 版本 | 许可证 | stars/下载量/生产采用 | 最近 release/commit | 维护与安全 | 功能/协议覆盖 | 测试/文档 | 适配性 | 参考 Agent 采用 | 结论 |
|---|---|---|---|---|---|---|---|---|---|---|
| 现有 SQLite（SeaORM 2.0.4 / sqlx-sqlite） | 2.0.4 | MIT/Apache-2.0 | 32,992,633 下载（sea-orm） | 2026-09-27 | 稳定 | 结构化存储 + 事务 + 索引 | 完整 | **最高**（零新增依赖） | 全项目已用 | **采用** |
| SQLite FTS5 | SQLite 内置 | Public Domain | 广泛 | 随 SQLite | 需确认构建是否启用 FTS5；CJK 需额外分词 | 关键词/BM25 | 成熟 | 中（构建与 CJK 风险） | Grok Build 使用 | 不采用（v1），留作升级 |
| `sqlite-vec` | 0.1.10-alpha.4 | Apache-2.0/MIT | 5,274,019 下载 | 2026-05-18 | **alpha** 版本号 | 向量 KNN | 一般 | 中 | Grok Build 使用 | 不采用（alpha 风险） |
| `tantivy` | 0.27.0 | MIT | 26,118,792 下载 | 2026-10-17 | 稳定活跃 | 全文检索/BM25 | 完整 | 中（独立索引生命周期） | 无（参考项目未用） | 不采用（v1），留作升级 |
| `fastembed` | 8.1.2 | Apache-2.0/MIT | 7,835,006 下载 | 2026-12-25 | 活跃 | 本地 ONNX embedding | 完整 | 低（模型体积/下载） | 无 | 不采用（v1），留作升级 |
| `regex` | 1.13.2 | MIT/Apache-2.0 | 已在依赖树（Cargo.lock） | 1.13.2 | 极稳定 | 敏感信息脱敏 | 完整 | **最高**（无新增下载） | MiniMax Code 同用途 | **采用** |

结论：v1 零新增第三方 crate（`regex` 仅提升为直接依赖，版本已在锁文件中）。

## 7. 方案对比与推荐

| 方案 | 内容 | 代价/风险 | 结论 |
|---|---|---|---|
| A（推荐） | SQLite 表 + LIKE 候选 + Rust 侧三因子加权排序；pinned 强制注入；端口可替换 | 语义检索缺失（同义改写召回差）；需自管排序权重 | **采用** |
| B | 直接上 SQLite FTS5 + BM25 | 依赖构建期 FTS5 可用性；CJK 无分词则召回退化 | 不采用（v1），列为升级路径 |
| C | 引入 sqlite-vec / fastembed 做向量检索 | 引入 alpha crate、模型体积、索引生命周期与失败降级复杂度 | 不采用（v1） |
| D | 纯 Markdown 文件记忆（Rig/AgentScope 形态） | 人类可编辑，但并发写、去重、检索排序与事务一致性都要自建 | 不采用（v1），可作为导出/导入格式 |

**用户确认记录**：本轮尝试调用选项式询问工具，返回 `request_user_input is unavailable in Default mode`；按 `docs/rules/reference-research.md` 第 7 条“无法使用工具时记录原因并按推荐方案实施”，采用方案 A，并在本节留痕。若需改为 B/C/D，可在验收时提出，端口层已隔离影响面。

## 8. 落地清单与验收

1. 领域端口：`MemoryStore` / `MemoryRetriever` / `MemoryRanker` / `MemoryDecayPolicy` / `MemoryWritePolicy`；默认实现 `DefaultMemoryRanker` / `ExponentialMemoryDecay` / `SecretMemoryPolicy`。
2. 内置实现：`SqliteMemoryStore`（SeaORM 实体 + mapper + repository）+ `SqliteMemoryRetriever`。
3. 上下文：`ContextRequest` 增加 `memory` 片段输入；新增 `MemoryFragment`（priority 25，位于压缩摘要之后、对话之前）；预算计入 `ContextAssembler::estimate`。
4. 工具：`remember` / `forget`（各自独立目录），写入走策略与去重，删除按 id。
5. 配置：`memory.enabled`、`memory.recall.top_k`、`memory.recall.max_tokens`、`memory.write.enabled`、`memory.max_content_chars`、`memory.decay_half_life_days`，全部进入配置中心种子与 `HarnessSettings`。
6. Driver：模型请求前按最后一条用户消息召回，命中写入遥测 `memory.recall.hits`，超预算按 token 截断。
7. 测试：`crates/oc-core/src/testing/memory.rs`（排序/衰减/脱敏/去重白盒）+ `crates/oc-core/tests/memory.rs`（仓储 CRUD、召回注入上下文、工具写入与删除、配置解析）。
8. 文档同步：`docs/design/harness/{06,12,14,README}.md`、`docs/standards/agent-verified-components.md`。
