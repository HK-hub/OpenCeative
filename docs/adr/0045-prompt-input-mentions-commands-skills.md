# ADR-0045：多模态提示词输入解析（`@文件` / `/命令` / `$Skill` / 附件）

- 状态：已接受（2026-12-31）
- 关联调研：`docs/research/20261231-multimodal-prompt-input.md`
- 关联设计：`docs/design/harness/36-多模态提示词输入与引用解析.md`

## 背景

Core 已支持显式 `MessageAttachment`（图片/文件）与 Provider 多模态映射，但用户消息文本中的 `@文件`、`$skill`、`/命令` 尚未解析；Inbox 与 steer 路径也直接写入原始文本。若解析仅放在客户端，CLI、TUI、桌面、SDK 与 Inbox/steer/恢复路径会产生不同语义，且重复实现路径安全与 Skill 解析。

## 决策

1. **服务端统一解析**：新增 `harness/prompt_input/` 与 `PromptInputResolver` 端口；默认实现 `DefaultPromptInputResolver` 通过 `SkillCatalog`、`CommandCatalog`、`WorkspaceFs` 端口完成材料化，在 `start_turn::submit_user_prompts`（direct + Inbox）与 `deliver_boundary_steers` 统一调用。
2. **语法与材料化**：
   - `@file`：`@path`、`@"path with spaces"`、`@path#Lx-Ly`；工作区安全路径；文本内联 `<file>` 块，图片/PDF 转为 `MessageAttachment`，目录列清单；代码区/转义不匹配。
   - `$skill`：仅匹配真实 Skill 名称（小写起始，未知保持原文）；加载正文为 `<skill name location>` 块；显式调用允许 `disable-model-invocation` 技能；产生 `PromptSkillActivation` 注入 `LoopState.active_skills`。
   - `/command`：仅消息起始且首词不含额外 `/`；内置 `/help`、`/skill`；自定义 `.opencreative/commands/*.md`（用户级 + 工作区级，项目覆盖用户，嵌套目录映射 `:`），支持 `$ARGUMENTS`/`$1..$9`；未知命令明确报错；不执行 shell。
3. **组装与安全**：`skills → text → files` 顺序；Skill/文件正文不再二次扫描提及；输入错误在写入消息/`TurnStarted`/Inbox delivery 之前返回；Goal 合成续跑提示禁用解析。
4. **配置化**：新增 11 项 `prompt_input.*` 配置（开关、文件/总字节/附件字节、文件/附件/Skill 数量、Skill 字符、命令参数、目录项上限），进入 baseline seeds、`RuntimeConfig` 解析、`HarnessSettings.validate` 与热重载。
5. **不改协议**：不新增 `oc-protocol` DTO、不改默认系统提示与工具 schema、不改 Provider 映射；`PROTOCOL_VERSION` 保持 `0.1.0`。

## 备选方案

- 仅客户端解析：多客户端语义漂移、Inbox/steer 无法统一、路径安全重复实现；不采用。
- 扩展协议为完整结构化 `PromptInput`：需要协议/schema 大改并仍要兼容纯文本输入；保留为后续客户端芯片化演进，不采用。
- 引入 shell-words/shlex/Markdown AST：与命令模板的引号/`[Image N]` 需求不匹配或收益不足；采用领域内小型引号感知分词与 frontmatter 读取（复用 `serde_yml`）。

## 后果

- 正面：多客户端输入语义一致；复用既有附件/Skill/路径安全/Provider 多模态；预算可配置；`$skill` 立即影响模型与工具白名单；Inbox/steer 行为一致。
- 风险：命令文件与 Skill 属于项目/用户指令信任层，仍可能包含间接提示注入；通过不二次扫描、显式边界、工作区限制、预算与既有工具策略/审批/沙箱缓解，但不宣称彻底消除。
- 兼容：0.x 开发期无旧语法兼容层；`prompt_input.enabled=false` 可关闭全部展开并保持原始文本/附件。
- 回退：按提交粒度回退；配置中心键与 DTO 均不涉及数据库结构迁移（仅 baseline 种子新增）。
