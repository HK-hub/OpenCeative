# 调研与决策：Harness Wave 2——旧工具结果裁剪、长期记忆搜索与 Skill 扩展字段

- 日期：2026-12-30
- 关联设计：`docs/design/harness/19-记忆搜索、技能扩展与工具结果裁剪.md`
- 关联 ADR：`docs/adr/0028-harness-wave2-memory-skill-context-pruning.md`
- 关联规则：`AGENTS.md` 第 9、10 节、`docs/rules/reference-research.md`
- 用户指令：Wave 1（`fa46e55`）完成后用户要求“继续”实施 Harness 深度优化。当前会话未提供选项式 ask-user-question 工具，无法执行规则 9.8 的选项确认门禁；按用户既有“调研并实施全部批次”指令与推荐方案 B 实施，并在本文件记录原因。

## 1. 问题与约束

- 目标：
  1. **旧工具结果裁剪**：长会话中较早的工具结果持续占用上下文窗口；在进入模型前对旧结果做无损历史的微压缩，降低上下文压力，并与既有摘要压缩互补。
  2. **长期记忆主动搜索**：现有长期记忆仅在模型步自动召回（`recall_memory`），模型无法在需要时主动查询、核实或引用已有记忆；补一个只读的 `memory_search` 工具并接入统一 `ToolExecutor` 与模式/子代理白名单。
  3. **Skill 扩展字段与宽松加载**：对齐 Claude Code 的 `model` 与 `disable-model-invocation` frontmatter 字段；允许技能包含未知扩展字段而不整条丢弃；模型不可发现/不可加载 `disable-model-invocation` 技能；技能模型覆盖需与恢复 fallback 正确协同。
- 约束：
  - 开发期 `PROTOCOL_VERSION` 固定 `0.1.0`；协议破坏性变更直接更新 schema 与生成物，不保留兼容分支。
  - 不新增未经调研的依赖；本批只把 `agent-skills` 既有传递依赖 `serde_yml` 提升为直接依赖并固定 `=0.0.12`。
  - 新增配置必须进入 `config_definitions` 种子、`RuntimeConfig`、`HarnessSettings` 与作用域覆盖；禁止魔法字符串/数字。
  - 工具必须“一工具一目录”，经端口注入依赖；不得直接读取系统时钟或环境。
  - 测试集中到 `src/testing/` 与 `tests/`；`references/` 只读，禁止复制源码。
- 不变量：`oc-protocol <- oc-agent <- oc-core <- oc-cli`、`oc-protocol <- oc-plugin-api <- oc-core`、`oc-protocol <- oc-client`；`oc-core` 唯一组合根；SQLite 只经 SeaORM 仓储访问；工具执行必须经过统一管线。

## 2. 本地参考 Agent 全量调研

快照日期：2026-12-30（提交号经 `git -C references/<name> rev-parse --short HEAD` 核对）。

| 项目 | 提交号 | 相关性 | 证据路径 | 设计模式/算法/数据结构 | 依赖/SDK/测试 | 可借鉴与不适用项 |
|---|---|---|---|---|---|---|
| claude-code | `ff48a07` | 高 | `CHANGELOG.md:73,142,7982,7987,11909`；`mods/types/claude-code.d.ts:3119` | Skill frontmatter `model:` 模型覆盖与会话模型兼容修复；模型可见技能索引 | 类型声明与变更记录 | 借鉴 `model` 覆盖语义与技能索引；无公开实现源码，不复制专有提示词 |
| openclaude | `02223d9` | 高 | `src/services/compact/microCompact.ts`、`src/services/compact/timeBasedMCConfig.ts`、`src/query.ts:1010-1099`、`src/utils/toolResultStorage.ts`、`src/memdir/{memoryRanking,findRelevantMemories}.ts`、`src/skills/loadSkillsDir.ts:245,302,329`、`src/tools/SkillTool/SkillTool.ts:236,313,830` | `COMPACTABLE_TOOLS` 白名单 + MCP 前缀、`TIME_BASED_MC_CLEARED_MESSAGE`、microcompact 先于 autocompact；记忆按词频/标题权重排序与 Sonnet 选摘；frontmatter `disable-model-invocation` 与 `model` | Bun/TS，工具与查询单测 | 直接借鉴旧工具结果清除、技能扩展字段、记忆排序与选摘；不采用其缓存编辑（cache editing）专有机制与 LLM 选摘作为本批依赖 |
| opencode | `b12e47f1` | 高 | `packages/core/src/session/compaction.ts`、`packages/core/src/tool/plugin/skill.ts` | 压缩设置 `auto/buffer/keep/background`，默认 15% 且至少 16k 预算，后台预计算摘要，最近文本保留 | Effect/TS，session 单测 | 借鉴“保留最近上下文 + 后台预计算摘要 + 溢出触发压缩”的分层；本批只落地投影前旧工具结果裁剪，摘要压缩已存在 |
| codex | `c38deaa` | 高 | `codex-rs/ext/memories/src/backend.rs:12-136`、`codex-rs/ext/memories/src/local/search.rs`、`codex-rs/core/src/tools/executed_tool_calls.rs:743`、`codex-rs/core/src/tools/executed_tool_calls/request_metadata.rs:156`、`codex-rs/core/src/session/compaction_replacement.rs` | `MemoriesBackend` trait（`add/list/read/search`）、`SearchMemoriesRequest{queries,match_mode,max_results,cursor}`、`SearchMatchMode`；已执行工具调用元数据在采样时裁剪（`clear_tool_result_metadata`） | Rust workspace，工具规格/请求元数据测试 | 借鉴记忆搜索端口/游标/匹配模式与“采样前裁剪旧工具结果”的工程边界；不采用其文件式 memories 存储 |
| crush | `815e019` | 高 | `internal/skills/skills.go:43,299-309`、`docs/integrations/03-skills.md:124-135` | `DisableModelInvocation bool yaml:"disable-model-invocation"`；列出模型可见技能时跳过禁用项 | Go；技能单测/文档 | 直接借鉴 `disable-model-invocation` 语义：模型不可见、用户仍可显式调用 |
| gemini-cli | `6506765` | 中 | `docs/cli/creating-skills.md`、`packages/core/src/skills/{skillLoader,skillManager}.ts` | Agent Skills 目录约定与 `scripts/references/assets`；YAML frontmatter 解析失败时回退简单 key-value 解析 | TS（js-yaml），技能加载测试 | 借鉴宽松解析与技能资源目录；其回退解析器不采用（本项目用 `agent-skills` 规范实现） |
| rig | `96958b7` | 高 | `crates/rig-memory/src/compaction.rs`、`crates/rig-memory/src/{store,recent,listing,rewrite}.rs`、`docs/agent/context.md` | 压缩摘要模板（`<summary>`）、`find_cut_point`、`render_message` 带 tool/text 截断上限、`serialize_for_budget`、增量更新摘要 | Rust crate，compaction 单测 | 借鉴压缩/裁剪的预算化渲染与 cut point 设计；不复制代码，不引入 rig 依赖 |
| cline | `9989d14` | 中 | `sdk/packages/core/src/extensions/context/compaction.test.ts`、`docs/features/auto-compact.mdx` | 自动压缩触发与上下文扩展测试 | TS；Vitest | 借鉴自动压缩与失败路径测试组织；无技能扩展字段/记忆搜索实现 |
| aider | `5dc9490` | 低 | `aider/coders/base_coder.py`、`aider/history.py`、`aider/commands.py` | 聊天历史摘要与命令式压缩 | Python | 已检查排除：无工具结果微压缩、无技能 frontmatter 扩展、无长期记忆搜索 |
| deepseek-harness | `e018ed8b` | 低 | `snapshots/session/model-switch-compaction/session.v4.jsonl`、`packages/util/text-search` | 会话快照与模型切换压缩记录；文本搜索工具 | TS monorepo | 已检查排除：强项在会话投影/持久化，本批三组件无直接实现可借鉴 |
| grok-build | `2bdd1d6` | 中 | `crates/common/xai-grok-compaction/src/intra_compaction/fit.rs`、`crates/codegen/xai-grok-session-search/src/fts.rs` | 会话内压缩 fit 计算；会话全文检索 | Rust；compaction crate | 借鉴“按预算 fit 结果”的压缩思路；不采用其会话 FTS 作为长期记忆存储 |
| minimax-code | `83d6ef8` | 中 | `packages/agent-tools/src/desktop/local-memory.ts`、`packages/agent-tools/test/desktop/local-memory.test.ts` | `LocalMemoryTool` 文本/数据双通道结果、输出字节上限与截断提示、失败结果 `isError` | TS；工具单测 | 借鉴本地记忆工具的输出上限与错误语义；不采用桌面专用 tool 绑定 |
| openhands | `d013c64` | 低 | `src/contexts/conversation-websocket-context.tsx`、`src/constants/settings-nav.tsx`（快照主要为桌面/前端与集成层） | 会话 WebSocket 上下文与设置 UI | TS/React；组件与 e2e 测试 | 已检查排除：本批三组件无直接实现；沙箱/CodeAct 已在 Wave 1 记录 |
| pi | `a6f957f` | 低 | `packages/agent/src/agent-loop.ts:210`、`packages/durable/docs/spec.md` | agent loop 中压缩作为长耗时准备动作；持久化队列与原子提交规范 | TS | 已检查排除：无长期记忆搜索/技能扩展/旧工具结果裁剪实现；持久化思路已在此前批次评估 |
| qwen-code | `b41dd701` | 中 | `packages/core/src/omni/memory-recall.ts`、`packages/serve/src/hosted-memory-session.ts` | 主动 `omni_recall_media_memory` 工具 + 被动 sideQuery 选择器双通道；统一服务构造避免策略漂移 | TS；memory-recall 测试 | 借鉴“主动工具 + 被动召回共享同一服务与策略”的结构；不采用其媒体记忆专用域 |
| goose | `bdaead1` | 低 | `crates/goose/src/agents/`、`documentation/docs/guides/context-engineering/hooks.md` | 无对应 memory_search/skill 扩展/微压缩实现 | Rust；MCP 扩展 | 用户已明确降权；已检查排除 |
| system-prompts-leaks | `b805324` | 中 | `Anthropic/claude-code/skills/*/SKILL.md`（`disable-model-invocation: true`）、`Meta/muse-agent/docs/memory.md` | Claude Code 技能 frontmatter 实际用法与记忆文档示例 | 文本语料，非可运行 Agent | 仅作为 frontmatter 行为与提示词结构证据，不复制正文 |

## 3. 网络检索记录

检索日期均为 2026-12-30；`web_search` 工具不可用，使用 PowerShell `Invoke-WebRequest` 与 `curl.exe` 直接抓取官方文档/仓库并记录 HTTP 状态与内容长度。

| 日期 | 查询词/目的 | 来源 URL | 版本/提交/年份 | 关键结论 | 用于决策 |
|---|---|---|---|---|---|
| 2026-12-30 | Agent Skills 开放标准字段 | `https://agentskills.io/specification`（HTTP 200，249232 bytes） | 当前规范 | 规范字段含 `name/description/license/compatibility/metadata/allowed-tools`；检索未发现 `model` 或 `disable-model-invocation`（属 Claude Code 扩展字段） | 技能标准字段交给 `agent-skills`；扩展字段由本批单独宽松解析 |
| 2026-12-30 | Anthropic 官方技能仓库结构 | `https://raw.githubusercontent.com/anthropics/skills/main/README.md`（HTTP 200，5547 bytes） | main 分支 | SKILL.md + 目录资源的标准组织方式 | 验证目录/资源约定 |
| 2026-12-30 | Claude Code Skills 文档（frontmatter 扩展字段） | `https://code.claude.com/docs/en/skills`（`curl.exe` HTTP 200，823283 bytes；`Invoke-WebRequest` TLS 握手失败后重试成功） | 当前官网文档 | 文档明确 `disable-model-invocation: true` 用于“Stop Claude from invoking a command on its own”；包含 `allowed-tools` 与 `model` 字段说明 | 定义 `disable-model-invocation` 行为（模型不可见 + 模型工具不可加载）与 `model` 覆盖 |
| 2026-12-30 | AgentScope 能力总览（外部框架） | `https://raw.githubusercontent.com/agentscope-ai/agentscope/main/README.md`（HTTP 200，14657 bytes） | main 分支 | Toolkit 支持 Python 工具/MCP/技能；Context 提供自动压缩、tool-result offload 与上下文注入；Memory 支持可切换后端（ReMe、Mem0） | 外部框架对比：tool-result offload + 记忆后端抽象 |
| 2026-12-30 | AgentScope Context 文档 | `https://docs.agentscope.io/latest/en/building-blocks/context/overview`（HTTP 200，188469 bytes） | latest 文档 | 含 compress/offload/tool result 相关章节 | 验证工具结果卸载与压缩分层 |
| 2026-12-30 | AgentScope 长期记忆文档 | `https://docs.agentscope.io/latest/en/building-blocks/long-term-memory`（HTTP 200，364330 bytes） | latest 文档 | 长期记忆检索与存储抽象 | 验证主动记忆检索方向 |
| 2026-12-30 | rig-core 架构 | `https://raw.githubusercontent.com/0xPlaygrounds/rig/main/README.md`（HTTP 200，5455 bytes） | main 分支 | 统一 Agent/Model/Tool/Provider 抽象 | 外部框架对比（同时核对本地 `96958b7` 快照） |
| 2026-12-30 | PydanticAI 工具与验证 | `https://ai.pydantic.dev/agents/`（HTTP 200，462990 bytes） | 官方文档 | 类型化工具、校验与重试 | 外部框架对比：工具校验/错误反馈 |
| 2026-12-30 | OpenAI Agents SDK 上下文管理 | `https://raw.githubusercontent.com/openai/openai-agents-python/main/docs/context.md`（HTTP 200，10090 bytes） | main 分支 | 章节含 Local context、`RunContextWrapper`、`ToolContext`、Agent/LLM context | 外部框架对比：本地上下文与工具上下文隔离 |
| 2026-12-30 | OpenAI Agents SDK 工具系统 | `https://raw.githubusercontent.com/openai/openai-agents-python/main/docs/tools.md`（HTTP 200，58073 bytes） | main 分支 | 函数工具、hosted tools、工具循环与护栏 | 外部框架对比 |
| 2026-12-30 | OpenCode Skills 文档 | `https://opencode.ai/docs/skills/`（HTTP 200，81065 bytes） | 当前官网文档 | 技能目录与加载约定 | 技能实现对照 |
| 2026-12-30 | LangGraph Memory 概念 | `https://langchain-ai.github.io/langgraph/concepts/memory/`（HTTP 200，540 bytes） | 官方文档 | 仅返回重定向/JS 壳，未取得正文 | 记录抓取限制，不作为结论依据 |
| 2026-12-30 | crates.io 元数据核对 | `https://crates.io/api/v1/crates/serde_yml/0.0.12`、`.../agent-skills/0.4.0` | 2024-08-25 / 2026-11-28 发布 | `serde_yml 0.0.12` MIT OR Apache-2.0，24,443,478 次下载；`agent-skills 0.4.0` MIT，94 次下载 | 依赖许可证与成熟度记录 |

## 4. 外部 Agent 框架对比

候选池按规则统一权重逐项记录：本批直接相关并完成核对的为 rig-core、AgentScope、PydanticAI、OpenAI Agents SDK；其余逐项写明排除原因。

| 框架/项目 | 版本/提交 | 架构与机制 | 依赖/组件 | 优势 | 代价/风险 | 对 OpenCreative 的适配性 |
|---|---|---|---|---|---|---|
| rig-core | 本地 `96958b7` + GitHub main | Provider/Agent/Tool port/adapter；`rig-memory` 提供 compaction、store、recent/listing/rewrite 等独立模块 | Rust（tokio/serde） | 与 Rust 端口适配器一致；压缩预算化渲染与 cut point 可借鉴 | 不直接提供 Skill frontmatter 扩展与记忆搜索工具 | 高：验证压缩/裁剪与记忆存储分层 |
| AgentScope | GitHub main（2026-12-30 核对 README 与两份官方文档） | Toolkit（工具/MCP/技能）+ Context（自动压缩、tool-result offload、注入）+ Memory（可切换 ReMe/Mem0 后端） | Python | 工具结果 offload 与长期记忆抽象完整，方向与本批一致 | Python 运行时不可直接复用；不引入其 SDK | 高：验证“召回/搜索 + 投影裁剪”双层设计 |
| PydanticAI | 官方文档（2026-12-30） | 类型化工具参数、校验、重试、结构化输出 | Python/Pydantic | 工具 schema 校验与错误反馈成熟 | 与 Rust 运行时模型不同 | 中：验证工具参数校验与失败语义 |
| OpenAI Agents SDK | GitHub main docs（2026-12-30） | 函数工具/hosted tools、RunContextWrapper/ToolContext 本地上下文、guardrails | Python/TS | 本地上下文隔离清晰 | 无本地技能 frontmatter/裁剪实现 | 中：验证工具上下文注入（`ToolContext.clock` 方向一致） |
| LangGraph | 官方文档（本次仅取到 540 bytes 重定向壳） | 图状态机 + checkpoint + memory 概念 | Python | 状态持久化成熟 | 本次未取得正文，不作结论依据；图模型与本项目状态机不同 | 低/排除（本批三组件） |
| AutoGen / Microsoft Agent Framework | 未在本批重新抓取 | 多 Agent 对话与工具编排 | Python/.NET | 团队编排成熟 | 与工具结果裁剪/记忆搜索/技能字段无直接关系；Wave 1 已对比团队编排 | 排除（本批主题不相关） |
| Semantic Kernel | 未在本批重新抓取 | .NET/Python 技能与插件编排 | .NET/Python | 插件/函数抽象成熟 | 非 Rust；技能模型与 Agent Skills 规范不同 | 排除（本批主题不相关） |
| Mastra | 未在本批重新抓取 | TS Agent/工作流框架 | TS | 工作流与工具集成 | 无对应 Rust 组件可复用 | 排除（本批主题不相关） |
| CrewAI | 未在本批重新抓取 | Python 多角色团队编排 | Python | 角色协作成熟 | 与三组件无直接关系 | 排除（本批主题不相关） |
| LlamaIndex | 未在本批重新抓取 | RAG/检索索引框架 | Python/TS | 检索索引丰富 | 本项目已有 SQLite/SeaORM 记忆存储与混合检索端口；无需引入 | 排除（避免重复检索栈） |
| Haystack | 未在本批重新抓取 | NLP/RAG 流水线 | Python | 检索流水线成熟 | 无本地 Agent 工具裁剪/技能语义 | 排除（本批主题不相关） |

结论：外部框架都体现“上下文分层 + 旧结果压缩/卸载 + 可检索长期记忆 + 技能目录化”的共同方向；本批在既有 Rust 端口上补齐细节，不引入新运行时。

## 5. 理论基础、论文与标准映射

| 论文/标准/报告 | 作者/机构/年份 | 核心结论 | 落地映射 | 不适用边界 |
|---|---|---|---|---|
| Agent Skills specification | Agent Skills 社区，2026 在线规范 | SKILL.md 目录约定、`name/description/allowed-tools/metadata` 等字段；渐进式披露 | `FileSkillCatalog` + `agent-skills` lenient 解析；标准字段交给规范实现 | 规范未定义 `model`/`disable-model-invocation`，作为 Claude Code 扩展字段处理 |
| Claude Code Skills 文档 | Anthropic，2026 在线文档 | `disable-model-invocation: true` 阻止模型自行调用；`allowed-tools`、`model` 字段 | 索引过滤 + `load_skill` 拒绝 + 模型覆盖 | 不复制 Claude 专有提示词正文 |
| CoALA（arXiv:2309.02427） | Sumers et al., 2023 | 工作记忆/情景/语义/程序记忆与行动空间 | 上下文裁剪（工作记忆）、`memory_search`（语义记忆）、Skill（程序记忆） | 非工程实现规范 |
| MemGPT（arXiv:2310.08560） | Packer et al., 2023 | 分层记忆与按需检索减少上下文压力 | 自动召回 + 主动 `memory_search` + 旧工具结果裁剪 | 不实现虚拟内存换页机制 |
| ReAct（arXiv:2210.03629） | Yao et al., 2022 | 推理与行动交替，工具反馈驱动下一步 | 裁剪占位提示引导模型重新执行工具或 `read_spill` | 不规定上下文预算策略 |
| Lost in the Middle（arXiv:2307.03172） | Liu et al., 2023 | 长上下文中间段信息利用率下降 | 裁剪较早的超长工具结果，保留近期结果 | 不直接给出裁剪阈值 |
| SWE-agent ACI（arXiv:2405.15793） | Yang et al., 2024 | 简洁、明确的工具反馈显著影响成功率 | 裁剪占位文案说明原字符数与恢复方式 | 面向 SWE 基准，阈值需按场景配置 |
| Generative Agents（arXiv:2304.03442） | Park et al., 2023 | 记忆按相关性/时效/重要性检索 | 既有 `DefaultMemoryRanker` + 指数衰减 + 重要性 | 不采用其 LLM 打分流程 |

## 6. 候选开源组件成熟度矩阵

| 候选 | 版本 | 许可证 | stars/下载量/生产采用 | 最近 release/commit | 维护与安全 | 功能覆盖 | 测试/文档 | 适配性 | 结论 |
|---|---|---|---|---|---|---|---|---|---|
| `agent-skills`（`LenientSkillDirectory`） | 0.4.0 | MIT | crates.io 94 次下载（2026-11-28 发布）；Wave 1 已采用 | 0.4.0 | 轻量规范实现；需自行处理扩展字段 | SKILL.md 解析、lenient 未知字段、allowed-tools/metadata/license | 规范文档齐全 | 高：标准字段交给它 | 继续复用 |
| `serde_yml` | `=0.0.12` | MIT OR Apache-2.0 | crates.io 24,443,478 次下载（2024-08-25 发布）；`agent-skills` 既有传递依赖 | 0.0.12 | 0.0.x API 可能变化，精确固定版本 | YAML 反序列化扩展 frontmatter | 成熟 YAML 生态分支 | 高：不引入第二套 YAML 依赖 | 提升为直接依赖；替代 `serde_yaml`（已停止维护） |
| `tiktoken-rs` / `lru` / `regex` / `serde_json` | 已在 workspace 固定 | MIT/Apache-2.0 | 广泛生产使用 | 现状 | 稳定 | token 估算、缓存、正则（护栏/审计复用） | 完整 | 已在用 | 本批不新增使用，仅沿用 |
| 现有 `MemoryRetriever` / `DefaultMemoryRanker` / `ExponentialMemoryDecay` | 仓库内端口与实现 | 项目自有 | 已有测试（`tests/memory*.rs`） | — | 由本项目维护 | 词面+语义混合检索、排序、衰减 | 已有单测/集成测试 | 高：无需引入新检索库 | 直接复用并暴露为工具 |

本批不引入搜索/排序/压缩新依赖；仅把 `agent-skills` 已使用的 `serde_yml` 提升为直接依赖，避免重复 YAML 解析栈。

## 7. 方案对比与推荐

### 7.1 备选方案

1. **方案 A（仅补文档/不实施）**：不增加裁剪、不暴露记忆搜索、不解析技能扩展字段。代价：长会话上下文持续膨胀；模型无法主动核实记忆；Claude Code 风格技能被整条忽略或无法按模型覆盖执行。
2. **方案 B（推荐，Wave 2 落地）**：投影前旧工具结果微压缩 + 只读 `memory_search` 工具 + Skill `model`/`disable-model-invocation` 宽松解析 + 恢复 fallback 优先级修正。全部复用既有端口/组件，配置进入配置中心，测试覆盖失败路径。
3. **方案 C（引入 LLM 记忆选摘 + 按 token 的 microcompact 缓存编辑）**：对齐 OpenClaude 的 Sonnet 选摘与 cache editing。代价：新增外部调用与缓存编辑语义，牵动 Provider 与可恢复性，当批难以完整验收。

### 7.2 推荐方案

- 推荐：**方案 B**。
- 理由：以低风险补齐上下文、记忆检索与技能兼容三处高频缺口；不改变协议代际，不改动状态机结构；既有 `HybridMemoryRetriever`/`DefaultMemoryRanker`/`agent-skills` 可直接复用。
- 默认选择/配置：`harness.tool_result_keep_recent=6`、`harness.tool_result_prune_chars=4000`（0 关闭裁剪）；`memory_search` 默认继承 `memory.recall_top_k`；`memory.enabled=false` 时工具返回明确错误。
- 放弃其他方案的原因：A 不满足补齐 Harness 差距的目标；C 需要新的模型调用与缓存编辑机制，超出单批范围，列入后续 Wave。
- 自研边界：`prune_tool_results` 是 34 行纯函数（无成熟直接替代且需零 IO、确定性）；`memory_search` 是既有检索端口的工具适配；扩展 frontmatter 解析是基于 `serde_yml` 的薄适配层，不重复实现 YAML 或规范解析器。

## 8. 用户确认

- 确认方式：当前会话无可用的选项式 ask-user-question 工具；用户于 Wave 1 提交后明确回复“继续”，延续此前“调研并实施全部批次”的指令。
- 确认结果：按推荐方案 B 实施 Wave 2，并在本文件记录未使用选项工具的原因。
- 关联 ADR：`docs/adr/0028-harness-wave2-memory-skill-context-pruning.md`。

## 9. 实现边界、风险与不采纳项

- 目标/非目标：
  - 目标：旧工具结果裁剪；`memory_search` 工具与装配；Skill 扩展字段/宽松加载/禁用模型调用/模型覆盖；恢复 fallback 优先级与已尝试模型记录。
  - 非目标：按 token 的 microcompact 缓存编辑、LLM 记忆选摘、`apply_patch`/ToolSearch/多模态工具结果/持久进程（保持 Wave 2/3 backlog）。
- 端口/适配器与模块边界：
  - `harness/context/prune.rs` 纯函数；`context_step` 只负责投影前加载与压缩后重载。
  - `harness/tools/memory/search.rs` 只依赖 `MemoryRetriever`、`Clock` 与设置；注册与装配由 `registry`/`assembly/tools` 负责。
  - `harness/skills/catalog.rs` 继续以 `agent-skills` 负责标准解析，`serde_yml` 只解析扩展字段；`loop_runner` 负责有效模型与工具白名单组合。
- 失败/取消/恢复/并发/安全风险：
  - 裁剪只作用于投影副本，不修改 SQLite 消息；不会影响快照/审计/恢复。
  - `memory_search` 只读、无写入；`memory.enabled=false` 时拒绝；查询词经 `query_terms` 过滤；输出每条截断 1200 字符；不返回 Secret（记忆写入已有安全策略）。
  - 技能模型覆盖失败后 fallback 优先，并记录实际尝试模型，避免恢复策略重复选择已失败模型造成死循环。
  - `disable-model-invocation` 技能既不出现在模型索引，也不能被 `load_skill` 工具加载；用户显式路径仍可通过 `SkillCatalog` 读取。
- 不采纳方案与原因：不采用 LLM 记忆选摘（额外调用与不可控成本）、不采用缓存编辑 microcompact（Provider 专有）、不引入 rig 代码/依赖、不把技能扩展字段写死到 `agent-skills` 上游。

## 10. 验收与回归计划

- 验收标准：
  - `tests/context_pruning.rs` 证明超过保留条数的旧工具结果在模型请求中被裁剪，最近结果保留，持久化消息不变。
  - `tests/memory_search.rs` 覆盖作用域/类型过滤、无会话作用域、`limit` 校验与 `memory.enabled=false`。
  - `tests/skills.rs` 覆盖 `model` 覆盖生效、`disable-model-invocation` 隐藏且不可被模型加载、宽松未知字段。
  - 配置种子 `harness.tool_result_*` 进入 baseline/runtime config，校验失败路径覆盖；配置总数 165，内置 `Tool` 实现 55（静态 50 + MCP 动态 5）。
- 测试层级与失败路径：`src/testing/context_prune.rs` 白盒单测；集成测试覆盖驱动投影与工具执行；全量 `cargo test --workspace --offline --exclude oc-sandbox-native`（本机既有 `oc-sandbox-native` Windows AppContainer 用例因 `icacls` 退出码 `-1` 失败）。
- 可观测指标与回滚方案：不新增持久化表；`harness.tool_result_prune_chars=0` 可立即关闭裁剪；`memory_search` 不注册/关闭记忆即可回滚；技能扩展字段为可选字段，移除不影响既有技能加载。
