# 调研与决策：技术选型前置调研规则与项目 Skill

- 日期：2026-12-28
- 关联规则：`AGENTS.md` 第 9、10、16、18 节
- 关联文档：`docs/rules/reference-research.md`、`docs/standards/research.md`、`docs/standards/agent-verified-components.md`
- 用户指示：任何模块、组件、设计、算法、架构实施前，必须全量调研主流 Agent（含 AgentScope、rig-core 等）、进行网络检索、研究理论基础与前沿论文，优先复用高 star 生产验证开源组件，并将规则沉淀为 Codex、Claude Code、OpenCode 等项目 Skill。

## 1. 问题与约束

1. 现有规则已经要求遍历本地 `references/`，但缺少“每次落地前必须实际网络检索外部 Agent 框架/官方文档/安全公告/前沿论文”的硬门禁。
2. 仅覆盖 Harness 组件不足以约束 Core、存储、前端、TUI/桌面、构建与通用依赖实施；规则需扩展到所有技术落地。
3. 需要将规则转化为可执行 Skill，并输出到各主流编码 Agent 的项目 Skill 目录。
4. 不改变任何产品运行时代码，不新增第三方依赖；仅治理规则、调研模板与项目 Skill。

## 2. 网络检索记录

| 日期 | 查询词/目的 | 来源 | 关键结论 | 决策 |
|---|---|---|---|---|
| 2026-12-28 | Codex project skills directory | https://developers.openai.com/codex/skills | Codex 支持仓库级 `.agents/skills`，也兼容历史 `.codex/skills`；仓库级 Skill 随仓库分发 | 主路径使用 `.agents/skills/technical-selection-research/SKILL.md`，不新增遗留 `.codex/skills` 重复副本 |
| 2026-12-28 | Claude Code project skills | https://code.claude.com/docs/en/skills | Claude Code 项目 Skill 位于 `.claude/skills/<name>/SKILL.md`；`SKILL.md` 使用 `name` 与 `description` frontmatter | 创建 `.claude/skills/technical-selection-research/SKILL.md` |
| 2026-12-28 | OpenCode project skills | https://opencode.ai/docs/skills/ | OpenCode 搜索 `.opencode/skills`、`.claude/skills`、`.agents/skills` 等目录；`.opencode/skills` 为显式项目目录 | 创建 `.opencode/skills/technical-selection-research/SKILL.md` 并保持同步 |
| 2026-12-28 | Agent Skills specification | https://agentskills.io/specification | 标准目录为 `<skill>/SKILL.md`，要求 frontmatter `name`/`description`，正文保持精简可执行 | Skill 使用标准 frontmatter 与中文清单正文 |
| 2026-12-28 | AgentScope architecture and papers | https://github.com/agentscope-ai/agentscope；arXiv:2402.14034；arXiv:2508.16279 | AgentScope 生态覆盖多 Agent 消息、工具、记忆、沙箱、分布式与可观测；论文可作为多 Agent 框架设计参考 | 纳入外部 Agent 必查候选池，不能只调研本地 14 个 clone |
| 2026-12-28 | rig / rig-core | 本地 `references/rig`；https://github.com/0xPlaygrounds/rig | rig-core 的 Provider、Agent 状态机、流式归一化、RAG、工具与回放设计已验证 | 每次选型同时核对本地快照与最新发布，纳入外部/本地联动候选池 |
| 2026-12-28 | Agent 理论基础 | arXiv:2210.03629（ReAct）、arXiv:2309.02427（CoALA）、arXiv:2407.01502（AI Agents That Matter）、arXiv:2310.06770（SWE-bench）、arXiv:2405.15793（SWE-agent） | Agent 循环、认知架构、成本/效果评测与真实软件任务评估是长期理论基础 | 固化为基础论文候选，要求每次按主题检索最新论文并写落地映射 |

## 3. 规则与 Skill 落点

| 位置 | 作用 |
|---|---|
| `AGENTS.md` 第 9/10/16/18 节 | 最高优先级强制规则：全量本地参考 Agent、强制网络检索外部框架、理论/论文、组件成熟度、复用优先、用户选项确认、项目 Skill 同步 |
| `docs/rules/reference-research.md` | 可执行规则与证据门槛（检索日志、论文映射、成熟度矩阵、禁止事项） |
| `docs/standards/research.md` | 调研方法与证据可信度、外部框架池、成熟度矩阵字段、输出格式 |
| `docs/research/0000-template.md` | 强制包含检索日志、外部框架、论文映射与成熟度矩阵的模板 |
| `docs/standards/agent-verified-components.md`、`docs/references/agent-projects.md` | 本地实证清单与外部 Agent 调研池 |
| `.agents/skills/technical-selection-research/SKILL.md` | Codex/OpenCode 通用项目 Skill |
| `.claude/skills/technical-selection-research/SKILL.md` | Claude Code 项目 Skill |
| `.opencode/skills/technical-selection-research/SKILL.md` | OpenCode 显式项目 Skill |
| `.claude/rules/01-quality.md`、`02-workflow.md`、`CLAUDE.md` | Claude Code 精简同步约束 |

## 4. 方案选项与确认

用户 2026-12-28 直接要求补齐规则并输出项目 Skill，未要求多方案权衡；采用各工具官方文档的标准目录，并遵循“无内部兼容/不维护遗留重复目录”的仓库治理原则，Codex 使用 `.agents/skills` 而非历史 `.codex/skills`。

## 5. 实现边界与后续

- 本变更仅修改规则、标准、模板、参考清单与项目 Skill，不修改产品运行时代码。
- 后续每次模块/组件/架构落地必须实际运行 `technical-selection-research` Skill，并在 `docs/research/` 留下网络检索日志、论文映射、外部 Agent 对比与候选成熟度矩阵。
- 同名 Skill 文件在 `.agents/skills`、`.claude/skills`、`.opencode/skills` 必须保持逐字一致；规则变更时同步更新。
