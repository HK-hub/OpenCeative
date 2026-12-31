# 调研与决策：多模态提示词输入（图片/文件/@文件/斜杠命令/$Skill）

- 日期：2026-12-31
- 关联需求/ADR/RFC/设计：`docs/design/harness/36-多模态提示词输入与引用解析.md`、`docs/adr/0045-prompt-input-mentions-commands-skills.md`
- 关联规则：`AGENTS.md` 第 9、10、11、16 节、`docs/rules/reference-research.md`、`docs/standards/research.md`；项目 Skill `technical-selection-research`
- 调研结论：采用**服务端统一解析 + 可扩展解析端口 + 配置化预算**的方案 A。在 `oc-core` 新增 `harness/prompt_input/`，对用户原始文本做单次解析：识别 `@file`、`$skill` 与消息起始的 `/command`，在工作区安全边界内把文本文件内联为 `<file>` 块、把图片/PDF 转为现有 `MessageAttachment` 多模态附件、把显式 Skill 展开为 `<skill>` 块并激活其工具白名单/模型覆盖；自定义命令复用 `.opencreative/commands/*.md` 模板（`$ARGUMENTS`、`$1..$9`）。解析必须覆盖 `turn.start`/`turn.submit`、Inbox 批次与 steer 边界投递，并禁止对 Skill 正文、文件正文再次扫描引用（防止内容触发二次读取）。

## 1. 问题与约束

- 要解决的问题：
  1. 现有 `TurnStartParams.prompt + attachments` 与 Inbox 已支持显式图片/文件附件，但文本内 `@文件` 不会解析，`$skill` 不能直接触发 Skill，`/命令` 没有服务端命令入口。
  2. 解析若放在桌面/TUI/CLI 客户端，会导致多客户端语义漂移，且 Inbox/steer/恢复路径无法复用；必须收敛到 `oc-core` 组合根。
  3. 需要明确的预算、路径安全、提示注入边界与失败语义，避免超大文件、工作区逃逸、递归扫描与未知命令静默丢失。
- 必须遵守的架构、安全、性能、兼容与平台边界：
  - `oc-core` 是唯一组合根与 IO 适配层；`oc-protocol` 本轮不新增 DTO，`PROTOCOL_VERSION` 保持 `0.1.0`，不改工具 schema/默认系统提示，保护 `evals/cassettes`。
  - 文件引用必须复用现有 `resolve_workspace_path`（拒绝 `..`、符号链接越界与工作区外绝对路径）；图片/PDF 附件复用现有 `MessageAttachment` 与三协议多模态映射；Skill 复用 `SkillCatalog`/`agent-skills` 与 `ActiveSkillScope` 激活语义。
  - 所有上限/开关进入数据库配置中心（`config_definitions/config_values/config_history`），启动与热重载都必须校验；禁止魔法数字与硬编码文案。
  - 0.x 开发期不保留旧语法/旧类型别名/兼容门面；不从第三方源码复制实现。
- 已有 ADR/方案与不可违反的不变量：
  - `docs/design/harness/34-AgentLoop编排与Harness一体化.md`：所有用户输入统一进入 `TurnPipeline`/`start_turn`，Hook 与持久化顺序不可跳过。
  - `docs/design/harness/35-Harness剩余能力补齐.md` 与 ADR-0044：`MessageAttachment`、`ToolOutput.attachments`、`read_file` 图片/PDF 内联、`ActiveSkillScope` 工具白名单/模型覆盖已存在，本轮只做输入侧解析与装配，不重复实现 Provider 映射或 Skill 目录。
  - `docs/research/20261230-durable-message-inbox.md`：Inbox/steer 是持久化用户输入，必须在投递时物化并原子标记 delivered。

## 2. 本地参考 Agent 全量调研

快照日期：2026-12-31；提交号通过 `git -C references/<project> rev-parse --short=10 HEAD` 核对。

| 项目 | 提交号 | 相关性 | 证据路径 | 设计模式/算法/数据结构 | 依赖/SDK/测试 | 可借鉴与不适用项 |
|---|---|---|---|---|---|---|
| claude-code | `ff48a07d37` | 高（官方行为规范） | 官方文档 `code.claude.com/docs/en/skills.md`、`commands.md`、`common-workflows.md`；CHANGELOG | Skill 与自定义命令合并；`/skill-name` 直接调用；`disable-model-invocation: true` 禁止模型自动调用但允许用户显式调用；`$ARGUMENTS`/`$1`/`$name` 参数替换；无占位符时追加 `ARGUMENTS: <value>`；嵌套命令目录映射为 `:`；图片支持拖拽/粘贴/路径 | 闭源运行时；公开文档与类型 | **采用**：`$skill` 显式调用、模板参数、Skill 激活与禁用语义、`@` 文件上下文思想、嵌套命令名映射；**不采用**：`/skill-name` 作为本项目的唯一语法（本项目规范为 `$skill`，`/skill` 保留为显式命令）、直接复制其内置提示词 |
| openclaude | `02223d95c6` | 高 | `src/utils/slashCommandParsing.ts`；`src/utils/attachments.ts`；`src/utils/processUserInput/{processUserInput,processSlashCommand,processTextPrompt}.tsx/ts` | `parseSlashCommand` 仅识别起始 `/`；`extractAtMentionedFiles` 支持 `@"path with spaces"`、`@path`、`@path#L10-20`；`extractMcpResourceMentions` 带 Windows 盘符与引号保护；附件发现并发上限 8 且去重；明确警告不得从远程/MCP Skill 正文提取 `@` 附件；图片内容块放在文本之后 | TypeScript/Bun/Zod；大量 attachments/slash 单测 | **采用**：`@` 引号与行范围、代码/技能正文不二次扫描、文本后附图、起始 `/` 精确规则；**不采用**：`@server:uri` MCP 提及、`@agent-` 提及（本轮非目标）、从 Skill 正文提取附件 |
| opencode | `b12e47f12d` | 高 | `packages/schema/src/{prompt,prompt-input}.ts`；`packages/core/src/session/prompt.ts`；`packages/core/src/session/runner/to-llm-message.ts`；`packages/core/src/{command,session/command}.ts`；官方 `docs/{commands,attachments,skills}.md` | 结构化 `Prompt { text, files, agents, skills }`；`FileAttachment { uri, mime, source, name, description, mention }`；`SkillAttachment { id, name, text, mention }`；附件材料化支持 `file:`（`?start&end` 行范围）、`data:`、`media:`，20MiB 上限、目录转列表、图片归一化、并发 8；`userContent` 顺序为 skills → text → files；命令 Markdown 模板 + `$ARGUMENTS`/`$N`/frontmatter，嵌套 `team/review.md` → `/team/review` | TypeScript/Effect；Schema 与附件测试 | **采用**：skills → text → files 组装顺序、行范围、20MiB 量级上限思想、命令模板与 `$ARGUMENTS`/`$N`、`@mention` 标签保留；**不采用**：`file:`/`data:`/`media:` URI 协议与图片缩放（本轮保持现有附件契约，缩放后续评估） |
| codex | `c38deaad74` | 高（本机规范来源） | `codex-rs/skills/src/mentions.rs`、`selection.rs`；`codex-rs/skills/src/selection_tests.rs`；`codex-rs/tui/src/{startup_draft_tests,chatwidget/tests/cloud_skill_tests}.rs`；`codex-rs/tui/src/bottom_pane/chat_composer/*` | `$skill-name` 文本提及；支持 `[$name](skill://...)` 结构化链接；排除常见环境变量名；纯名称匹配仅在唯一且无 connector 冲突时生效；结构化提及优先于文本；`disable_model_invocation`/disabled path 不参与模型自动发现；TUI 输入草稿把 `/cmd @file $skill image.png` 当普通草稿内容 | Rust workspace；技能选择单测 | **采用**：`$name` 提及、环境变量/歧义防护（仅匹配目录中真实 Skill）、显式调用绕过自动发现禁用；**不采用**：`skill://` 协议链接（本轮纯文本语法足够，后续客户端可扩展结构化 DTO） |
| minimax-code | `83d6ef829e` | 高 | `third_party/pi-mono/packages/coding-agent/src/cli/file-processor.ts`；`.../core/agent-session.ts`（`/skill:name args` 展开为 `<skill name location>` + `References are relative to ...`）；`.../core/skills.ts`；`packages/agent-extension/src/source-reference.ts` | CLI `@file` 参数：路径解析、空文件跳过、图片 resize（2000×2000）、文本 `<file name="...">` 包裹、缺失报错；Skill 命令 `/skill:name args` 展开为 `<skill>` 块并附 baseDir；`disable-model-invocation` 允许显式触发；媒体能力/预算守卫 | TypeScript；file-processor 与 skill 测试 | **采用**：`<file>`/`<skill>` 块格式与 baseDir 说明、显式触发禁用技能、空文件/缺失语义；**不采用**：`/skill:name` 作为主语法、图片缩放实现（不新增图像处理依赖）、音频/视频采样 |
| rig | `96958b725c` | 高（Rust 架构参考） | `crates/rig-ecs/src/commands.rs`；CHANGELOG/docs 中 `SkillsPlugin`/`/skill:<name>` | Slash command 为实体 `SlashCommand { help, args: Args::None|Args::Text }`；仅文本开头 `/` + name 才是命令；`/ `、首词含额外 `/`（如 `/etc/hosts`）按普通文本；未知命令/参数错误将原行 `Recalled` 回输入框避免丢输入；Skill 从多根目录发现，`disable-model-invocation` 不进列表 | Rust workspace；命令/技能测试 | **采用**：起始 `/` 精确规则、路径样文本不误判、未知命令明确报错（服务端无输入框，返回可诊断错误而非静默降级）、Skill 目录复用；**不采用**：`Recalled` UI 交互状态 |
| grok-build | `2bdd1d6a63` | 中 | `crates/common/xai-grok-compaction/src/item.rs`、`history/filter.rs`（`<grok_file>` 附件行）；`xai-grok-tools-api/src/slash_commands.rs` | 用户 item 的附件进入历史与压缩时保留 `<grok_file>` 标记；slash command 工具/协议支持 | Rust workspace | **借鉴**：附件历史可追溯与压缩保留；**不采用**：其命令协议细节 |
| deepseek-harness | `e018ed8b99` | 中 | `website/AGENTS.md`、`docs/web-styling.md`、`python/sdk-runtime/README.zh.md`（文件引用链接、技能包） | 文件引用链接展示、技能集合可替换；文档/UI 强调文件引用可点击 | TypeScript/Python monorepo | **借鉴**：保留引用路径元数据供事件/UI 使用；**不采用**：其样式与技能包运行时 |
| qwen-code | `b41dd7011d` | 中 | `CONTRIBUTING.md`（`/review` 内置、`.qwen/skills/verify-pr/`） | 内置命令与项目 Skill 并存，斜杠命令可直接触发项目 Skill | TypeScript | **借鉴**：内置命令与项目 Skill 命名空间并存、冲突优先级需明确；不采用其具体命令集 |
| pi | `a6f957f279` | 中 | `README.md`（skills / prompt templates / packages）；`SECURITY.md`（恶意 skill/extension 不属于信任边界） | 自定义 Prompt 模板与 Skill；明确信任边界文档 | TypeScript | **借鉴**：命令模板与 Skill 分离、信任边界声明；不采用其扩展打包体系 |
| gemini-cli | `65067659da` | 中 | `README.md`（多模态 PDF/图片）；`docs/cli/skills.md` | 多模态输入与 Agent Skills 文档；技能作为专用指令集合 | TypeScript | **借鉴**：多模态能力需模型声明与显式错误；不采用其 UI/命令实现 |
| crush | `815e0190c7` | 中 | `docs/configuration/index.md:322`（`skill-path`）；`internal/workspace/workspace.go`；`docs/advanced/08-secret-redaction.md` | 可配置 Skill 路径；附件文本进入脱敏范围 | Go | **借鉴**：附件内容可能含密钥，日志/错误不得回显正文；不采用其配置格式 |
| cline | `9989d14323` | 中 | `CHANGELOG.md`（`@` 文件提及含空格修复、问题回答附件、`.claude/skills` 发现） | `@` 提及需支持带空格路径；附件跨问答进入模型；兼容 Skills 目录 | TypeScript | **借鉴**：带空格路径解析与附件跨入口一致性；不采用其兼容目录扩展（本项目目录固定） |
| aider | `5dc9490bb3` | 低 | `tests/basic/test_coder.py`（basename 去歧义）；`tests/fixtures/chat-history.md` | 文件提及的 basename 歧义处理；聊天历史中的文件提及 | Python | **借鉴**：路径歧义显式报错；不采用其编辑/仓库映射实现 |
| openhands | `d013c64a6b` | 低 | `AGENTS.md`、`playwright.mock-llm-docker.config.ts`（`.openhands/skills`、`@openhands/extensions`） | 用户/项目 Skill 目录与扩展包 | Python/TS | 仅作为 Skill 目录约定对照；不采用其 runtime/事件流 |
| goose | `bdaead1654` | 低（用户已降权） | `MERGE_FIXES.md`（`is_known_slash_command`）；`crates/goose-acp-types/src/custom_requests.rs`（`builtin://skills/<name>`、项目 Skill 根） | 已知 Slash 命令判定、builtin/project Skill 合成路径 | Rust | 仅作命令名与 Skill 来源对照；按用户要求不作为主要设计依据 |
| system-prompts-leaks | `b805324127` | 非实现参考 | 提示词语料仓库 | 无输入解析实现 | Markdown/JSON | 已检查排除；只可用于提示词风格研究，不参与本轮选型 |

> `references/` 全部 17 个目录均已逐项核对；不相关/低相关项目均写明排除依据，无静默跳过。

## 3. 网络检索记录

`web_search` 工具在本会话不可用；按规则使用 `curl.exe` 直接抓取官方文档、GitHub 公开资料、规范与论文，以下均于 2026-12-31 实际执行。

| 日期 | 查询词/目的 | 来源 URL/文献 | 版本/提交/年份 | 关键结论 | 用于决策 |
|---|---|---|---|---|---|
| 2026-12-31 | Claude Code Skills 官方规范（显式调用、禁用自动调用、参数替换） | `https://code.claude.com/docs/en/skills`（HTTP 200，823,283 B；`slash-commands` 同内容路由） | 在线文档，2026-12-31 抓取 | `/skill-name` 直接调用；`disable-model-invocation: true`；`$ARGUMENTS`/`$N`/`$name`；无占位符追加 `ARGUMENTS: <value>`；命令文件 `.claude/commands/*.md` 合并入 Skills | `$skill` 显式激活与禁用技能语义、命令模板参数替换 |
| 2026-12-31 | Claude Code 内置命令与图片输入 | `https://code.claude.com/docs/en/commands.md`（200，61,527 B）、`https://code.claude.com/docs/en/common-workflows.md`（200，639,109 B） | 在线文档，2026-12-31 抓取 | `/help`、`/compact` 等内置命令；图片可拖拽/粘贴/提供路径 | 内置 `/help`、`/skill`；图片同时支持显式附件与 `@image.png` |
| 2026-12-31 | OpenCode Commands / Attachments / Skills 官方规范 | `https://opencode.ai/docs/commands.md`（200，7,223 B）、`attachments.md`（200，6,546 B）、`skills.md`（200，10,741 B） | 在线文档，2026-12-31 抓取 | 命令 Markdown 模板 + `$ARGUMENTS`/`$N`；嵌套路径成为 `/team/review`；附件支持图片/PDF/文本，20MiB 上限，HTTP/HTTPS URL 不支持；Skill 渐进式加载 | 命令模板参数、嵌套命名思考、文件类型与预算、skills → text → files 顺序 |
| 2026-12-31 | Codex 官方 Skills 文档 | `https://developers.openai.com/codex/skills`、`cli/reference` | 抓取超时（HTTP 000） | 官方站点本次不可达；以本地 `references/codex` 源码与测试为准 | 降级为本地源码证据；`$skill` 语义以 `mentions.rs`/`selection.rs` 为准 |
| 2026-12-31 | AgentScope 官方框架文档（外部框架 #1） | `https://doc.agentscope.io/`（200，28,693 B）、`tutorial/task_agent.html`（200，72,956 B）、`tutorial/task_pipeline.html`（200，59,696 B）；GitHub API 仓库（stars 38,176，pushed 2026-12-29） | v1.0 文档；仓库 main | Msg/MsgHub/SequentialPipeline/FanoutPipeline；Toolkit/MCP/Skill/Hook/Middleware 分层；Agent 消息为多模态内容载体 | 验证输入材料化应在 Agent 调用前完成、Skill 作为指令资源而非执行代码、消息附件属于消息模型 |
| 2026-12-31 | OpenAI Agents SDK Sessions/多模态输入（外部框架 #2） | `https://openai.github.io/openai-agents-python/`（200，79,869 B）、`sessions/`（200，217,701 B） | 在线文档，2026-12-31 抓取 | Sessions 管理历史与输入合并；Run 输入支持多模态内容列表；Session SQLite/异步实现可插拔 | 验证“输入规范化 + 会话持久化分离”；本项目把解析放在 Core，持久化仍走既有消息/Inbox 事务 |
| 2026-12-31 | PydanticAI Multimodal Input / Message History（外部框架 #3） | `https://ai.pydantic.dev/`（200，219,045 B）、`message-history/`（200，458,085 B） | 在线文档，2026-12-31 抓取 | `UserContent` 可为文本或多模态（`ImageUrl`/`BinaryContent`）；相邻用户内容聚合为单个 UserPromptPart；消息历史支持排队/合并 | 验证 skills → text → attachments 合并为一条用户消息，而不是拆分多条消息 |
| 2026-12-31 | LangGraph / AutoGen 候选检查 | `https://langchain-ai.github.io/langgraph/`（仅 757 B 重定向页） | 无有效正文 | 本次未取得有效设计证据，记录为“候选已检查、未用于结论” | 不引用模型记忆补充；外部对比采用上述 3 个有效框架 |
| 2026-12-31 | Agent Skills 开放标准 | `https://agentskills.io/specification`（200，249,300 B） | 开放规范，2026-12-31 抓取 | `SKILL.md` frontmatter：name/description/license/compatibility/metadata/allowed-tools 等；渐进式披露 | 复用现有 `agent-skills 0.4` 与 `SkillCatalog`，不自行解析 frontmatter |
| 2026-12-31 | OWASP LLM01 Prompt Injection | `https://genai.owasp.org/llmrisk/llm01-prompt-injection/`（200，332,562 B） | OWASP GenAI Security，2025 | 直接与**间接**提示注入：文件/网页等外部内容可携带改变模型行为的指令 | 文件/技能内容不二次扫描引用；正文用显式边界块包裹；工具仍受策略/审批/沙箱约束 |
| 2026-12-31 | ReAct 理论基础 | `https://arxiv.org/abs/2210.03629`（200，44,231 B） | Yao et al., 2022 | 推理-行动-观察交替；观察进入后续决策 | 文件/技能内容作为 observation 上下文注入，不改变状态机步骤语义 |
| 2026-12-31 | CoALA 认知架构 | `https://arxiv.org/abs/2309.02427`（200，41,349 B） | Sumers et al., 2023 | 工作记忆/长期记忆/行动空间正交 | 输入材料化属于工作记忆装配前置，不写入长期记忆；压缩后仍由消息历史保存 |

## 4. 外部 Agent 框架对比

| 框架/项目 | 版本/提交 | 架构与机制 | 依赖/组件 | 优势 | 代价/风险 | 对 OpenCreative 的适配性 |
|---|---|---|---|---|---|---|
| AgentScope | 官方 v1.0 文档 + GitHub `main`（2026-12-29 推送）；`agentscope-ai/agentscope` | `Msg` 统一消息 + `MsgHub`/Pipeline 编排；Toolkit/MCP/Skill/Hook/Middleware 分层；Skill 为指令资源 | Python 运行时 | 多模态消息与 Skill 资源分层清晰；框架规模大、生态完整 | Python 运行时无法嵌入 Rust Core；抽象偏重多 Agent 编排 | 高（设计层）：借鉴消息材料化与 Skill 指令化；不引入运行时 |
| OpenAI Agents SDK | 官方文档（Sessions 200） | `Run` 输入为内容块列表；Sessions 负责历史合并；可替换 session 存储 | Python SDK | 会话与输入规范化边界清晰；多模态内容类型明确 | 无本地文件 `@`/命令模板约定；不提供 Rust 实现 | 中高：验证输入→消息合并边界；不照搬 API |
| PydanticAI | 官方文档（message-history 200） | `UserContent` 文本/二进制/URL 多模态；相邻用户内容合并；消息历史排队 | Python 类型系统 | 多模态内容与消息历史关系明确；类型约束强 | 无 REPL 式 `@`/`/` 解析；不提供 Rust 组件 | 中高：验证附件与文本合并为单条用户消息；不引入依赖 |
| rig-core | 本地 `96958b725c` | 本地 Agent 状态机 + SlashCommand 实体 + SkillsPlugin；起始 `/` 精确匹配并保留普通路径文本 | Rust workspace | 与项目 Rust/Ports&Adapters 谱系最匹配；命令歧义规则成熟 | 不提供文件 `@` 内容材料化与多模态附件装配 | 高：直接借鉴命令起始判定与 Skill 发现；实现使用本项目类型 |

## 5. 理论基础、论文与标准映射

| 论文/标准/报告 | 作者/机构/年份 | 核心结论 | 落地映射 | 不适用边界 |
|---|---|---|---|---|
| ReAct（arXiv:2210.03629） | Yao et al., 2022 | 推理与行动交替，观察影响下一步 | `@file` 文本/图片与 Skill 指令作为用户消息中的观测上下文，进入既有模型步，不新增状态机跃迁 | 不规定输入语法、预算或安全边界 |
| CoALA（arXiv:2309.02427） | Sumers et al., 2023 | 工作记忆、长期记忆与行动空间分层 | 解析物化在 Turn 启动前完成，作为工作记忆输入；不直接写记忆库，压缩后可凭消息历史恢复 | 非工程规范，不规定具体数据结构 |
| OWASP LLM01 Prompt Injection | OWASP GenAI Security, 2025 | 外部文件/网页内容可间接注入模型 | 文件/Skill 内容以 `<file>`/`<skill>` 边界注入；禁止对展开后的 Skill/文件正文再次扫描 `@`/`$`；工具调用继续走策略/审批/沙箱 | 边界标签不是强制隔离；不能替代权限与沙箱 |
| Agent Skills Specification | Agent Skills 社区规范 | `SKILL.md` 元数据与渐进式披露 | 复用 `agent-skills 0.4` + 现有 `SkillCatalog`，显式 `$skill` 只加载一次正文并激活 `ActiveSkillScope` | 不定义 `@file` 与斜杠命令语法 |

## 6. 候选开源组件成熟度矩阵

| 候选 | 版本 | 许可证 | stars/下载量/生产采用 | 最近 release/commit | 维护与安全 | 功能/协议覆盖 | 测试/文档 | 适配性 | 结论 |
|---|---|---|---|---|---|---|---|---|---|
| `agent-skills`（已用） | `0.4`（workspace 锁定） | 见 lock/MIT 兼容 | 现网 Skill 目录解析依赖；本项目已采用 | 随 workspace 锁定 | 活跃生态标准实现 | `SKILL.md` frontmatter、allowed-tools、metadata、资源目录 | 完整 | 已在 `SkillCatalog` 使用 | **继续复用**：不自行解析 Skill frontmatter |
| `serde_yml`（已用） | workspace 锁定 | MIT/Apache-2.0 | Rust 社区常用 YAML 解析；项目已用于 Skill 扩展 | 随 workspace 锁定 | 活跃 | 命令 frontmatter `description` 解析 | 有测试 | 已在依赖树中 | **继续复用** |
| `base64`（已用直接依赖） | `0.22.1` | MIT/Apache-2.0 | Rust 事实标准，crates.io 高下载 | 稳定 | 广泛审计 | 图片/PDF 附件编码 | 完整 | 已在 `read_file` 使用 | **继续复用** |
| `regex`（已用） | `1.13.2` | MIT/Apache-2.0 | 事实标准正则库 | 活跃 | 安全维护 | 可用于简单匹配，但不支持 lookbehind 且需自行处理代码围栏 | 完整 | 已在依赖树 | **不用于主扫描**：手写单遍扫描器更易处理 UTF-8 字节边界、代码围栏与引号路径；仅测试/常量可用 |
| `shell-words` | `1.1.1`（lock 传递依赖） | MIT/Apache-2.0 | 213M 下载 | 2025-12-10 | 稳定 | POSIX shell 分词；会引入 shell 转义语义，不保留 `[Image N]` 占位符 | 有测试 | 语法与命令模板需求不匹配 | **不采用**：采用与 OpenCode `parseArguments` 等价的小型引号感知分词（领域胶水，非通用 shell 解析） |
| `shlex` | `2.0.1`（lock 传递依赖） | MIT/Apache-2.0 | 高下载 | 稳定 | 稳定 | 同上 | 有测试 | 同上 | **不采用**：同上 |
| `pulldown-cmark` / Markdown AST | 未锁定 | MIT | 高下载 | 活跃 | 活跃 | 解析 Markdown 命令文件 | 完整 | 命令文件只需 frontmatter + 原样模板正文，无需 AST | **不采用**：增加依赖但无收益 |
| 自研 `prompt_input` 解析/装配 | 本批新增 | 项目许可 | — | — | 仅领域规则 | `@`/`$`/`/` 语法与工作区材料化、预算与安全边界 | 需完整单测/集成测试 | 属于本项目产品语义，无 drop-in crate | **自研边界**：只做语法扫描、预算编排与端口适配；Skill 解析、路径安全、附件编码、Provider 多模态均复用现有实现 |

**复用/自研边界**：不新增第三方依赖。解析器仅负责本项目特有的提示词语法与工作区材料化策略；路径安全复用 `tools::support::resolve_workspace_path`，图片/PDF 识别复用 `read_file` 的媒体类型逻辑，Skill 加载复用 `SkillCatalog` + `agent-skills`，命令 frontmatter 复用 `serde_yml`，附件编码复用 `base64`，IO 复用 `WorkspaceFs` 端口。

## 7. 方案对比与推荐

### 7.1 备选方案

1. **方案 A（推荐）**：在 `oc-core::harness::prompt_input` 新增端口 `PromptInputResolver` 与默认实现；解析用户文本中的 `@file`/`$skill`/起始 `/command`，在 `start_turn` 的 `submit_user_prompts`（覆盖 direct/Inbox）与 `deliver_boundary_steers` 统一材料化；头像/PDF 复用现有 `MessageAttachment`；显式 Skill 激活复用 `ActiveSkillScope`；命令支持内置 `/help`、`/skill` 与 `.opencreative/commands/*.md` 模板；11 项预算配置进入配置中心。
2. 方案 B：仅在 TUI/桌面客户端解析并转换为结构化附件。
   - 收益：服务端改动小；代价：CLI/SDK/Inbox/steer/恢复路径语义不一致，客户端需重复实现路径安全与 Skill 解析；不采用。
3. 方案 C：扩展 `oc-protocol` 为完整结构化 `PromptInput`（`files`/`skills`/`agents`/`mentions`，类似 OpenCode Schema），服务端只接受结构化输入。
   - 收益：客户端芯片可携带精确路径/范围；代价：协议/schema 大改、cassette 与多客户端升级成本高、仍需服务端解析文本兼容（用户会输入纯文本），本轮超出范围；不采用（保留为后续客户端芯片化扩展）。

### 7.2 推荐方案

- 推荐并实施：**方案 A**。
- 理由：
  - 解析在 Core 单点完成，direct/Inbox/steer/CLI/SDK 行为一致；
  - 复用现有附件、Skill、路径安全与 Provider 多模态能力，不重复造轮子；
  - 预算与开关全部进入配置中心，符合 `AGENTS.md` 第 6、9、10 节；
  - 不改公共协议与默认工具 schema，避免破坏 cassette 与既有客户端。
- 默认选择/配置：
  - `prompt_input.enabled=true`、`prompt_input.commands_enabled=true`；
  - `prompt_input.max_file_mentions=16`、`max_file_bytes=65536`、`max_total_bytes=262144`、`max_attachment_bytes=10485760`、`max_attachments=16`；
  - `prompt_input.max_skill_mentions=4`、`max_skill_chars=16000`；
  - `prompt_input.max_command_args_chars=4000`、`max_list_entries=200`。
- 自研边界：仅提示词语法扫描、命令模板参数替换、预算/去重/装配与 `WorkspaceFs`/`SkillCatalog`/`CommandCatalog` 端口适配；不自行实现 YAML/Skill 标准解析、base64、路径 canonical 化、Provider 多模态、Markdown 解析框架或 shell 执行。
- 明确不做：客户端芯片结构化协议（方案 C）、`@server:uri` MCP 资源提及、`@agent-` 子代理提及、命令内 `!shell` 执行、图片缩放、HTTP(S) URL 附件。

## 8. 用户确认

- 确认方式：本会话 Default 模式下无可用选项式 ask-user-question 工具；用户在需求中明确要求“按规范 research claude code、codex、opencode、minimax、rig-core 等 agent 的实现方案然后再实施”。按规则记录无法询问原因与用户明确实施指令，采用推荐方案 A；调研/设计/ADR 全部留痕，若后续用户选择 B/C 再修订。
- 关联 ADR/RFC：`docs/adr/0045-prompt-input-mentions-commands-skills.md`。

## 9. 自我否定批评

1. **“只写一个文本解析器够不够？”** 不够。解析若不接入 `start_turn`/`submit_user_prompts`/`deliver_boundary_steers`，Inbox 与 steer 会绕过，形成两套语义。因此本次必须贯通 direct、Inbox 批次与 steer 边界，并把显式 Skill 激活带入 `LoopState.active_skills`。
2. **“Skill 正文中的 `@file` 要不要继续展开？”** 不能。远程/MCP/项目 Skill 与仓库文件属于不可信内容（OWASP 间接注入、OpenClaude 明确防护）；只扫描用户原文与用户命令参数，Skill/文件正文不再扫描，防止内容诱导读取额外文件。
3. **“自定义命令正文里的 `@file` 算不算用户意图？”** 命令文件与 `AGENTS.md` 同属项目指令信任层；可扫描，但路径严格限制在工作区内且受预算约束，不执行 shell、不读取工作区外路径。该权衡写入设计文档。
4. **“未知命令静默当文本是否更友好？”** rig 用 `Recalled` 回输入框避免丢输入；服务端没有输入框，静默降级会让用户误以为执行了命令。因此未知 `/command` 返回明确错误，`/etc/hosts` 等首词含额外 `/` 的路径仍按普通文本。
5. **“多模态附件是否重复造轮子？”** 否。图片/PDF 仅转为既有 `MessageAttachment`，复用三协议映射、消息持久化与上下文投影；只补 `@image.png`/`@doc.pdf` 的文件发现与大小限制。
6. **“代码块里的 `@`/`$` 是否应展开？”** 不应。用户在代码围栏/行内代码中展示示例时，展开会破坏文本并误读文件；解析器跳过代码区，并支持反斜杠转义。
7. **“是否会让默认工具/系统提示/cassette 失配？”** 不新增工具、不修改默认系统提示与工具 schema；仅在既有用户消息文本/附件上变化，且默认关闭时零变化。

## 10. 实现边界、风险与不采纳项

- 目标/非目标：
  - 目标：统一 `@file`/`$skill`/`/command` 解析与材料化；覆盖 direct/Inbox/steer；显式 Skill 激活；配置中心 11 项配置与校验；路径/大小/数量预算；完整测试与文档。
  - 非目标：结构化 PromptInput 协议、MCP 资源提及、`@agent` 提及、命令 shell 执行、图片 resize、HTTP URL 附件、客户端 UI。
- 端口/适配器与模块边界：
  - `PromptInputResolver`（领域端口）由 `DefaultPromptInputResolver` 实现；依赖 `SkillCatalog`、`CommandCatalog`、`WorkspaceFs` 三个端口；IO 在 `spawn_blocking` 中执行，不阻塞 Tokio worker。
  - 配置经 `HarnessSettings.prompt_input` 传入，解析器不读取全局单例；`PromptInputError` 经 `HarnessError::PromptInput` 映射为稳定失败码，RPC 返回 `INVALID_PARAMS` 可读错误。
- 失败/取消/恢复/并发/安全风险：
  - 路径逃逸/绝对路径越界由 `resolve_workspace_path` 拒绝；符号链接越界同样拒绝。
  - 单文件/总文本字节、附件字节、文件数、附件总数、Skill 数/字符数、命令参数长度均 fail closed；超限返回明确错误。
  - `MessageAttachment.validate` 仍在校验阶段执行；不把 base64 或文件内容写入日志/错误。
  - 解析在 turn 启动前完成；Inbox 投递与 steer 使用同一解析器；解析失败不写入用户消息、不将 Inbox 标为 delivered。
  - Goal 续跑等内部合成提示不启用输入解析，避免不可信 objective 触发二次读取；直接用户/Inbox/steer 启用。
  - 解析器无共享可变状态、可并发调用；文件读取在 `spawn_blocking`，受超时/取消由上层 turn 控制（取消在解析完成后检查）。
- 不采纳项：
  - 不在客户端解析（方案 B）；不引入完整结构化协议（方案 C）；不实现 `@server:uri`/`@agent-`/`!` shell 命令；不新增图像处理、Markdown AST、shell 解析或新 crate；不复制参考项目源码。

## 11. 验收与回归计划

- 验收标准：
  1. 文本 `@file`/`@"path with spaces"`/`@path#Lx-Ly` 可在工作区内展开：文本以内联 `<file>` 块进入用户消息，图片/PDF 进入 `MessageAttachment` 并在 Provider 请求中出现对应多模态内容块；越界/缺失/二进制/超限返回明确错误。
  2. `$skill` 与 `/skill <name> [args]` 加载技能正文、放入 `<skill>` 块、激活 `ActiveSkillScope`（模型覆盖 + 工具白名单）；`disable-model-invocation` 技能可被用户显式调用；未知 `$name` 保持原文本。
  3. `/command`：起始 `/` 精确识别；`/etc/hosts` 不当命令；未知命令明确报错；自定义 `.opencreative/commands/*.md` 支持 `$ARGUMENTS`/`$1..$9` 与嵌套 `team:review` 映射；`/help` 列出命令与技能。
  4. direct、Inbox 批次、steer 边界三条路径都经过解析；Goal 续跑不二次解析；Hook 看到解析后的文本/附件计数。
  5. 11 项 `prompt_input.*` 配置在 baseline 种子中可读、非法值被拒绝、热重载后新 turn 生效。
  6. 现有全部测试、`cargo xtask schema --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo xtask check` 通过；cassette 不变。
- 测试层级与失败路径：
  - `src/testing/prompt_input/` 白盒单测：解析命令/提及/代码围栏/参数模板/边界；
  - `tests/multimodal_prompt_input.rs` 集成测试：文件与图片 `@` 展开、行范围、Skill 激活与禁用技能、自定义命令、`/help`、路径逃逸/超限失败、Inbox 路径、用户显式附件与 `@image` 合并；
  - `tests/config_center.rs` 或新增配置测试：新配置默认值/约束/校验。
- 可观测指标与回滚方案：新增输入解析失败码 `prompt_input_error` 与日志只记录错误分类/路径/限制；按提交粒度回退，默认 `prompt_input.enabled=false` 可关闭全部展开并保持原始 prompt/attachments 行为。
