# 调研与决策：Agent 体系抽象（AgentRun / Agent / ReActAgent）与 Skill 技能体系

- 日期：2026-12-28
- 关联设计：`docs/design/harness/03-AgentLoop与运行时.md`（`LoopStrategy`、`AgentLoop`）、`docs/design/harness/09-扩展协议MCP与ACP.md`（`SkillRepository`：声明式 prompt/resources/permissions，无宿主代码执行）、`docs/design/harness/06-上下文压缩与记忆.md`（片段列表含 skills）
- 关联规则：`AGENTS.md` 第 9、10 节
- 调研结论：
  1. 保持 `oc-agent::AgentRun` 为唯一纯状态机内核；新增 `LoopStrategy`（v1 仅 `ReAct`），不引入第二套循环实现。
  2. Agent 体系参考 rig-core（`Agent` + `AgentBuilder`）与 AgentScope（单一可配置 `Agent` + 可替换运行时）：`Agent` 端口 + `ReActCore`（可复用内核）+ `ReActAgent`（标准实现）+ `ReActAgentBuilder`（链式配置）+ `AgentRegistry` + `ScopedToolRegistry`；其他 Agent 通过**组合 `ReActCore`** 扩展，不做深继承。
  3. Skill 采用 **Agent Skills 开放标准**（agentskills.io，Claude Code / OpenAI 同款 `SKILL.md` + YAML frontmatter + `scripts/`、`references/`、`assets/` 目录），**直接复用 Rust 实现 `agent-skills 0.4.0`** 做解析与校验，不自己写 frontmatter 解析。
  4. 目录与业界一致：`~/.opencreative/skills/<name>/SKILL.md`（用户级）与 `<project>/.opencreative/skills/<name>/SKILL.md`（项目级覆盖用户级）。
  5. 渐进式披露三层：① 索引常驻（只注入 name + description）→ ② 模型调用 `load_skill` 工具按需加载正文 → ③ 按正文提示用 `read_file`/`grep` 读取技能的 `scripts/`、`references/` 等附属资料。
  6. 开关与预算进配置中心：`skills.enabled`、`skills.max_tokens`。

## 1. 问题与约束

- 现状：`oc-agent` 只有 `AgentRun` 状态机；`oc-core` 只有 `AgentLoop` trait 与 `StateMachineAgentLoop`；没有 `Agent`/`ReActAgent` 抽象，也没有 Skill 体系。
- 约束：
  - `oc-agent` 必须保持无 IO、可序列化；Agent 组装只能出现在 `oc-core`。
  - Skill 不得执行宿主代码（设计 09 明确），只做提示与权限声明。
  - 上下文注入必须走 `ContextFragmentProvider`，不得在 Driver 里手工拼字符串。
  - 与 Prompt Cache 稳定前缀兼容：技能片段放在系统提示之后、压缩摘要之前（priority 15）。

## 2. 本地参考 Agent 全量调研

快照日期：2026-12-28。

| 项目 | 提交号 | 相关性 | 证据路径 | 机制 | 可借鉴与不适用项 |
|---|---|---|---|---|---|
| pi | `a6f957f279b5` | 直接相关 | `packages/coding-agent/src/core/skills.ts:67-86`；`packages/coding-agent/examples/sdk/04-skills.ts` | `SkillFrontmatter{name,description,disable-model-invocation}` + `Skill{name,description,filePath,baseDir,sourceInfo,disableModelInvocation}`；从 `cwd/.pi/skills`、`~/.pi/agent/skills` 发现并注入系统提示；支持 `skillsOverride` 过滤/替换 | **采用** frontmatter 元数据模型与“注入系统提示”的形态；不采用目录扫描（我们走 DB，可被 GUI/SDK 管理） |
| codex | `c38deaad7415` | 相关 | `codex-rs/app-server/tests/suite/v2/executor_skills.rs`、`executor_skills_spawn_tests.rs` | skills 作为 executor 能力参与 spawn 与校验 | 借鉴“技能需经受控入口注册”；不采用其 executor 机制 |
| deepseek-harness | `e018ed8b99ec` | 相关 | `packages/interaction/action-cards/src/{skills,types}` | action card 形式的技能声明与交互 | 借鉴声明式；不采用其交互卡片 |
| opencode | `b12e47f12dbd` | 相关 | `packages/core/src/environment/path.ts`（skills 目录解析） | 目录发现 | 仅作对照 |
| claude-code / openclaude / gemini-cli / qwen-code / minimax-code / grok-build / aider / cline / openhands / crush / rig | — | 低/不相关 | 无独立 Skill 端口或仅有文档约定 | — | 已检查排除（rig/pi 的 AgentRun/Agent 抽象已在 02/03 文档中对比） |

## 3. 网络检索记录

| 日期 | 来源 | 版本 | 结论 |
|---|---|---|---|
| 2026-12-28 | `https://arxiv.org/abs/2210.03629`（ReAct） | 2022-10-06 | ReAct 循环 = 推理→行动→观察，正是 `AgentRun` 的 `CallModel → CallTools → 结果回灌` |
| 2026-12-28 | `https://arxiv.org/abs/2309.02427`（CoALA） | 2023-09-05 | 程序性记忆/技能应作为可检索、可组合的声明式知识 |
| 2026-12-28 | Pi `skills.ts`（本地快照） | `a6f957f` | frontmatter + 系统提示注入是主流形态 |

## 4. 外部框架对比

| 框架 | Agent 抽象 | Skill/程序性知识 |
|---|---|---|
| AgentScope | `Agent` 基类 + middleware | 长期记忆 middleware（无独立 skill 端口） |
| LangGraph | 图 + 节点（Agent 是图） | 工具即能力；无 skill 概念 |
| CrewAI | `Agent`（role/goal/backstory）+ `Task` | 无 skill 概念，靠 task 描述 |
| OpenAI Agents SDK | `Agent`（instructions/tools/handoffs） | 无；工具与 instructions 承担 |
| PydanticAI | `Agent`（泛型依赖注入） | 无 |

结论：主流框架都把「Agent 定义」与「执行循环」分离；Skill 以 Pi/Claude Code 的声明式文件形态最成熟。本项目采用 **Agent 定义（数据）+ Agent 端口（行为）+ Loop（纯状态机驱动）三层**，Skill 采用声明式数据 + 片段注入。

## 5. 理论基础

| 论文 | 落地映射 |
|---|---|
| ReAct（arXiv:2210.03629） | `ReActAgent` 只绑定 `LoopStrategy::ReAct`，循环实现复用 `AgentRun` + `StateMachineAgentLoop` |
| CoALA（arXiv:2309.02427） | 技能视为程序性记忆，按作用域+激活条件检索后注入上下文 |

## 6. 组件成熟度矩阵

| 候选 | 结论 |
|---|---|
| 现有 `AgentRun` + `StateMachineAgentLoop` | **复用**，不新增第二套循环 |
| frontmatter 解析（`serde_yaml` / 自写） | 不引入新 crate：Skill 直接以 DB 字段声明，不解析 markdown 文件 |
| `futures_util::stream::buffered` 等既有依赖 | 不新增 |

结论：本批**零新增依赖**。

## 7. 方案对比与推荐

| 方案 | 内容 | 结论 |
|---|---|---|
| A（推荐） | `Agent`/`ReActAgent`/`AgentRegistry`/`ScopedToolRegistry` 定义与组装；Skill 存 SQLite + Fragment 注入 + always/keyword 激活 | **采用** |
| B | 直接把 system prompt 与技能拼进 settings（无需抽象） | 不采用（无扩展点、无法多 Agent） |
| C | Skill 从文件系统 `SKILL.md` 扫描（Pi 形态） | 暂不采用（GUI/SDK 无法统一管理；后续可加文件导入适配器） |

**用户确认记录**：本轮选项工具在 Default 模式不可用；按 `docs/rules/reference-research.md` 第 7 条记录原因并采用推荐方案 A。随后用户进一步明确：Agent 需有 `Agent` trait / `ReActAgent` 的抽象体系（参考 rig-core、AgentScope），Skill 要遵循 Claude Code / OpenAI 的官方 Skill 标准（`~/.opencreative/skills/` 目录、渐进式披露）并**复用现成实现而不是自己从 frontmatter 写起**。据此改为：复用 `agent-skills 0.4.0` 解析标准技能，目录与披露方式对齐业界。

## 8. 落地清单与验收

1. `oc-agent`：新增 `LoopStrategy`（`ReAct`），`AgentRunConfig` 不变（策略属于定义层）。
2. `oc-core::harness::agent`：`AgentKind`、`AgentDefinition`、`Agent` 端口（`kind`/`definition`/`build_loop`）、`ReActCore`、`ReActAgent`、`ReActAgentBuilder`、`AgentRegistry`、`ScopedToolRegistry`。
3. `Harness` 暴露 `agents: Arc<AgentRegistry>`，`ReActAgent` 用定义覆盖 system prompt 与工具白名单。
4. Skill：`FileSkillCatalog`（扫描 `~/.opencreative/skills` + `<project>/.opencreative/skills`，项目级覆盖）、`SkillIndexFragment`（priority 15，仅名称+描述）、`load_skill` 工具（按需加载正文 + 技能目录提示）、`SkillMetadata`/`SkillDocument`/`SkillError`、`skills.enabled/max_tokens` 两条配置（80 → 82）。
5. 依赖：`agent-skills 0.4.0`（Agent Skills 标准 Rust 实现，MIT/Apache 兼容；解析 frontmatter、校验 name/description、提供 scripts/references/assets 访问）。
6. 测试：`src/testing/{agent,skills}.rs` 白盒 + `tests/agent_abstraction.rs`、`tests/skills.rs` 集成（目录优先级、索引不含正文、`load_skill` 返回正文、配置种子）。
