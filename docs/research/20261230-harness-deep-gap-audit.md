# 调研与决策：Harness 全模块差距审计与工具能力对齐（Wave 1）

- 日期：2026-12-30
- 关联设计：`docs/design/harness/16-核心Harness缺口审计与补齐方案.md`、`docs/design/harness/17-用户提问与提示词装配.md`、`docs/design/harness/18-Tools能力对齐与安全加固.md`
- 关联 ADR：`docs/adr/0027-harness-tool-parity-wave1.md`
- 关联规则：`AGENTS.md` 第 9、10 节
- 用户指令：继续深入优化每个 Harness 模块、框架、组件与细节，调研与主流 Agent 的差距并全部补齐，明确以“每个具体 tools 工具的能力差距”为例。当前会话未提供选项式 ask-user-question 工具，无法执行规则 9.8 的选项确认门禁；已记录原因并按用户明确指令采用推荐方案（方案 B），最终回复中同步说明。

## 1. 问题与约束

- 目标：对 `oc-core` 的 Harness 全部模块与内置工具做一次系统差距审计，先落地可验证的 Wave 1（工具能力对齐、结果溢出闭环、安全护栏与若干模块补齐），并为后续 Wave 2/3 列出明确清单。
- 约束：0.x 开发期 `PROTOCOL_VERSION=0.1.0`；不得保留旧兼容分支；不得引入未经调研的依赖；工具必须按“一工具一目录”组织；协议变更需同步 schema；新增行为必须有失败路径测试。
- 不变量：`oc-protocol <- oc-agent <- oc-core <- oc-cli`、`oc-protocol <- oc-plugin-api <- oc-core`、`oc-protocol <- oc-client`；`oc-core` 唯一组合根；SQLite 单写者 + SeaORM DDD；文件工具必须经 `WorkspaceFs`，命令必须经 `ExecutionEnvironment`。

## 2. 本地参考 Agent 全量调研

快照日期：2026-12-30（`references/` 为只读克隆，提交号通过 `git rev-parse --short HEAD` 核对）。

| 项目 | 提交号 | 相关性 | 证据路径 | 设计模式/算法/数据结构 | 依赖/SDK/测试 | 可借鉴与不适用项 |
|---|---|---|---|---|---|---|
| claude-code | `ff48a07` | 高 | `mods/types/claude-code.d.ts`、`CHANGELOG.md`、`mods/diff/hooks/tools/editing-tools.ts` | AskUserQuestion/Read/Edit/Grep/Glob/Bash/WebFetch 语义；工具权限与差异审查 | TS 类型与变更记录 | 借鉴工具参数与失败语义、危险命令防护；不复制专有提示词正文 |
| openclaude | `02223d9` | 高 | `src/tools/{GrepTool,FileReadTool,FileEditTool,BashTool,WebFetchTool,TodoWriteTool,SkillTool,ToolSearchTool}` | Grep `-A/-B/-C/-n/-i/head_limit/offset/multiline`、Read 行范围/去重、Edit 引号/换行适配、ToolSearch 延迟工具、WebFetch 15 分钟缓存 | Bun/TS，工具级单测 | 直接对标本批 `grep/glob/edit/read/todo/skill/spill` 差距；ToolSearch 列入 Wave 2 |
| codex | `c38dea` | 高 | `codex-rs/core/src/tools/{handlers/view_image_spec.rs,handlers/exec_command.rs,router.rs}`、`codex-rs/tools/src/tool_search_tests.rs` | `exec_command`/`write_stdin` 持久进程、`apply_patch`、`update_plan`、`view_image`、动态工具搜索 | Rust workspace，工具注册表/规格测试 | 借鉴工具规格与 `view_image`/`apply_patch` 目标；多模态工具结果与持久进程列入 Wave 2 |
| opencode | `b12e47f` | 高 | `packages/core/src/tool/plugin/{read,grep,glob,edit,shell,question,websearch,skill,todo}.ts`、`packages/core/src/tool/read-filesystem.ts` | Read 支持目录/图片/PDF 与分页、Edit CRLF/引号规范化、Shell 超时转后台、Greeting/Question 表单 | Effect/TS，工具契约 + 插件 | 借鉴 CRLF 适配、grep/glob 限额、shell 超时与后台语义；图片/PDF 工具结果列入 Wave 2 |
| deepseek-harness | `e018ed8` | 中 | `packages/session` 与工具运行时/投影文档 | 事件投影、会话状态版本、工具调用账本 | TS monorepo | 借鉴会话投影/恢复语义；工具层差异较小 |
| rig | `96958b7` | 高 | `rig-core` Agent/Tool/Port 抽象、`providers` 多协议 | Ports & Adapters、Agent builder、工具定义与 schema | Rust crate | 借鉴 trait/适配器边界；不复制源码 |
| aider | `5dc9490` | 中 | `aider/coders/`、`aider/tools/` | 精确编辑块、repo map、命令确认 | Python | 借鉴编辑反馈简洁性；repo map 列入 Wave 3 |
| cline | `9989d14` | 中 | `src/core/tools/`、`src/core/prompts/` | 工具 XML/JSON 协议、审批、文件差异 | TS | 借鉴工具反馈与 diff 审查；XML 协议不采用 |
| crush | `815e019` | 中 | `internal/tools/`、`internal/config/` | 工具注册表与配置热更新 | Go | 借鉴 config 快照；工具集合较小 |
| gemini-cli | `6506765` | 中 | `packages/core/src/tools/` | 子工具注册、MCP 桥接、沙箱 | TS | 借鉴工具发现与 MCP 封装 |
| goose | `bdaead1` | 低 | `crates/goose/src/agents/`、`crates/goose-mcp/` | MCP 扩展与 recipe | Rust | 仅参考 MCP 集成；不作为主对标（用户已要求降低权重） |
| grok-build | `2bdd1d6` | 中 | `workspace/src/session/`、工具执行脚本 | 会话快照、工作区隔离 | Rust/TS | 借鉴快照与工作区；工具能力有限 |
| minimax-code | `83d6ef8` | 中 | `common-config-store.ts`、消息与记忆索引 | 配置持久化、记忆索引、脱敏 | TS | 借鉴配置/索引思路 |
| openhands | `d013c64` | 中 | `openhands/agenthub/codeact_agent/`、`openhands/runtime/` | CodeAct、沙箱 runtime、命令执行 | Python | 借鉴沙箱与 CodeAct；不采用独立 runtime 模型 |
| pi | `a6f957f` | 中 | `packages/durable/docs/spec.md` | 持久化队列与原子提交 | TS | 借鉴持久化/恢复语义 |
| qwen-code | `b41dd70` | 中 | `packages/core/src/tools/`、`docs/design/hot-reload/` | 工具集与热加载 | TS | 借鉴配置检测与工具协议 |
| system-prompts-leaks | `b805324` | 中 | `Anthropic/claude-code`、`OpenAI/Codex` 等 | 主流 Agent 系统提示词结构与工具指引 | 文本语料 | 仅作为提示词结构/行为规范参考，不复制正文 |

排除/低相关说明：`system-prompts-leaks` 非可运行 Agent，仅作提示词语料；`goose` 按用户反馈不作为工具能力主对标；`deepseek-harness`/`pi` 强项在会话持久化与投影而非工具参数细节。

## 3. 网络检索记录

`web_search` 工具本次不可用；改用 PowerShell `Invoke-WebRequest` 直接抓取官方文档/仓库 README 并记录 HTTP 状态与内容长度（日期均为 2026-12-30）。

| 日期 | 查询词/目的 | 来源 URL | 版本/提交/年份 | 关键结论 | 用于决策 |
|---|---|---|---|---|---|
| 2026-12-30 | OpenCode 工具清单与参数（OpenCode tools docs） | `https://opencode.ai/docs/tools/`（HTTP 200，73122 bytes） | 当前官网文档 | 工具覆盖 read/grep/glob/edit/shell/websearch/question/skill；强调 shell 超时、后台、完整输出文件 | 对齐 grep/glob/command/read_spill 设计 |
| 2026-12-30 | Claude Code 工具参考（官方文档） | `https://code.claude.com/docs/en/tools-reference`（TLS 握手失败，改用本地 `references/claude-code` + OpenClaude 实现核对） | 本地 `ff48a07` | 工具参数/权限/错误语义以本地快照与 OpenClaude 为准 | 记录检索失败与替代证据 |
| 2026-12-30 | AgentScope 架构与工具系统 | `https://raw.githubusercontent.com/agentscope-ai/agentscope/main/README.md`（HTTP 200，14657 bytes） | main 分支 | 多智能体、工具调用与消息/记忆模块化 | 外部框架对比 |
| 2026-12-30 | rig-core 架构 | `https://raw.githubusercontent.com/0xPlaygrounds/rig/main/README.md`（HTTP 200，5455 bytes） | main 分支 | 统一 Agent/Model/Tool 抽象与 Provider 适配器 | 外部框架对比 |
| 2026-12-30 | PydanticAI 工具系统 | `https://ai.pydantic.dev/tools/`（HTTP 200，203651 bytes） | 官方文档 | 工具注册、参数 schema、重试、结构化输出与工具审批 | 外部框架对比 |
| 2026-12-30 | OpenAI Agents SDK 工具系统 | `https://raw.githubusercontent.com/openai/openai-agents-python/main/docs/tools.md`（HTTP 200，58073 bytes） | main 分支 | 函数工具、hosted tools、工具调用循环与 guardrails | 外部框架对比 |
| 2026-12-30 | AutoGen / Microsoft Agent Framework | `https://raw.githubusercontent.com/microsoft/autogen/main/README.md`（HTTP 200，21508 bytes） | main 分支 | 多 Agent 消息与工具编排 | 外部框架对比 |
| 2026-12-30 | LangGraph / LangChain 工具调用 | `https://langchain-ai.github.io/langgraph/how-tos/tool-calling/`（HTTP 200）、`https://raw.githubusercontent.com/langchain-ai/langchain/master/README.md`（HTTP 200） | 官方文档/main | 工具调用图与状态持久化 | 外部框架对比 |
| 2026-12-30 | MCP 规范（外部协议参考） | `https://modelcontextprotocol.io/specification/2025-11-25`（HTTP 200，163655 bytes） | 2025-11-25 规范 | 工具/资源/提示词与授权语义 | 确认既有 MCP 实现边界 |

## 4. 外部 Agent 框架对比

| 框架/项目 | 版本/提交 | 架构与机制 | 依赖/组件 | 优势 | 代价/风险 | 对 OpenCreative 的适配性 |
|---|---|---|---|---|---|---|
| rig-core | 本地 `96958b7` + GitHub main | Provider/Agent/Tool port/adapter，builder 组合 | Rust crates（reqwest/tokio/serde） | 类型安全、可替换适配器、与本地 Rust 栈一致 | 工具层细节仍需自行补齐 | 高：验证我们的 Ports & Adapters 与工具注入方向 |
| AgentScope | GitHub main（README 2026-12-30） | Message/Agent/Toolkit/记忆模块化，多智能体协作 | Python | 工具注册与消息中心清晰 | Python 运行时，不直接复用 | 高：验证工具注册、消息与记忆拆分 |
| PydanticAI | 官方 docs（2026-12-30） | 类型化工具参数、重试、审批、结构化输出 | Python/Pydantic | 工具 schema 校验与失败反馈成熟 | 非 Rust，运行模型不同 | 中高：验证工具校验/错误反馈设计 |
| OpenAI Agents SDK | GitHub main docs（2026-12-30） | 函数工具/hosted tools、循环与 guardrails | Python/TS | 工具执行与护栏组合清晰 | 与本地 provider 抽象不同 | 中高：验证工具守卫与结果治理分层 |
| AutoGen / MAF | GitHub main（2026-12-30） | 多 Agent 对话与工具编排 | Python/.NET | 团队编排成熟 | 偏多 Agent 编排，工具细节少 | 中：与 Team/Subagent 设计对照 |
| LangGraph | 官方 docs（2026-12-30） | 图状态机 + 工具节点 + checkpoint | Python | 状态持久化与恢复 | 图模型与本项目状态机不同 | 中：验证恢复与 checkpoint 思想 |

结论：外部框架在“工具参数 schema、错误反馈、结果治理、可恢复状态”上的共同趋势与本项目一致；本批直接在既有 Rust 端口上补齐细节，不引入新运行时依赖。

## 5. 理论基础、论文与标准映射

| 论文/标准/报告 | 作者/机构/年份 | 核心结论 | 落地映射 | 不适用边界 |
|---|---|---|---|---|
| ReAct (arXiv:2210.03629) | Yao et al., 2022 | 推理与行动交替；工具反馈驱动下一步 | AgentLoop/ToolUse 与工具结果治理 | 不规定具体工具参数 |
| CoALA (arXiv:2309.02427) | Sumers et al., 2023 | 认知架构：工作记忆、情景/语义/程序记忆、行动空间 | Context/Prompt 分节、Memory/Skill/Todo 注入 | 非工程实现规范 |
| SWE-agent ACI (arXiv:2405.15793) | Yang et al., 2024 | Agent-Computer Interface 设计显著影响成功率；简洁反馈、明确失败信号 | 工具输出截断、可分页读取溢出、明确错误文本 | 针对 SWE 基准，跨场景需适配 |
| Reflexion (arXiv:2303.11366) | Shinn et al., 2023 | 语言反馈与重试可改进后续决策 | 错误恢复/Stop Hook 反馈续跑 | 需要可靠评估信号 |
| MemGPT (arXiv:2310.08560) | Packer et al., 2023 | 分层记忆与按需检索减少上下文压力 | 长期记忆召回 + 技能/溢出分页 | 不直接套用虚拟内存实现 |
| MCP 2025-11-25 规范 | Model Context Protocol | 工具/资源/提示词与授权语义 | MCP 工具、资源、提示词与审批 | 外部协议兼容，不改变内部模型 |

## 6. 候选开源组件成熟度矩阵

| 候选 | 版本 | 许可证 | stars/下载量/生产采用 | 最近 release/commit | 维护与安全 | 功能覆盖 | 测试/文档 | 适配性 | 结论 |
|---|---|---|---|---|---|---|---|---|---|
| `ignore` + `grep-searcher` + `grep-regex` | 已在 workspace 固定 | MIT/Unlicense | ripgrep 核心，广泛生产使用 | 持续维护 | 活跃、无已知高危 | glob/grep/ignore/multiline/context | 完整 | 已在用 | 继续复用；不新写搜索 |
| `lru` | 已在 workspace 固定 | MIT | 广泛使用 | 活跃 | 稳定 | WebFetch 缓存 / token 缓存 | 完整 | 已在用 | 复用（本批 WebFetch 缓存） |
| `regex` | 已在 workspace 固定 | MIT/Apache-2.0 | 广泛使用 | 活跃 | 稳定 | Hook matcher、危险命令扫描 | 完整 | 已在用 | 复用 |
| `jsonschema` | 已在 workspace 固定 | MIT | 广泛使用 | 活跃 | 稳定 | 工具参数 schema 校验 | 完整 | 已在用 | 保持 |
| `rmcp` | 3.17.0 | Apache-2.0 | 官方 MCP SDK | 活跃 | 官方维护 | MCP 双代协议 | 完整 | 已在用 | 保持 |
| `agent-skills` | 0.4 | MIT/Apache-2.0 | 技能 frontmatter 解析 | 活跃 | 稳定 | SKILL.md 解析 | 完整 | 已在用 | 保持 |

本批不新增第三方依赖：所有改动复用现有 `ignore`/`grep-*`、`lru`、`regex`、`serde` 与既有端口（`WorkspaceFs`/`SearchBackend`/`SpillRepository`/`SettingsProvider`）。

## 7. 方案对比与推荐

### 7.1 备选方案

1. **方案 A（维持现状）**：只修补零散 bug。代价：工具能力与主流 Agent 持续拉开，溢出内容不可读等闭环缺口长期存在。
2. **方案 B（推荐，Wave 1 落地）**：先做“工具能力对齐 + 结果溢出闭环 + 安全护栏 + 若干高价值模块补齐”，不改动核心状态机与外部协议代际；其余大项列入 Wave 2/3。
3. **方案 C（一次性重写工具协议与多模态工具结果）**：直接对齐 `view_image`/`apply_patch`/ToolSearch/持久进程。代价：牵动协议、Provider、持久化与全部工具，风险高，单批难以完整验收。

### 7.2 推荐方案

- 推荐：**方案 B**。
- 理由：以低风险方式补齐最常被模型使用、最能影响成功率与安全性的工具细节，并修复 `spill:` 引用不可读取的工程闭环；同时为 Wave 2/3 留出清晰路径。
- 放弃其他方案的原因：A 不满足用户“深入优化/补齐差距”的要求；C 涉及跨协议与多 Provider 兼容，超出单批可验证范围。
- 自研边界：新增 `read_spill` 只是对现有 `SpillRepository` 的分页适配（无成熟直接替代；Claude Code/OpenCode 用文件路径，本项目已选择 SQLite Spill 仓库）；其余能力全部复用既有 crate/端口。

## 8. 用户确认

- 确认方式：当前会话无选项式 ask-user-question 工具；用户已以明确自然语言下达“调研差距并全部优化补齐”指令。
- 确认结果：按推荐方案 B 实施 Wave 1，并在本文件记录未决 Wave 2/3 项。
- 关联 ADR：`docs/adr/0027-harness-tool-parity-wave1.md`。

## 9. 实施边界、风险与不采纳项

### 9.1 本批已落地（Wave 1）

- **工具能力对齐**：
  - `grep`：新增 `before_context`/`after_context`、`line_numbers`、`offset`、`head_limit`（默认 250，0 表示上限内尽量多）；支持逗号/空格分隔多 glob（保留 `{a,b}`）；`multiline` 启用 dot-all；固定先按路径/行号排序再分页，保证结果确定；排除常见 VCS 目录。
  - `glob`：新增 `limit` 参数并受 `max_list_entries` 安全上限约束。
  - `read_file`：检测 NUL 字节并拒绝二进制文件按文本读取（避免 lossy UTF-8 垃圾输出）。
  - `edit_file`：拒绝无变化编辑；精确匹配失败时按文件换行风格自动适配 CRLF/LF（保留文件原换行）。
  - `write_file`：改用 `write_atomic` 并输出新建/覆盖状态。
  - `run_command`：新增 `timeout_ms` 覆盖（1..=10 分钟），越界拒绝。
  - `load_skill`：新增可选 `args` 透传本次任务参数。
  - `subagent`：新增 `model` 覆盖，校验后覆盖 profile 模型。
  - `todo_write` / 协议 / SQLite：`TodoItem.active_form` 可选字段持久化、注入与校验。
- **结果闭环**：新增 `read_spill` 工具（按 `spill:<id>` 分页读取，字符范围与下一页 offset 提示），`DefaultToolResultPolicy` 截断提示指引 `read_spill`；注册到 `BuiltinToolDeps`/Harness 与默认只读策略。
- **安全护栏**：`DangerousCommandGuardrail` 同时扫描结构化 `program/args` 与 shell `command` 字符串，覆盖 `rm -rf /`、`sudo` 包装、`cmd /c`/`powershell -Command` 嵌套、`del /s`、`rd /s`、`Remove-Item -Recurse`、`dd of=/dev/*`、`mkfs.*` 等；保持正常命令（如 `git log --format=oneline`）不误杀。
- **Web**：`ReqwestWebFetcher` 增加 15 分钟 LRU 响应缓存（64 项，键含 URL/字节上限/字符上限/重定向上限，仅缓存 <400 响应）。
- **Prompt**：工具 section 超过 64 个时追加“另有 N 个工具未列出”提示（避免 MCP 工具增多后静默丢失可发现性）。

### 9.2 未决 Wave 2/3（审计清单，需后续按规则调研+确认）

1. **多模态工具结果**：`read_file`/`view_image` 返回图片与 PDF 附件，需要协议工具消息附件与 Provider 三协议映射。
2. **Codex `apply_patch` 工具**：结构化补丁应用，需复用成熟补丁库并评估模型训练偏好。
3. **ToolSearch 延迟工具**：MCP 工具默认延迟加载与按会话选择状态，降低工具 schema 上下文膨胀。
4. **持久交互进程**：`write_stdin`/前台转后台/进程重启 reattach（Codex unified exec / OpenCode persistent shell）。
5. **Skill 高级语义**：frontmatter `model`/`context: fork`/`disable-model-invocation` 与技能参数化执行。
6. **Subagent/Team 重启恢复**：后台快照持久化、续聊/恢复、Team worker 重启与预算聚合、ReviewGate。
7. **Worktree 增强**：enter/exit worktree、子代理 worktree 隔离、任务→worktree 生命周期联动。
8. **Context/Compaction 增强**：工具结果微压缩（老工具输出裁剪）、图片/文件 token 精确估算、模型目录驱动阈值。
9. **Hooks 增强**：PreToolUse `updatedInput` 重写、SessionEnd 真实会话关闭生命周期、通知/诊断 Hook。
10. **Memory/LSP/Notebook**：记忆管理工具、LSP diagnostics/definition/references、Notebook 编辑工具。
11. **Provider/Recovery 增强**：OAuth 刷新、空响应/流中断细粒度恢复、工具幂等键与崩溃安全续跑。
12. **Eval/Observability**：LLM-as-judge、trials/pass@k、工具能力回归集与 SLO 扩展。

### 9.3 风险与不采纳项

- 不引入 `web_search` 外部搜索服务作为新依赖（网络检索不可用时用直接抓取官方文档替代并记录）。
- 不把图片/PDF/持久进程等大项塞进本批，避免协议与 Provider 大面积改动导致不可验收。
- Grep 默认 `output_mode=content` 与 Read 默认无行号保留现有产品语义，不强行改成 Claude Code 默认值，避免破坏既有会话与 cassette；通过参数提供对齐能力。

## 10. 验收与回归计划

- 新增测试：`tests/tool_parity.rs`（read 二进制、edit 换行/无变化、grep 上下文/分页/多 glob、glob limit、command timeout 校验、read_spill 分页）、`tests/policy.rs` 危险 shell 命令、`tests/web_tools.rs` 缓存命中、`tests/subagent.rs` 模型覆盖、`tests/skills.rs` args、`tests/todo_persistence.rs` active_form。
- 回归：`cargo xtask schema`（协议变更）、`cargo xtask check`（fmt/clippy/test/doc/schema 漂移）。
- 协议/数据库：`TodoItem.active_form` 与 `tools::READ_SPILL` 已同步 `packages/protocol/schema/protocol.schema.json`；`session_todos` 新列进入单一 baseline。
- 完成后提交信息建议：`feat(harness): 对齐工具能力并加固命令护栏与溢出读取`。
