# 调研与决策：AskUserQuestion 工具与系统提示词分节装配

- 日期：2026-12-30
- 关联设计：`docs/design/harness/16-核心Harness缺口审计与补齐方案.md`、`docs/adr/0026-ask-question-and-prompt-assembly.md`
- 用户确认：用户明确要求实现 `ask_user_question`（单选/多选、逐题自由输入、最终补充回答）与按会话/模式自动+按需装配的身份、工具、Skill、工作区、平台提示词；当前会话无 ask-user-question 工具，按需求直接实施。

## 1. 本地参考与网络证据

| 来源 | 提交/版本 | 证据与结论 |
|---|---|---|
| claude-code | `ff48a07d37` | `mods/types/claude-code.d.ts:3310-3345` 定义 AskUserQuestion 对话框与多选/Other 自由输入；`CHANGELOG.md` 记录多选答案不得丢弃 Other、超时/取消语义；官方文档 `https://code.claude.com/docs/en/tools-reference`（2026-12-30 HTTP 200）说明选择题与 Other 行、默认保持打开等待回答 |
| openclaude | `02223d95c6` | `src/constants/systemPromptSections.ts` 将系统提示拆成可缓存 section；`src/constants/prompts.ts:441-600` 采用静态可缓存内容 + 动态 section 列表，并区分 `cacheBreak`；`constants/test/promptIdentity.test.ts` 验证身份与 section 缓存 |
| codex | `c38deaad74` | `references/codex/codex-rs/core/src` 与 system prompt 模板：身份/人格、环境与工作约束分节；工具指南与 prompt cache 稳定性优先 |
| opencode | `b12e47f12d` | `specs/v2/session.md`、`packages/core` 会话提示装配：身份、Harness、工具/Skill 指引、工作区与平台信息分离 |
| openclaude/rig/system-prompts-leaks | 当前本地快照 | 作为身份、行为规范与输出风格基线；不复制受版权保护正文，只吸收分节、渐进披露与可配置思想 |
| AgentScope / LangGraph / PydanticAI | 官方公开文档（前序调研已核对） | 三者均将系统提示/角色模板、工具描述与上下文分装配，支持会话级配置与中间件/处理器注入；与本项目 PromptSettings + PromptSectionProvider 设计一致 |
| 理论 | CoALA（arXiv:2309.02427）、ReAct（arXiv:2210.03629） | 系统提示承载角色、工具使用与工作记忆边界；工具/Skill 按需披露降低上下文噪声并保持决策可追踪 |

## 2. 决策

1. **AskUserQuestion**：新增 `ask_user_question` 低风险工具，输入 `questions[]`（`id/title/description/selection_mode/option_items[]`）与选项（`id/title/content/recommended`）；每题允许 `custom_answer`，全部问题完成后允许 `supplement`。Core 通过 `QuestionBroker` 阻塞等待 controller 响应（默认不超时，一直等待用户作答），使用持久事件 `question_requested/question_resolved` 与 RPC `question.list/question.respond`，取消/可选超时安全失败；答案严格校验并回传结构化 JSON。待回答问题持久化到 `question_requests` 表，进程被 kill 后重启仍可列出并回答；恢复回答会补齐原 assistant 消息缺失的 tool result 并唤醒注入 turn 续跑。
2. **Prompt Assembler**：新增 `PromptSettings`（5 套内置身份：code/work/design/team/general，5 套装配模板）、`PromptAssembler` 端口与 `TemplatePromptAssembler` 实现；sections 为 identity/style/tools/skills/workspace/platform/project_instructions/user_identity，模板决定顺序与是否装配。会话首步自动装配；后续模型步按内容指纹按需重算变化的 section；Skill 正文继续通过 `load_skill` 渐进披露。
3. **配置化**：10 条 `prompt.identity.*` / `prompt.assembly.*` 进入配置中心，未来桌面端可修改五种身份提示词与装配模板；`question.enabled` 可配置，`question.timeout_ms` 默认 `0`（不超时），非 0 时范围 1000..=86400000。
4. **不重复装配**：项目指令、环境、Skill 索引移入系统提示分节，上下文片段保留压缩摘要、记忆、Todo 与对话；避免同一信息重复进入上下文。

## 3. 验收

- `ask_user_question`：有效单选/多选/自定义/补充答案回传、非法答案拒绝、默认不超时、可选超时与取消、`question.list/question.respond` RPC 与事件持久化、kill 进程重启后恢复问题并续跑会话、补齐同批次缺失 tool result。
- Prompt：五模式身份与模板可配置、预览返回完整装配结果、工具/Skill/工作区/平台/项目指令出现且不重复、压缩与既有会话行为不回归。
- 全量门禁：schema、fmt、clippy、workspace tests（排除已知 `oc-sandbox-native` 环境用例）、doc。
