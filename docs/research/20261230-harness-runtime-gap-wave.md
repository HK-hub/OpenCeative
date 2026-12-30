# 调研与决策：Harness 运行时深度差距审计与补齐（Wave 4）

- 日期：2026-12-30
- 关联设计：`docs/design/harness/22-Harness运行时差距补齐.md`
- 关联 ADR：`docs/adr/0031-harness-runtime-gap-wave.md`
- 关联规则：`AGENTS.md` 第 9、10 节、`docs/rules/reference-research.md`
- 用户要求：继续深入优化每一个 Harness 工程模块、框架、组件与细节；调研当前与其他 Agent 的差距并补齐实现。

## 1. 问题与约束

- 审计范围：逐项核对 `crates/oc-core/src/harness/` 全部模块（driver/tools/tool_executor/policy/approval/context/compaction/memory/skills/mcp/subagent/background/cron/team/worktree/question/provider/recovery/budget/prompts/session_scope/settings/execution/terminal/web/credentials/goal/eval）与 `oc-protocol`/`oc-cli`/持久化/RPC 的联动，对照主流 Agent（Claude Code、Codex、OpenCode、Grok Build、Qwen Code、OpenClaw 等）的实际行为与源码。
- 本批确认的 6 个可验证差距/缺陷（均可在本仓复现）：
  1. **工具白名单/禁用态在调用期处理不一致**：`driver/model_step.rs` 在模型返回工具调用后先校验 `effective_allowed_tools`，不在白名单时直接返回 `HarnessError::ToolNotAllowed` 终止整轮 turn；与 Claude Code/Codex/OpenCode 把拒绝作为工具错误结果回传模型、turn 继续的行为不一致。同时 `question.enabled=false` 仅影响可见性过滤，`AskUserQuestionTool` 仍在注册表并可被执行（`assembly/tools.rs` 始终注入 `question` 依赖）；`goal.enabled=false` 依赖“未注册”间接拒绝；子代理目标工具守卫只在工具实现内执行，执行器层没有统一拒绝。
  2. **空响应纠正恢复路径未接线**：`recovery` 子系统已定义 `FailureKind::EmptyResponse`、`RecoveryReason::EmptyResponseRetry`、`RecoveryAction::ContinueOutput { prompt: EMPTY_RESPONSE_PROMPT }`、`RecoveryState::empty_retries` 与 `apply_model_recovery` 的 `record_empty_retry()`，但 `driver/model_step.rs` 在 `complete_model` 返回 `Ok` 后直接 `finish_text_response`，其 `Err(HarnessError::EmptyModelResponse)` 未进入恢复决策循环。实际效果是空响应直接失败（空响应纠正成为死代码），与设计文档 `15-错误处理与恢复.md` 和既有 `docs/research/20261229-error-recovery.md` 的承诺不符。
  3. **缺少用户级全局指令加载**：`context/instructions.rs` 只从工作区向上扫描 `AGENTS.override.md / AGENTS.md / CLAUDE.md`（最多 8 层），未加载用户主目录级指令。Codex `agents_md.rs` 显式组装 user-level instructions（`LoadedAgentsMd::new_user`/`user_instructions`），Claude Code 加载 `~/.claude/CLAUDE.md`（CHANGELOG:517/705），OpenCode `config/plugin/instruction.ts:50-55` 加载全局 `AGENTS.md` 并以 `~/.claude/CLAUDE.md` 兜底。
  4. **嵌套配置段 overlay 粒度过粗**：`session_scope/overlay.rs` 对顶层字段逐个比较 `resolved != default`，但 `goal/subagent/team/...` 等嵌套设置结构作为整体覆盖；当基线（程序化 `HarnessSettings`/`SettingsOverrides`）对某子字段有自定义值，而配置中心仅覆盖同一嵌套段的另一子字段时，整段被替换，基线子字段丢失（在 `goal_config` 测试中已实际触发：base `goal.auto_continue=false` + 项目覆盖 `goal.max_turns=6` 会导致 `auto_continue` 被重置为 `true`）。这与 `AGENTS.md` 第 6.3 条“配置作用域解析结果向下游传递、禁止静默修正”不符。
  5. **权限策略未读取会话作用域设置**：`policy/permission.rs` 始终读取 `SettingsProvider` 的全局快照，`ToolExecutor` 虽已在请求中携带本 turn 解析后的会话作用域设置（`ToolExecutionRequest.settings`），但未注入 `PolicyInput`；项目/模式/会话级的 `permission.mode`/`permission.rules` 覆盖对实际策略评估不生效（与 `AGENTS.md` 第 6.3 条、第 7 节权限作用域要求不符，属于安全边界缺陷）。
  6. **工具结果治理未读取会话作用域上限**：`DefaultToolResultPolicy::live` 每次读取全局 `SettingsProvider` 的 `max_tool_output_chars`，项目/会话级覆盖不生效；`ToolExecutionRequest.settings` 未被用于结果截断。
- 约束：不新增第三方依赖；不改变 `PROTOCOL_VERSION=0.1.0`；开发期不保留兼容别名；新增/修改行为必须补确定性测试；遵循文件/函数规模、中文注释、无魔法字符串等规则。

## 2. 本地参考 Agent 全量调研

快照日期：2026-12-30（提交号由 `git -C references/<name> rev-parse --short HEAD` 核对）。

| 项目 | 提交号 | 相关性 | 证据路径 | 设计模式/算法/行为 | 可借鉴与不适用项 |
|---|---|---|---|---|---|
| claude-code | `ff48a07` | 高 | `CHANGELOG.md:4070`（`permissions.denyInsteadOfPrompting`：被拒绝的工具调用“the turn continues”）、`:517/:705`（`~/.claude/CLAUDE.md` 加载与 `CLAUDE_CONFIG_DIR` 语义）、`:573`（子代理继承当前目录 `CLAUDE.md`/`AGENTS.md`）、`CHANGELOG.md` 多处 `CLAUDE.md` 修复 | 权限拒绝作为工具结果返回、turn 继续；用户级 `~/.claude/CLAUDE.md` + 项目级 `CLAUDE.md` 分层；子目录指令按会话/目录加载；`permissions.denyInsteadOfPrompting` 保证自动拒绝仍继续执行 | **采用**：工具拒绝作为可恢复错误、用户级全局指令优先加载、嵌套配置按字段覆盖。不采用：`CLAUDE_CONFIG_DIR` 专有目录语义、子目录按需动态加载（本项目工作区祖先链已覆盖常见场景，列入后续） |
| codex | `c38deaa` | 高 | `codex-rs/core/src/agents_md.rs:1-57,417-450,649-660`（`DEFAULT_AGENTS_MD_FILENAME="AGENTS.md"`、`LOCAL_AGENTS_MD_FILENAME="AGENTS.override.md"`、`LoadedAgentsMd::user_instructions`/`new_user`、user+project 拼接）、`codex-rs/core/src/tools/handlers/plan.rs:86-90`（Plan 模式下 `update_plan` 返回 `FunctionCallError::RespondToModel`，不终止 turn）、`codex-rs/protocol` 工具错误模型 | 用户级 AGENTS.md + 项目根到 cwd 的 AGENTS.md 分层；`AGENTS.override.md` 覆盖同级 `AGENTS.md`；工具禁用/不允许通过 `RespondToModel` 让模型恢复 | **采用**：用户级全局指令 + `AGENTS.override.md` 覆盖优先级 + 字节预算；工具拒绝走可恢复错误。不采用：项目根标记（`.git`）停止上溯、多环境 exec-server 并发发现（本项目无远端执行环境） |
| opencode | `b12e47f1` | 高 | `packages/core/src/config/plugin/instruction.ts:50-55`（全局 `AGENTS.md` + `~/.claude/CLAUDE.md` 兜底）、`packages/core/src/tool/plugin/question.ts:71`（`Permission denied: question` 以 `ToolFailure` 返回）、`packages/core/src/tool/plugin/subagent.ts:110` | 全局指令与项目指令分层加载；工具权限失败返回 `ToolFailure` 给模型而非中断循环 | **采用**：全局 `AGENTS.md` 语义、工具权限错误回传模型。不采用：TS 插件系统与远程 workspace 指令懒加载 |
| grok-build | `2bdd1d6` | 中 | `crates/codegen/xai-grok-shell/src/session/`（会话工具错误处理）、`crates/common/xai-tool-runtime` | 工具错误统一映射为模型可见结果；会话级上下文组装 | 采用：错误即结果、会话上下文分层思路；不适用：其 ACP/会话实现细节 |
| qwen-code | `b41dd701` | 中 | `packages/core/src/core/baseLlmClient.ts:726-729`（空响应错误处理）、`packages/core/src/core/anthropicContentGenerator/converter.test.ts:318`（空响应仍产生 tool_result） | 空响应被视为可诊断错误并参与重试/恢复；空响应保护 | 采用：空响应可恢复/可诊断的语义；本项目的 `EMPTY_RESPONSE_PROMPT` 重试与之同向 |
| openclaude | `02223d9` | 中 | `src/utils/toolErrors.ts` + `src/utils/test/toolErrors.test.ts`（工具错误统一格式化）、`src/memdir/*`（记忆目录与 `CLAUDE.md` 安全） | 工具错误统一格式化回传模型；指令/记忆文件安全读取 | 采用：工具拒绝错误格式清晰可诊断；不适用：其记忆目录结构 |
| deepseek-harness | `e018ed8b` | 中 | `packages/tool-*`、`packages/agent-loop`（工具错误回传与 turn 继续）、`packages/goal/*` | 工具失败不终止 turn；会话级状态/配置分层 | 采用：工具失败可恢复；不适用：Cordis 作用域模型 |
| minimax-code | `83d6ef8` | 中 | `packages/agent-modules/goal/*`、运行时工具错误处理 | 工具错误反馈给模型并继续 | 采用：错误结果语义；不适用：其云侧模块 |
| rig | `96958b7` | 中 | `crates/rig-core/src/`（工具错误 `ToolError` 回传模型）、`corpus/base/src/session_goal.rs`、`hooks/` | 工具错误模型可见、配置构建器 | 采用：错误即工具结果、配置构建模式；不适用：Bevy ECS |
| pi | `a6f957f` | 低 | `packages/durable`、`apps/p2` | 未发现与本批 4 项直接对应的专用实现 | 已检查排除（无直接证据） |
| crush | `815e019` | 低 | `internal/tools`、`internal/config` | 工具执行错误回传；配置合并 | 已检查排除（未发现全局指令/空响应专项实现） |
| cline | `9989d14` | 低 | `sdk/packages/core` 检索 | 未发现用户级指令文件/空响应专项 | 已检查排除 |
| gemini-cli | `6506765` | 低 | `packages/core/src` 检索 | 指令加载（GEMINI.md）与工具错误处理 | 仅作对照（GEMINI.md 层级思路与 AGENTS.md 类似），不采用其专有文件名 |
| aider | `5dc9490` | 低 | `aider/` 检索 | 无对应 4 项实现 | 已检查排除 |
| goose | `bdaead1` | 低 | `crates/goose` 检索 | 无对应 4 项实现 | 已检查排除（用户已降权） |
| openhands | `d013c64` | 低 | 快照为前端/集成层 | 未发现对应实现 | 已检查排除 |
| system-prompts-leaks | `b805324` | 中 | 系统提示词语料 | 可参考工具拒绝/空响应提示词措辞 | 仅作提示词语料，不复制正文 |

## 3. 网络检索记录

检索日期均为 2026-12-30。`web_search` 工具不可用；使用 `Invoke-WebRequest` / `curl.exe` 抓取并记录状态。

| 日期 | 查询词/目的 | 来源 URL | 版本/年份 | 关键结论 | 用于决策 |
|---|---|---|---|---|---|
| 2026-12-30 | Claude Code 记忆文件文档（用户级 CLAUDE.md） | `https://code.claude.com/docs/en/memory` | 官网当前版 | 本次 TLS 抓取失败（EOF/0 bytes）；改以本地 `references/claude-code/CHANGELOG.md:517,705` 与 `references/opencode/.../instruction.ts:55` 交叉验证 `~/.claude/CLAUDE.md` 全局加载事实 | 记录网络限制；以本地源码/变更记录为准 |
| 2026-12-30 | Codex AGENTS.md 官方指南 | `https://developers.openai.com/codex/guides/agents-md` | 官网当前版 | 本次 TLS 抓取失败（EOF/0 bytes）；以本地 `references/codex/codex-rs/core/src/agents_md.rs:1-57,417-450` 源码为准（user-level + project-level 拼接、override 文件名） | 记录网络限制；本地源码是直接证据 |
| 2026-12-30 | ReAct 理论（工具结果回传与下一步决策） | `https://arxiv.org/abs/2210.03629`（HTTP 200） | Yao et al., 2022 | 工具观察作为下一步推理输入，失败/拒绝也是观察 | 工具拒绝与空响应纠正都以工具/用户观察反馈给模型 |
| 2026-12-30 | Reflexion 语言反馈 | `https://arxiv.org/abs/2303.11366`（HTTP 200） | Shinn et al., 2023 | 有界语言化反馈可改善重试 | 空响应仅重试一次并附明确提示，避免无限循环 |
| 2026-12-30 | CoALA 认知架构 | `https://arxiv.org/abs/2309.02427`（HTTP 200） | Sumers et al., 2023 | 工作记忆与程序性记忆分离 | 指令文件分层（全局/项目）作为工作记忆前置；工具失败反馈进入轨迹 |
| 2026-12-30 | AI Agents That Matter | `https://arxiv.org/abs/2407.01502`（HTTP 200） | Kapoor et al., 2024 | 成本/可复现性/错误处理是核心指标 | 空响应重试有界、工具拒绝不浪费整轮 token、配置覆盖可预测 |
| 2026-12-30 | 外部框架 README（AgentScope / LangGraph / OpenAI Agents SDK / PydanticAI） | `https://raw.githubusercontent.com/{agentscope-ai/agentscope,langchain-ai/langgraph,openai/openai-agents-python,pydantic/pydantic-ai}/main/README.md`（均 HTTP 200） | main 分支 | LangGraph 强调 checkpoint/interrupt 恢复；OpenAI Agents SDK Runner 对工具错误回传；PydanticAI 强调 usage limits 与 durable execution；AgentScope SOP/Toolkit 分层 | 验证“错误作为观察、预算有界、指令分层”的主流方向 |

## 4. 外部 Agent 框架对比

| 框架/项目 | 版本/提交 | 相关机制 | 对 OpenCreative 的适配性 |
|---|---|---|---|
| rig-core | 本地 `96958b7` | `ToolError` 返回模型、可组合配置构建器、hooks | 高：工具错误语义与配置构建一致；本批直接对齐 |
| AgentScope | main README（2026-12-30 抓取） | Toolkit/Tool Group、SOP、上下文压缩与记忆分层 | 中：验证指令/上下文分层；不引入 Python 运行时 |
| LangGraph | main README（2026-12-30 抓取） | 图状态机 + checkpoint + interrupt | 中：验证失败/恢复状态需可持久化；本项目已有 RunSnapshot/事件 |
| OpenAI Agents SDK | main README（2026-12-30 抓取） | Runner 循环、guardrail/工具错误 | 中：工具失败应回传模型而非直接终止；与 G1 同向 |
| PydanticAI | main README（2026-12-30 抓取） | usage limits、durable execution、retry | 中：空响应重试有界与预算控制；与 G2 同向 |
| Semantic Kernel / AutoGen(MAF) / Mastra / CrewAI / LlamaIndex / Haystack | main README（2026-12-30 抓取） | 插件/多 Agent/RAG 方向 | 低/排除：与本批 4 项运行时差距无直接对应实现 |

## 5. 理论基础、论文与标准映射

| 论文/标准/报告 | 作者/机构/年份 | 核心结论 | 落地映射 | 不适用边界 |
|---|---|---|---|---|
| ReAct（arXiv:2210.03629） | Yao et al., 2022 | 观察驱动下一步行动 | 工具白名单拒绝与空响应提示作为观察返回模型，不直接终止循环 | 不规定错误分类/重试上限 |
| Reflexion（arXiv:2303.11366） | Shinn et al., 2023 | 有界语言反馈改善重试 | 空响应仅重试一次并附 `EMPTY_RESPONSE_PROMPT` | 不做无限自我反思 |
| CoALA（arXiv:2309.02427） | Sumers et al., 2023 | 工作记忆/程序性记忆分层 | 全局+项目指令分层进入系统上下文；配置分层解析 | 认知概念非工程规范 |
| AI Agents That Matter（arXiv:2407.01502） | Kapoor et al., 2024 | 成本、可复现性、错误处理 | 拒绝调用不终止整轮避免浪费；空响应有界重试；配置覆盖按字段可预测 | 不提供具体阈值 |
| AGENTS.md / Agent Skills 生态规范 | 社区，2026 | 仓库约定文件、目录层级 | 用户级 `~/.opencreative` + 仓库祖先链 + override 文件名 | 规范未规定用户级全局文件的具体路径，本项目沿用 `.opencreative` 目录约定 |
| JSON Merge Patch（RFC 7386） | IETF, 2014 | 对象按字段递归合并语义 | `session_scope` overlay 采用按字段深度差分叠加，保留未覆盖基线字段 | 本项目仅做“显式偏离默认值”的差分，不实现 null 删除语义 |

## 6. 候选开源组件成熟度矩阵

本批无需新增依赖，全部复用现有基础设施：

| 候选/现有组件 | 版本 | 许可证 | 采用情况 | 结论 |
|---|---|---|---|---|
| `serde` / `serde_json` | workspace 固定 1.x | MIT OR Apache-2.0 | 全仓配置/协议/事件序列化事实标准；本批用于 overlay 深度差分 | 复用（无新增） |
| `oc-core` 现有 `ToolExecutor`/`RecoveryPolicy`/`FileProjectInstructionsLoader`/`ConfigScopeResolver` | 仓库内 | MIT | 均已具备端口/适配器与测试基础设施 | 在既有端口内补齐逻辑，不引入新抽象 |
| 用户级指令加载库（`ignore`/`walkdir` 等） | — | — | 仅需向上/主目录单文件查找，无需目录遍历库 | 复用 `std::fs`（与现有 `instructions.rs` 一致），不引入新 crate |
| 配置差分库（`json-patch` 等） | — | — | 仅需“默认值差分 + 对象递归覆盖”~40 行纯函数，引入 RFC6902 补丁库过重 | 自研纯函数（领域规则），已记录替代方案 |

## 7. 方案对比与推荐

### 7.1 备选方案

1. **方案 A（推荐）：四项跨模块运行时补齐**
   - G1 工具调用期白名单/禁用态统一拒绝（可恢复工具错误）+ 移除整轮硬失败 + `ask_user_question` 禁用时不注册 + 执行器配置守卫；
   - G2 空响应纠正恢复接线（`FailureKind::EmptyResponse` → `EMPTY_RESPONSE_PROMPT` 一次重试，再失败返回 `empty_model_response`）；
   - G3 用户级全局指令 `~/.opencreative/{AGENTS.override.md,AGENTS.md,CLAUDE.md}` 优先加载（去重、预算、缓存指纹、热感知）；
   - G4 嵌套配置段按字段深度 overlay（修复基线自定义子字段被整段覆盖）；
   - G5 权限策略注入并读取本 turn 会话作用域设置快照（`PolicyInput.settings`），使 `permission.mode`/`permission.rules` 的 project/mode/session 覆盖生效；
   - G6 工具结果治理按本 turn 会话作用域 `max_tool_output_chars` 截断（`ToolResultPolicy::apply_with_limit`，默认实现回退 `apply` 保持自定义策略兼容）。
   - 收益：直接修复审计发现的真实行为缺陷/死代码/配置优先级缺陷，提升与 Claude Code/Codex/OpenCode 的行为一致性；跨 driver/tool_executor/context/session_scope 四个核心模块。
   - 成本/风险：需新增/调整测试与文档；G1 改变工具越权时的 turn 终态（从失败变为工具错误+继续），需确认既有测试无依赖（已核对无）。
2. **方案 B：仅修 G1 + G2（安全与恢复）**
   - 收益：改动最小，聚焦运行时正确性。
   - 成本：全局指令与配置覆盖缺陷留存，用户级 CLAUDE.md/AGENTS.md 体验仍落后主流 Agent。
3. **方案 C：仅补文档/后续任务**
   - 收益：零风险。
   - 成本：用户要求“补齐差距”，不满足交付；死代码与配置覆盖缺陷继续存在。

### 7.2 推荐方案

- 推荐：**方案 A**。四项均为审计确认的真实缺陷，且改动面可控、无需新依赖、可离线确定性测试。
- 默认选择/配置：
  - 工具拒绝状态文本：`tool_not_allowed` / `tool_disabled`；错误文本包含工具名与原因（中文），模型可据此换工具或修正。
  - 用户级指令目录：`<home>/.opencreative`，文件名优先级 `AGENTS.override.md > AGENTS.md > CLAUDE.md`（与项目级一致）；全局文件先于项目祖先链加载，按总预算 128KiB 截断；缓存指纹含全局文件。
  - 空响应重试：沿用 `recovery.*` 现有配置（`recovery.enabled` 默认 true，`empty_retries` 仅 1 次）。
  - overlay：仅当 `resolved` 与 `HarnessSettings::default()` 的子字段不同才覆盖对应子字段；对象/映射递归，数组/标量整体替换。
- 自研边界：G4 的 JSON 深度差分函数为领域规则（约 40 行）；G3 复用 `std::fs` 与现有指令加载器；G1/G2 复用现有 `ToolExecutor`/`RecoveryPolicy` 端口，不引入新 trait/依赖。

## 8. 用户确认

- 确认方式：当前会话运行在 Default 模式，选项式 `request_user_input` 不可用（本仓前序调研已多次记录）；用户明确指示“调研出来现在与其他 Agent 的差距进行全部优化补齐”，按规则记录原因并采用推荐方案 A 实施。
- 关联 ADR：`docs/adr/0031-harness-runtime-gap-wave.md`。

## 9. 实现边界、风险与不采纳项

- 目标：
  - G1：`tool_executor/prepare.rs` 在注册表解析前/后执行配置守卫（`question.enabled=false`、`goal.enabled=false`、子代理目标工具）与 `allowed_tools` 校验，拒绝时返回 `ToolOutput::error` + `PolicyDecision::deny` + `ToolCallCompleted(status)`；`model_step.rs` 移除 `ToolNotAllowed` 硬失败；`assembly/tools.rs` 按 `question.enabled` 决定是否注入 `question` 依赖；删除 `HarnessError::ToolNotAllowed`。
  - G2：`model_step.rs` 在无工具调用且文本为空时走 `decide_recovery(FailureKind::EmptyResponse)` → `apply_model_recovery`（追加 `EMPTY_RESPONSE_PROMPT`，记录 `RecoveryAttempted`）→ 重试一次；耗尽返回 `EmptyModelResponse`。
  - G3：`FileProjectInstructionsLoader::new()` 默认加载 `<home>/.opencreative` 全局指令；新增 `with_user_dir(Option<PathBuf>)` 供测试/定制；`discover_files` 合并全局文件与项目祖先链并去重；`render` 头部文案更新；缓存指纹含全局文件。
  - G4：`session_scope/overlay.rs` 改为 JSON 深度差分 overlay，返回 `Result<(), HarnessError>`；`config_resolver.rs` 传播错误。
  - G5：`PolicyInput` 增加可选 `settings: Option<Arc<HarnessSettings>>` 与 `with_settings`；`ToolExecutor::evaluate_policy` 注入 `request.settings`；`PermissionPolicyEvaluator` 优先使用 `input.settings`，缺省回退全局快照。
  - G6：`ToolResultPolicy` 增加默认方法 `apply_with_limit(..., max_chars)`（默认转发 `apply`）；`DefaultToolResultPolicy` 覆写为按给定上限截断/写 Spill；`execute.rs` 传入 `request.settings.max_tool_output_chars`。
- 非目标：子目录指令按需加载（Claude Code 动态加载子目录 CLAUDE.md）、`CLAUDE_CONFIG_DIR` 等专有路径、Provider 层重试策略改动、tool 参数 schema 行为改动。
- 失败/取消/恢复/并发/安全风险：
  - G1 拒绝不产生工具副作用、不进入审批/执行环境；错误文本不回显参数原文；`allowed_tools=None` 表示不限制，保持既有语义。
  - G2 仅一次重试，受既有 `recovery.enabled` 开关与 `max_model_calls` 预算约束；空响应不写 assistant 消息，不污染 transcript。
  - G3 全局文件读取受 64KiB/文件、128KiB 总量预算与 UTF-8 安全截断约束；读取失败静默跳过（与现有单文件失败策略一致）；不执行其中指令，作为不可信仓库/用户约定上下文渲染。
  - G4 overlay 序列化失败返回 `HarnessError::Internal`，不静默回退；不改变配置中心 schema/种子。
- 不采纳：方案 B/C；不引入 `json-patch`/`config` crate；不引入子目录动态指令加载（列入后续）。

## 10. 验收与回归计划

- 验收标准：
  - G1 测试（`tests/tool_permissions.rs`）：work 模式调用 `run_command` 返回工具错误结果且 turn 正常完成；`question.enabled=false` 时不注册且调用被拒绝；`goal.enabled=false` 时目标工具被拒绝；子代理调用目标工具被拒绝且无目标创建；`ToolCallCompleted` 事件状态为 `tool_not_allowed`/`tool_disabled`。
  - G2 测试（`tests/recovery_empty_response.rs`）：空响应一次后成功（第二次请求含 `EMPTY_RESPONSE_PROMPT`，`RecoveryAttempted` 事件存在）；连续两次空响应返回 `empty_model_response` 失败；期望请求数 2。
  - G3 测试（`tests/project_instructions.rs` 扩展）：全局文件先于项目文档；`AGENTS.override.md` 覆盖全局 `AGENTS.md`；全局文件变化使缓存失效；`with_user_dir(None)` 保持旧行为用于确定性测试。
  - G4 测试（`tests/session_scope_overlay.rs`）：base 自定义 `goal.auto_continue=false` + 项目覆盖 `goal.max_turns=6` → 解析结果 `auto_continue=false` 且 `max_turns=6`；`subagent.max_depth=1` 在项目覆盖 `subagent.enabled=false` 后仍保留；`prompts` 映射按 key 合并。
  - G5 测试（`tests/session_scope_overlay.rs`）：项目作用域 `permission.mode=plan` 覆盖后，模型调用 `write_file` 被策略拒绝（`status=denied`，不产生文件，turn 继续完成）。
  - G6 测试（`tests/session_scope_overlay.rs`）：会话作用域 `tools.max_tool_output_chars=16` 覆盖后，`read_file` 返回结果被截断并标注“输出已截断/Spill 引用”。
  - 全量门禁：`cargo fmt --all -- --check`、`cargo xtask schema --check`、`cargo clippy --workspace --all-targets --offline -- -D warnings`、`cargo doc --workspace --no-deps --offline`、`cargo test --workspace --offline --exclude oc-sandbox-native`。
- 回滚方案：四项改动彼此独立，可按文件回滚；无协议/数据库/配置种子变更（仅 overlay 行为修正与错误语义修正）。
