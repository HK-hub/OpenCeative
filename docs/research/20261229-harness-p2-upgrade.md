# 调研与决策：Harness P1/P2 剩余能力补齐批次

- 日期：2026-12-29
- 关联需求/ADR/RFC/设计：`docs/design/harness/16-核心Harness缺口审计与补齐方案.md` §4、`docs/adr/0025-harness-p2-capabilities.md`
- 关联规则：`AGENTS.md` 第 9、10 节、`docs/rules/reference-research.md`
- 用户确认：用户要求“完成这些全部剩余的，彻底性的一步到位 research 实施”，并要求连续实施后统一验收；当前环境无 ask-user-question 工具，按推荐方案实施并在此记录原因与选项。
- 调研结论：复用已落地端口与生产验证组件，补齐流式事件、Provider 多模态/原生搜索/模型目录/缓存保留、记忆语义检索与自动提炼、命令 Hook、审批记忆、Skill 约束、Worktree 合并/PR、Cron/后台管理 RPC，以及基于 `rmcp 3.17` 的 MCP OAuth 客户端凭据、Sampling/Elicitation 能力边界与 Tasks 轮询。

## 1. 问题与约束

- 目标：关闭审计 16 §4 中除 UI 客户端接入外的全部 Harness 能力缺口，并保证所有新能力接入真实组合根与 AgentLoop。
- 架构边界：`oc-protocol` 只放 DTO；`oc-agent` 保持纯状态机；`oc-core` 为唯一组合根；外部能力必须经 trait/port 注入。
- 安全边界：MCP 服务端请求、命令 Hook、审批规则、Skill 目录与附件均为不可信输入；密钥仅通过 `credential:` 引用；命令 Hook 使用 argv 而非 shell 拼接；Skill 路径不得越出技能目录。
- 兼容边界：开发期 `PROTOCOL_VERSION` 固定 `0.1.0`，协议破坏性变更直接更新 schema/TS 生成物，不保留双协议分支。

## 2. 本地参考 Agent 全量调研

快照日期：2026-12-29；所有项目均已在 `references/` 只读目录检查。

| 项目 | 提交号 | 相关性 | 证据路径 | 设计模式/算法/数据结构 | 依赖/SDK/测试 | 可借鉴与不适用项 |
|---|---|---|---|---|---|---|
| aider | `5dc9490bb3` | 低 | `references/aider/aider/` | 补丁式编辑、repo map | Python；litellm | 仅借鉴编辑结果摘要；无 MCP/Hook 能力，不用于本批 |
| claude-code | `ff48a07d37` | 高 | `references/claude-code/mods/types/claude-code.d.ts`、官方 Hooks 文档 | Hook 生命周期（SessionStart/SubagentStart/PreToolUse 等）、worktree 隔离、allowedTools | TypeScript 声明；官方文档 | 借鉴生命周期与 Hook 输出语义、worktree 隔离；不复制闭源实现 |
| cline | `9989d14323` | 低 | `references/cline/src/` | 工具审批、任务状态 | TypeScript | 审批交互参考；无 MCP OAuth/Tasks |
| codex | `c38deaad74` | 高 | `references/codex/codex-rs/codex-api/src/endpoint/search.rs`、`core/src/`、`app-server/tests/suite/v2/web_search.rs` | Responses `input_image`、原生 `web_search`、`prompt_cache_key`、流式事件 | Rust；reqwest/serde | 借鉴 Responses 多模态与原生搜索映射、hosted web search 测试；不直接复制源码 |
| crush | `815e0190c7` | 低 | `references/crush/internal/` | Provider 适配、会话管理 | Go | 仅核对模型目录思路；不适用本批 |
| deepseek-harness | `e018ed8b99` | 中 | `references/deepseek-harness/` | Harness 生命周期、工具执行流程 | Rust/TS 混合 | 借鉴流程分层；无 OAuth/Hook 命令实现 |
| gemini-cli | `65067659da` | 低 | `references/gemini-cli/packages/` | Tool registry、MCP 客户端 | TypeScript | 核对工具白名单；不用于本批 |
| goose | `bdaead1654` | 低 | `references/goose/crates/` | 扩展平台 | Rust | 已按用户要求降低优先级；不采用 |
| grok-build | `2bdd1d6a63` | 低 | `references/grok-build/` | 构建/配置 | Rust | 仅核对配置分层；无直接对应实现 |
| minimax-code | `83d6ef829e` | 中 | `references/minimax-code/` | Token 估算、记忆脱敏 | Rust/TS | 已在 P1 借鉴记忆脱敏；本批无新增 |
| openclaude | `02223d95c6` | 高 | `references/openclaude/src/utils/toolSearch.ts`、`src/commands/security-review.ts`、`src/memdir/autoExtractFacts.test.ts` | allowed-tools 解析、ToolSearch、自动事实提炼与密钥过滤 | TypeScript；Vitest | 借鉴 Skill allowed-tools 约束与记忆自动提炼脱敏测试；不复用源码 |
| opencode | `b12e47f12d` | 高 | `references/opencode/packages/ai-rs/crates/opencode-ai-replay/tests/{tier2_meta,tier1_unit,openai_responses_unit,anthropic_messages,image_unit}.rs`、`specs/v2/` | 原生 `web_search`、`prompt_cache_retention`、`input_image`/data URL、`cache_control`、model catalog 与 provider 重放测试 | Rust/TypeScript；replay cassette | 借鉴多模态、原生搜索、缓存保留实测结构、模型目录策略；不复制实现 |
| openhands | `d013c64a6b` | 低 | `references/openhands/` | 沙箱执行、事件流 | Python | 仅核对事件投影；不用于本批 |
| pi | `a6f957f279` | 低 | `references/pi/` | 轻量 Agent 循环 | TypeScript | 无直接对应能力，排除 |
| qwen-code | `b41dd7011d` | 低 | `references/qwen-code/` | CLI Agent | TypeScript | 无直接对应能力，排除 |
| rig | `96958b725c` | 高 | `references/rig/crates/rig-core/`、`docs/` | Provider trait、Embedding trait、工具与记忆端口 | Rust；reqwest/serde | 借鉴 Provider/Embedding 端口拆分与模型能力声明；不复制实现 |
| system-prompts-leaks | `b805324127` | 低 | `references/system-prompts-leaks/` | 系统提示词收集 | Markdown | 仅用于 Prompt 基线；本批不修改提示词语料 |

> 排除说明：aider/cline/crush/gemini-cli/goose/grok-build/openhands/pi/qwen-code 与本批“协议流式、MCP 认证与任务、记忆向量、Hook/审批/Worktree 治理”无直接实现证据，已逐项检查目录并记录排除；未静默跳过。

## 3. 网络检索记录

| 日期 | 查询词/目的 | 来源 URL/文献 | 版本/提交/年份 | 关键结论 | 用于决策 |
|---|---|---|---|---|---|
| 2026-12-29 | MCP 授权规范 | https://modelcontextprotocol.io/specification/2025-11-25/basic/authorization | 2025-11-25 | 采用 OAuth 2.1 + RFC 9728 受保护资源元数据，客户端需处理发现与令牌刷新 | MCP OAuth 复用 `rmcp` 而非自写状态机 |
| 2026-12-29 | MCP Sampling | https://modelcontextprotocol.io/specification/2025-11-25/client/sampling | 2025-11-25 | 服务端可请求客户端模型采样；客户端须声明能力并保留人类审批边界 | 声明能力但默认拒绝，经显式配置启用 |
| 2026-12-29 | MCP Elicitation | https://modelcontextprotocol.io/specification/2025-11-25/client/elicitation | 2025-11-25 | 支持 form/url 模式；客户端未声明则返回 `-32602` | 默认不声明 form，仅在宿主持有交互端口时启用 |
| 2026-12-29 | MCP Rust SDK API | https://docs.rs/rmcp/3.17.0/rmcp/ | 3.17.0 | 提供 `transport::auth`（`OAuthState`/`AuthorizationManager`/`AuthClient`）、sampling/elicitation 回调、SEP-2663 Tasks | 启用 `rmcp` 的 `auth` 与 `elicitation` feature，复用其状态机与轮询类型 |
| 2026-12-29 | Claude Code Hooks 官方文档 | https://code.claude.com/docs/en/hooks | 2026-12-28 页面更新 | 生命周期包含 SessionStart/SessionEnd/SubagentStart/SubagentStop/PreToolUse/PostToolUse/PreCompact/PostCompact；命令 Hook 以 JSON stdin/stdout 交互，exit 2 阻断 | Hook 事件与命令协议对齐；保持 argv + 超时 + 输出上限安全边界 |
| 2026-12-29 | Anthropic Vision / Prompt Caching | https://docs.anthropic.com/en/docs/build-with-claude/vision；https://docs.anthropic.com/en/docs/build-with-claude/prompt-caching | 当前文档 | 支持 base64/url 图像输入与 `cache_control` 前缀缓存 | Provider content parts 与 prompt cache 映射 |
| 2026-12-29 | OpenAI 多模态与原生搜索（经本地 Codex/OpenCode 重放测试交叉核验） | 本地 `references/codex/codex-rs/codex-api/src/endpoint/search.rs`、`references/opencode/packages/ai-rs/crates/opencode-ai-replay/tests/` | codex `c38deaad74`；opencode `b12e47f12d` | Responses 使用 `input_image` 与 `tools:[{"type":"web_search"}]`；`prompt_cache_key`/`prompt_cache_retention` 被实际使用 | Responses/Chat/Anthropic 三协议多模态与原生搜索映射 |
| 2026-12-29 | 向量检索候选 | https://github.com/asg017/sqlite-vec；https://github.com/Anush008/fastembed-rs；https://github.com/unum-cloud/usearch | sqlite-vec 0.1.10-alpha.4；fastembed 8.1.2；usearch 2.26.6 | sqlite-vec 仍为 alpha 且需扩展加载；fastembed 体积大且依赖模型下载；usearch 含 C++/FFI 边界 | 采用 OpenAI 兼容 Embedding API 适配器 + SQLite 向量缓存 + 词面回退，避免在核心引入新 FFI/大模型运行时 |
| 2026-12-29 | 开源组件下载量与许可证 | https://crates.io/api/v1/crates/{rmcp,fastembed,sqlite-vec,model2vec-rs}；GitHub API | 2026-12-29 | `rmcp 3.17.0` 下载 7339 万、Apache-2.0；`fastembed` 793 万、Apache-2.0；`sqlite-vec` 531 万、MIT/Apache-2.0 | 组件成熟度矩阵与复用决策 |

## 4. 外部 Agent 框架对比

外部框架均于 2026-12-29 访问 GitHub API/README，未使用模型记忆替代版本核对。

| 框架/项目 | 版本/提交 | 架构与机制 | 依赖/组件 | 优势 | 代价/风险 | 对 OpenCreative 的适配性 |
|---|---|---|---|---|---|---|
| AgentScope（`agentscope-ai/agentscope`） | 38149★，Apache-2.0，2026-12-29 活跃 | 分层 Agent/Model/Toolkit/Memory，支持并行与分布式 | Python；原生工具与记忆抽象 | 工具/记忆端口清晰，可借鉴 Toolkit 与 Memory 边界 | Python 运行时，无法直接嵌入 Rust Core | 借鉴端口划分；不直接依赖 |
| rig-core（`0xPlaygrounds/rig`） | 9573★，MIT，本地 `96958b725c` | Rust Provider/Embedding/VectorStore 抽象，工具与 RAG | Rust；reqwest/serde | 与 Rust 端口架构最接近，已作为本地参考 | 版本迭代快，需固定 API 并自建适配层 | 直接借鉴 Provider/Embedding 端口与能力声明 |
| LangGraph（`langchain-ai/langgraph`） | 46965★，MIT | 图状态机、检查点、interrupt/resume | Python/JS | 强持久化状态机与人类介入 | 图模型与 OpenCreative 纯状态机不同 | 借鉴检查点/恢复语义；不引入运行时 |
| OpenAI Agents SDK（`openai/openai-agents-python`） | 31666★，MIT | Agent/Runner/Handoff/Session/Guardrail | Python | 工具审批、会话与 guardrail 边界清晰 | Python；托管工具与 OpenAI 绑定 | 借鉴审批/会话边界；不采用实现 |
| PydanticAI（`pydantic/pydantic-ai`） | 22002★，MIT | 类型安全 Agent、依赖注入、结构化输出 | Python/Pydantic | 依赖注入与输出校验优秀 | Python | 借鉴依赖注入模型；不采用实现 |
| Semantic Kernel | 28929★，MIT | Plugin/Planner/Memory | C#/Python/Java | 企业插件与连接器成熟 | 偏企业集成，非本地 Agent CLI 架构 | 仅作插件边界对照 |
| AutoGen / Microsoft Agent Framework | 62045★，仓库元数据 CC-BY-4.0 | 多 Agent 对话/群组协作 | Python/.NET | 多 Agent 调度经验 | 偏对话编排，依赖重 | 仅作 Team 模式对照，不采用 |

## 5. 理论基础、论文与标准映射

| 论文/标准/报告 | 作者/机构/年份 | 核心结论 | 落地映射 | 不适用边界 |
|---|---|---|---|---|
| MCP Authorization 2025-11-25 + RFC 9728 | Anthropic/MCP 社区，2025 | OAuth 2.1、受保护资源元数据发现、令牌刷新 | `rmcp::transport::auth` 客户端凭据/刷新；凭据仅存 `credential:` | 交互式浏览器授权需桌面/CLI UI，本轮只落地可自动化的客户端凭据与预置令牌 |
| MCP Sampling / Elicitation 2025-11-25 | Anthropic/MCP 社区，2025 | 服务端请求客户端模型/用户输入，必须先声明能力 | `CatalogClientHandler` 能力与策略端口；默认最小权限 | 服务器输入不可信，不自动执行工具或绕过审批 |
| Claude Code Hooks 生命周期规范 | Anthropic，2026 | 命令 Hook 以结构化 JSON 通信，退出码 2 阻断，超时/输出需治理 | 命令 Hook 配置、stdin JSON、stdout 决策解析、超时与输出上限 | 不复制 Claude Code 闭源脚本语义，不自动执行未启用命令 |
| Agent Skills 开放标准 0.4 | Govcraft，2026 | `allowed-tools`、metadata、license、compatibility 属于 frontmatter 标准字段 | 继续复用 `agent-skills 0.4` 解析，补齐工具白名单强制与资源列举 | 标准不规定运行时工具约束，由 Core 强制执行 |
| Generative Agents（arXiv:2304.03442） | Park et al.，2023 | 记忆检索由 recency/importance/relevance 复合评分 | `DefaultMemoryRanker` 扩展 embedding 语义相关度与来源权重 | 不照搬其模拟社会行为；用于个人本地记忆召回边界 |
| CoALA（arXiv:2309.02427） | Sumers et al.，2023 | 认知架构区分工作/情景/语义/程序记忆 | 记忆类型 Preference/Fact/Decision/Procedure 与自动提炼 | 长期记忆仍需用户可控删除与脱敏 |
| JSON-RPC 2.0 | JSON-RPC 工作组，2013 | 请求/响应/通知与关联 id 语义 | `TransientEventNotification` 使用通知，不占用持久事件序号 | 瞬时 delta 不落库，断线后以持久事件与快照重同步 |

## 6. 候选开源组件成熟度矩阵

| 候选 | 版本 | 许可证 | stars/下载量/生产采用 | 最近 release/commit | 维护与安全 | 功能/协议覆盖 | 测试/文档 | 适配性 | 结论 |
|---|---|---|---|---|---|---|---|---|---|
| rmcp | 3.17.0 | Apache-2.0 | 4294★ / 7339 万下载；官方 MCP Rust SDK | 2026-12-28 | 活跃；官方规范同步 | client/server、auth、elicitation、Tasks、streamable HTTP、stdio | 完整集成测试 | 已接入 | 继续复用，启用 `auth`/`elicitation` |
| reqwest | 0.12.x（workspace 固定） | MIT OR Apache-2.0 | 11 亿+下载 | 活跃 | 高 | HTTP/SSE 基础 | 完整 | 已接入 | 复用实现 Embedding API 与 OAuth HTTP |
| fastembed | 8.1.2 | Apache-2.0 | 1080★ / 793 万下载 | 2026-12-25 | 活跃，但运行时需模型文件 | 本地 ONNX embedding | 较完整 | 增加二进制体积与模型下载 | 不引入本轮；保留 EmbeddingProvider 适配位 |
| sqlite-vec | 0.1.10-alpha.4 | MIT/Apache-2.0 | 8337★ / 531 万下载 | 2026-05-18 | alpha，需加载扩展/FFI | SQLite 向量索引 | 中等 | 与 `forbid(unsafe_code)` 核心冲突 | 不引入；记录为后续独立适配 crate 选项 |
| usearch | 2.26.6 | Apache-2.0 | 4437★ / 211 万下载 | 2026-12-20 | 活跃，C++ FFI | HNSW 向量索引 | 较完整 | 需 unsafe/FFI 边界 | 不引入本轮 |
| model2vec-rs | 0.6.1 | non-standard | 85 万下载 | 2026-12-12 | 活跃 | 静态 embedding | 中等 | 许可证需单独审查，且需模型文件 | 排除 |
| tiktoken-rs | 0.12.1 | MIT | 3219 万下载 | 已有 | 稳定 | 本地 token 估算 | 完整 | 已接入 | 复用 |
| agent-skills | 0.4.0 | 见依赖许可证 | 官方 skill frontmatter 解析 | 已接入 | 稳定 | Frontmatter 标准 | 完整 | 已接入 | 复用并补运行时约束 |
| ignore + grep-searcher | workspace 固定 | MIT/Unlicense | ripgrep 引擎 | 已有 | 高 | 搜索/过滤 | 完整 | 已接入 | 复用 |

## 7. 方案对比与推荐

### 7.1 备选方案

1. 方案 A（推荐）：复用现有端口与 `rmcp`/`reqwest`/`tiberius` 等已接入组件，新增最小端口（`EmbeddingProvider`、`PermissionRuleWriter`、`McpClientRequestHandler`、`WorktreePullRequest`），协议做一次破坏性升级并更新 schema/生成物。
2. 方案 B：引入 `fastembed` + `sqlite-vec`，在 Core 新增 FFI/模型运行时与独立适配 crate；功能更本地化，但依赖体积、构建时间、许可证与 `forbid(unsafe_code)` 边界成本高。
3. 方案 C：只补文档不补运行时，保留 P1/P2 缺口；不满足“彻底性一步到位”要求。

### 7.2 推荐方案

- 推荐方案 A。
- 理由：所有核心能力均可通过现有 trait/port 扩展；MCP OAuth/Tasks/Sampling/Elicitation 直接复用官方 `rmcp`；Embedding 采用 OpenAI 兼容 API（广泛生产验证、无新增重依赖）并保留词面回退；命令 Hook 复用 `tokio::process`；Worktree 合并/PR 复用 Git/GitHub CLI 端口。
- 默认配置：所有高风险能力默认关闭或最小能力（命令 Hook 需显式 `enabled=true`；MCP Sampling/Elicitation 默认拒绝；Memory 语义检索仅在配置 embedding 端点后启用；原生搜索按模型能力与配置开启）。
- 放弃其他方案的原因：B 引入不必要 FFI/体积与供应链风险；C 不满足完整性。
- 自研边界：仅实现端口适配、配置模型、协议映射与策略编排；不实现 OAuth 状态机、MCP 帧/握手、HTTP/SSE、JSON Schema、Git CLI 解析器（复用 `git`/`gh` 进程）与 tokenizer。

## 8. 用户确认

- 确认方式：用户明确要求连续完成全部剩余项后统一验收；当前会话未提供 ask-user-question 工具，无法再次弹出选项。
- 确认结果：按推荐方案 A 实施，并在最终验收摘要中逐项列明落地与限制。
- 关联 ADR/RFC：`docs/adr/0025-harness-p2-capabilities.md`。

## 9. 实现边界、风险与不采纳项

- 目标：协议/Provider 多模态与原生搜索、流式 delta、模型目录配置、记忆语义检索与自动提炼、命令 Hook 与完整生命周期、审批记忆/查询/解释、Skill 工具约束与资源 RPC、Worktree 合并/PR/清理、Cron/后台管理 RPC、MCP OAuth/Sampling/Elicitation/Tasks。
- 非目标：本轮不实现 TUI/桌面 UI 页面；MCP 交互式浏览器 OAuth 登录的 UI 回调体验需由后续客户端接入。
- 风险：`ChatMessage.content` 结构升级涉及全部 Provider/cassette/测试；协议新增 DTO 需重新生成 schema 与 TypeScript；工具数量/配置数量变化需同步文档与测试；MCP Tasks 轮询需遵守取消与超时。
- 不采纳：不引入 `fastembed`/`sqlite-vec`/`usearch` FFI；不复制任何参考项目源码；不保留旧消息格式与旧字段兼容分支。

### 9.1 实施结果（2026-12-29）

- 已完成：`event.delta` 瞬时流与 IPC 订阅；Provider 多模态/原生 Web Search/Responses `prompt_cache_retention`；`provider.model_catalog` + `model.list` 远端刷新；Memory Embedding 适配器 + 混合检索 + 自动提炼；命令 Hook（argv/JSON/超时/白名单/脱敏）+ SessionStart/SubagentStart/Stop 生命周期；审批 `AllowSession`/`AllowAlways` + 规则写入 + TTL + `approval.list`/`permission.explain`；Skill `allowed-tools` 强制 + `references/scripts` + `skill.list`/`skill.load` + 内置示例；Worktree merge/PR/cleanup 工具；Cron `list/delete/run_now` 与 Background `list/output/kill` RPC；MCP OAuth 客户端凭据、Sampling、Elicitation 端口、Tasks 轮询与能力声明。
- 配置种子 151、内置工具 52、`PROTOCOL_VERSION` 保持 `0.1.0`；`rmcp` 启用 `auth`/`elicitation`，新增 workspace 依赖 `rmcp-reqwest = reqwest 0.13.5` 以匹配 rmcp 的客户端类型。
- 新增测试：`provider_p2.rs`、`runtime_p2.rs`、`approval_p2.rs`、`skills_rpc_p2.rs`、`memory_p2.rs`、`catalog_p2.rs`、`worktree_p2.rs`、`mcp_p2.rs`。
- 未完成边界：Team 重启恢复/ReviewGate/预算聚合；Worktree enter/exit 与子代理隔离；Background PTY/reattach/前台转后台；Cron pause/resume/update/事件触发/多进程租约；MCP 交互式浏览器 OAuth/Elicitation UI/stdio 退避重启/ACP；`memory.search/update` RPC、ContextCompact 独立微压缩阶段与压缩评测集扩充。以上均在 `docs/design/harness/16` §9 记录，不在本批伪称完成。

## 10. 验收与回归计划

- 验收：新增 `provider_p2.rs`、`memory_p2.rs`、`hooks_p2.rs`、`approval_p2.rs`、`skills_p2.rs`、`worktree_p2.rs`、`cron_rpc.rs`、`mcp_p2.rs`、`stream_delta.rs` 等测试；覆盖成功、失败、取消/超时、权限与恢复路径。
- 回归：`cargo xtask schema` / `--check`、`cargo fmt --all`、`cargo clippy --workspace --all-targets --offline -- -D warnings`、`cargo test --workspace --offline --exclude oc-sandbox-native`、`cargo doc --workspace --no-deps --offline`。
