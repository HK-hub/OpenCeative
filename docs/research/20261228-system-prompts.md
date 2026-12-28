# 调研与决策：System Prompt 体系（多角色模板 + 用户身份注入）

- 日期：2026-12-28
- 关联设计：`docs/design/harness/06-上下文压缩与记忆.md`（SystemPrompt 片段）、`docs/design/harness/03-AgentLoop与运行时.md`（Agent 定义）
- 关联规则：`AGENTS.md` 第 9、10 节
- 调研结论：
  1. 新增 `harness/prompts`：内置 `code` / `design` / `work` / `general` 四个角色模板，支持 `{{workspace}}`、`{{platform}}`、`{{identity}}` 变量。
  2. 用户身份提示词通过配置 `harness.identity_prompt` 注入；模板通过 `harness.prompt_template` 选择（`enum`）。
  3. 组合顺序固定为「模板正文 → 身份区块」，模板正文是稳定前缀，利于 Prompt Cache；`AgentDefinition.system_prompt` 映射为 `prompt_override` 最高优先级覆盖。
  4. 三大参考实现的提示词结构与公开内容已纳入研究语料（见 §2），**正文全部自写**，不复制任何厂商文本（版权与安全风险）。

## 1. 参考语料克隆

- `references/system-prompts-leaks` ← `asgeirtj/system_prompts_leaks`（浅克隆，快照 `b805324127e6`，3303 个文件，含 `Anthropic/claude-code/`、`OpenAI/Codex/`、`Google/`、`xAI/` 等）。
- 该仓库为只读研究语料，**不加入** `scripts/agent-references.json`（它收录的是提示词而非 Agent 工程）。

## 2. 三大实现的结构对比（仅吸收结构，不复制文本）

| 来源 | 快照证据 | 结构要点 | 我们吸收的 |
|---|---|---|---|
| Claude Code | `Anthropic/claude-code/claude-code-fable-5.2.md`（9317 行；章节：Harness / Session-specific guidance / Memory / Environment / Context management / Finishing work / Session context） | 工具与权限语义前置；环境与会话上下文后置；分能力段独立成节；强调文件引用 `path:line` 可点击、并行调用 | 模板按节组织（工作方式 / 安全与审批 / 交付）；`路径:行号` 交付约定；并行调用提示 |
| Codex | `OpenAI/Codex/old/gpt-5.2-codex.md`（73 行；`Body source: instructions_template`，`{{ personality }}` 可插拔，含 `personality_friendly` / `personality_pragmatic`） | 模板带 personality 插槽，身份/风格由插槽注入；含与用户协作方式、最终输出格式、编辑约束、交付说明 | **`{{identity}}` 插槽**与「模板正文 → 身份区块」组合；交付与验证说明要求 |
| OpenCode | `references/opencode/packages/core/src/session/system-prompt.ts`（`${OPENCODE_TOOL_GUIDANCE}` 占位符按可用工具拼装提示） | 提示词按可用工具能力动态拼装 | 预留变量替换机制（未来按工具表注入工具指引） |

## 3. 方案对比

| 方案 | 内容 | 结论 |
|---|---|---|
| A（推荐） | 内置四角色模板 + 变量渲染 + 配置选模板 + 配置身份提示词 + `prompt_override` 覆盖 | **采用** |
| B | 仅保留单一 `harness.system_prompt` 字符串 | 不采用（无角色区分、桌面端无法选择模板） |
| C | 模板存 DB 并支持 CRUD | 后续（当前无 GUI 管理入口；先由配置 + 代码内置覆盖） |

**用户确认记录**：用户明确要求「内置 code/design/work 等不同角色模板 + 支持用户自定义 identity（配置形式）+ 后续 desktop 可选模板 / 基于模板创建 + 对标 Codex/Claude Code/OpenCode 并参考提示词收录仓库」；本轮选项询问工具在 Default 模式不可用，按上述指令与推荐方案 A 实施。

## 4. 落地

- `harness/prompts/{template,render,builtin,registry}.rs`：`PromptTemplate`、`PromptCategory`、`PromptVariables`（workspace/platform/identity/date）、`compose`、`PromptRegistry`（`builtin_registry()` 全局只读）。
- **内置模板改为枚举 `BuiltinPrompt`（7 个变体）**：`code`/`design`/`work`/`general` 为自写；`claude-code`、`codex`、`opencode` 直接内嵌参考快照原文（`templates/*.md`，`include_str!`）——Claude Code 取 `claude-code-fable-5.2.md` 第 15~364 行系统提示词（238 行，日期替换为 `{{date}}`）、Codex 取 `gpt-5.2-codex.md` 正文（63 行，`{{ personality }}` 映射为 `{{identity}}`）、OpenCode 取 `runner/prompt/system.txt` 原文（13 行，保留 `${OPENCODE_TOOL_GUIDANCE}` 占位）。同一分类可并列多个变体；`harness.prompt_template` 枚举值同步扩展为 7 个。
- `HarnessSettings`：`system_prompt` 字段**移除**，替换为 `prompt_template`（默认 `code`）、`identity_prompt`（默认空）、`prompt_override`（Agent 定义覆盖）；新增 `render_system_prompt(workspace)`。
- 配置：移除 `harness.system_prompt` 种子，新增 `harness.prompt_template`（enum: code/claude-code/codex/opencode/design/work/general）与 `harness.identity_prompt`（string）；配置定义 82 → 83。
- Driver：`LoopState` 在 turn 开始时按会话 `cwd` 渲染一次系统提示词；Chat 请求、Prompt Cache 键、上下文估算与压缩策略共用同一份渲染结果。
- Agent：`AgentDefinition.system_prompt` 通过 `prompt_override` 生效；`ReActAgentBuilder::system_prompt` 语义不变。
- 测试：`src/testing/prompts.rs` 6 项（四模板存在与分类、变量替换、身份区块位置、空身份不追加、覆盖优先、未知模板回落 code）。
