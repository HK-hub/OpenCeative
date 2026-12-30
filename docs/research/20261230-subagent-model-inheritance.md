# 调研与决策：子代理模型继承与显式模型锁定

- 日期：2026-12-30
- 关联需求/ADR/设计：`docs/adr/0037-subagent-model-resolution.md`、`docs/design/harness/28-子代理模型继承与显式模型锁定.md`
- 关联规则：`AGENTS.md` 第 9、10 节、`docs/rules/reference-research.md`
- 调研结论：**采用“显式解析器 + 模型策略”方案**。优先顺序固定为“本次请求显式模型 > 子代理类型配置模型 > 父会话当前生效模型/策略”；只要子代理模型来自显式配置，就锁定该模型，禁止自动切换其他模型（包括 `recovery.fallback_models` 与 Skill 的 `model` 覆盖），把模型不可用/无额度等错误原样回传给 main agent 决策；未显式配置时继承父会话当前模型与锁定语义（父普通时保留普通恢复策略）。

## 1. 问题与约束

- 现有 `DefaultSubagentManager::prepare` 只用 `SubagentRequest.model` 覆盖 `SubagentProfile.model`，没有读取父会话当前模型；`child_settings_provider` 也只在 `profile.model` 存在时覆盖 `default_model`，导致未配置模型的子代理实际落到子会话作用域/全局默认模型，而不是父会话当前模型。
- 现有 `RecoverySettings.fallback_models` 对子代理一视同仁；显式配置了模型的子代理在过载或供应商异常时可能被 `DefaultRecoveryPolicy` 自动切换到其他模型，违反用户对成本、数据驻留和可预期性的要求。
- `ToolContext` 中没有父循环当前生效模型/策略；父循环的 `LoopState::effective_model()` 可能因 Skill 覆盖或恢复 fallback 变化，单纯重新解析 `HarnessSettings.default_model` 不能保证“main agent 当前使用模型”的语义。
- 约束：`oc-agent` 必须是纯状态机，不得引入 IO；模型解析属于 `oc-core` Harness 领域服务；所有新增可调参数必须能进入配置中心或复用既有配置，不在代码中散落魔法字符串；错误信息不得泄露密钥；子代理并行/嵌套/后台生命周期不得改变既有深度、并发与预算边界。

## 2. 本地参考 Agent 全量调研

快照日期：2026-12-30。`references/` 为只读参考集；`goose` 是从参考集移出的历史残留目录，仅记录状态不作为选型权重。

| 项目 | 提交号 | 相关性 | 证据路径 | 设计模式/算法/结论 | 采用/不采用 |
|---|---|---|---|---|---|
| claude-code | `ff48a07d37` | 高 | `mods/types/claude-code.d.ts:620-650`、`:840-865`；`CHANGELOG.md:2637-2638`、`:3110`、`:4271`、`:6491`、`:8189`、`:8857`、`:12953` | Agent 定义的 `model` 可为 alias、完整 ID 或 `inherit`；工具 spawn 的 `model` 省略时由 agent 自身模型、再父模型决定；`parentModel` 是父会话生效模型事实；fork subagent 总是继承且忽略 `model`；子代理 fallback 会延续到其再创建的子代理 | **采用**优先级与“父生效模型”概念；**不采用**隐式父模型回退（Claude 在受限模型下会回退父模型，本产品要求显式模型失败回传） |
| codex | `c38deaad74` | 高 | `codex-rs/core/src/agent/child_config.rs:1-120,249-420`；`agent/role.rs:150-220`；`tools/handlers/multi_agents_spec.rs:780`；`agent/role_tests.rs:87-88,182,528-532` | `spawn_agent` 默认继承当前模型；`resolve_spawn_agent_model_overrides` 用请求覆盖 > `agent_default_subagent_model` > 父/默认配置；显式模型在模型目录校验，角色模型覆盖写入子配置 | **采用**“请求 > 角色/画像 > 父模型”和启动前校验格式；**不采用**在解析失败时静默选择其他模型 |
| opencode | `b12e47f12d` | 高 | `packages/core/src/tool/plugin/subagent.ts:34-40,137-166,265-270` | 注释明确优先级“explicit model > agent configured model > inherited”；显式模型必须解析为可用 chat model；持久化 reasoning variant 不隐式继承 | **采用**优先级、显式模型校验、父模型继承；**不采用**把 reasoning variant 作为模型身份的一部分 |
| openclaude | `02223d95c6` | 高 | `src/utils/model/agent.ts:15-131,193-220`；`src/utils/model/test/agent.test.ts:144-292,436-490`；`src/utils/swarm/spawnMultiAgent.ts:85-105,387-394` | `getDefaultSubagentModel()` 返回 `inherit`；工具指定模型 > agent 配置模型 > 父模型；`inherit` 使用运行时主循环模型解析；非 Claude 原生 Provider 下别名可回退父模型；Hook 可改写模型 | **采用**默认继承与优先级；**不采用**Provider 不支持别名时静默继承（本产品显式模型失败须回传） |
| deepseek-harness | `e018ed8b99` | 高 | `packages/subagent/tool-subagent/README.md:77-81,99-107`；`packages/subagent/subagent-spawn-in-process/README.md:12-32,109,140`；`packages/subagent/subagent-codex/README.md:54` | 子代理继承父级 provider/model/effort/output limit；显式选择需绑定 provider+model 并做 Host 允许路由校验；可配默认路由；Codex 子代理把配置的模型原样传递且不设置 fallback | **采用**“显式才传模型、默认继承父路由、失败不隐式 fallback”的思想；**不采用**其复杂的 Host 路由授权模型（当前项目无对应控制面） |
| minimax-code | `83d6ef829e` | 高 | `packages/shared/src/subagent-model-rules.ts:1-110,180-280`；`packages/tui/CHANGELOG.md:1083` | 提供 `agent_subagent_model_rules`：按 `parentModel` 精确匹配 `targetModel`，可携带 effort/contextWindow，按规则顺序匹配；内置 Agent 未配置模型时继承当前 Session 模型 | **采用**显式模型规则可审计与父模型默认继承；**不采用**按父模型自动映射目标的隐式规则（本产品要求用户显式配置） |
| grok-build | `2bdd1d6a63` | 中 | `crates/common/xai-tool-types/src/task.rs:103-112` | `model` 为可选 slug；省略时子代理使用与父代理相同的模型；显式值必须匹配可用模型 slug；仅在用户直接要求时传 | **采用**“省略继承父模型、显式才传”的工具语义；**不采用**其本地模型 slug 目录耦合 |
| crush | `815e0190c7` | 中 | `internal/agent/agent_dispatch.go:54-98,424,482,936`；`internal/agent/agent_tool.go:123-133` | 子代理支持显式 `model`/`provider` 覆盖，运行与恢复绑定其模型；恢复模型不可用会拒绝而非静默切换 | **采用**显式模型绑定与恢复不静默换模型；**不采用**其内嵌于 dispatch 的模型选择实现 |
| gemini-cli | `65067659da` | 中 | `packages/core/src/agents/types.ts:221`；`packages/core/src/agents/local-executor.ts:688,1023,1051,1142-1178` | 每个 Agent 定义拥有 `modelConfig`，按 alias/auto 解析；未发现子代理未配置时动态继承父会话当前模型的解析链 | **不采用**其实现；仅作为“模型在 Agent 定义中显式配置”的旁证 |
| cline | `9989d14323` | 低 | `sdk/packages/core/src/extensions/tools/team/spawn-agent-tool.ts:115-160` | `spawn_agent` 传提示词、工具与回调，没有模型继承/锁定参数；模型由宿主 Agent 配置决定 | 已检查，排除为模型继承实现依据 |
| pi | `a6f957f279` | 低 | `packages/agent/src/agent.ts:93,484,552-554` | Agent 初始状态持有自身 `model`，Prompt 请求直接用当前状态模型；未发现父子继承解析 | 已检查，排除 |
| openhands | `d013c64a6b` | 低 | `src/` 检索 `subagent`/`parentModel`/`model` | 客户端/服务端以会话模型与 profile 为主；未发现子代理父模型继承与显式锁定的一等实现 | 已检查，排除 |
| qwen-code | `b41dd7011d` | 低 | `packages/core/src`、`packages/cli/src` 检索 `subagent`/`model` | 本轮未定位到与主题直接对应的父模型继承解析与显式锁定策略 | 已检查，排除 |
| aider | `5dc9490bb3` | 低 | `aider/commands.py:87-136` | 有 architect/editor/weak 多模型角色，但角色模型由用户显式指定，不是子代理继承体系 | 已检查，排除 |
| rig | `96958b725c` | 中 | `crates/rig-ecs/src/fork.rs:35-72,297-348`；`crates/rig-harness/src/main_agent.rs` | Agent/Fork 持有连接、模型与 Prompt Cache 标识，Fork 复制连接和缓存键；未见父模型动态继承 resolver | 借鉴“模型/连接是显式绑定”的抽象，不复制其 ECS 实现 |
| goose | `bdaead1654` | 低 | `references/goose` 为历史残留；`docs/references/agent-projects.md` 已记录移出参考集 | 非主流参考项，不参与本次权重与方案结论 | 已排除 |
| system-prompts-leaks | `b805324127` | 无 | 仅提示词语料目录 | 不含模型解析、恢复策略或子代理实现 | 已排除 |

## 3. 网络检索记录

检索日期：2026-12-30。内置 `web_search` 本轮不可用（返回 1113 区域/配额错误）；按规则改用实际 HTTP 获取官方文档、GitHub 页面、PyPI/crates.io API 与 arXiv 摘要页，并记录实际状态。GitHub REST API 匿名访问返回 403 rate limit，因此提交信息改用 `git ls-remote` 获取。Claude Code 官方文档在同次调研中的两次 HTTPS 抓取均因 SSL 连接失败（`code.claude.com/docs/en/checkpointing`、`docs.claude.com/en/docs/claude-code/checkpointing`），本主题的 Claude Code 证据以本地 `mods/types` 与 `CHANGELOG.md` 为主，并明确标注为“无完整源码证据”。

| 日期 | 查询词/目的 | 来源 URL/文献 | 版本/提交/年份 | 关键结论 | 用于决策 |
|---|---|---|---|---|---|
| 2026-12-30 | PyPI 核对 AgentScope / OpenAI Agents SDK / PydanticAI / LangGraph 版本与许可证 | `https://pypi.org/pypi/agentscope/json`、`.../openai-agents/json`、`.../pydantic-ai/json`、`.../langgraph/json` | AgentScope 2.0.13（Apache-2.0）；openai-agents 0.30.0（MIT）；pydantic-ai 2.85.0（MIT）；langgraph 1.3.6（MIT） | 形成外部框架对比的版本基线；均非 Rust 可直接依赖 | 外部框架对比、候选成熟度 |
| 2026-12-30 | 获取外部框架最新提交 | `git ls-remote`：agentscope、langgraph、openai-agents-python、rig、pydantic-ai | `818e574b50`、`8f0eb9294b`、`528f409c85`、`55796a73bc`、`ef5b3405d6` | 记录可复核提交；本地 rig 快照为 `96958b725c`，需注意版本差 | 调研证据、版本审计 |
| 2026-12-30 | 核对 rig-core / rig-harness 最新版本与许可证 | `https://crates.io/api/v1/crates/rig-core`、`.../rig-harness` | `0.48.0-rc.5`；MIT；rig-core 5,971,602 下载 | Rust Agent 抽象候选；不把其 ECS/实现直接引入本项目 | 候选组件矩阵 |
| 2026-12-30 | AgentScope 状态/会话机制官方文档 | `https://doc.agentscope.io/tutorial/task_state.html`（HTTP 200，58,602 bytes） | AgentScope 2.0.13 文档线；页面标注 Stable v1.0 | `StateModule` 自动注册状态，`state_dict`/`load_state_dict`，`JSONSession` 按 session ID 存取整份状态；未展示父子模型继承规则 | 外部框架对比：显式状态/模型绑定 |
| 2026-12-30 | OpenAI Agents SDK 会话与 HITL 文档 | `https://openai.github.io/openai-agents-python/sessions/`（HTTP 200，217,679 bytes）；`.../human_in_the_loop/`（HTTP 200，130,409 bytes） | openai-agents 0.30.0 | Agent 可配置自身 model；会话负责历史；未检索到子代理未配置模型时自动继承父当前模型的承诺 | 外部框架对比：不提供父模型继承协议 |
| 2026-12-30 | LangGraph 持久化/时间旅行文档 | `https://docs.langchain.com/oss/python/langgraph/persistence`（HTTP 200，282,693 bytes）；`.../use-time-travel.md`（HTTP 200，13,245 bytes） | LangGraph 1.3.6 文档线 | 持久化围绕 graph state/checkpoint，不是 agent 子代理模型选择；作为“模型选择不是状态图职责”的旁证 | 外部框架对比 |
| 2026-12-30 | FrugalGPT 论文摘要 | `https://arxiv.org/abs/2305.05176`（HTTP 200） | Chen, Zaharia, Zou，2023-05-09 | 模型级联/回退可降本增效，但属于调用方策略；显式锁定模型时必须尊重用户选择 | 理论映射：禁止隐式跨模型 fallback |
| 2026-12-30 | AI Agents That Matter 论文摘要 | `https://arxiv.org/abs/2407.01502`（HTTP 200） | Kapoor 等，2024-07-01 | 成本/准确率/可复现性必须共同报告；模型身份必须可观察 | 理论映射：记录 model/source |
| 2026-12-30 | ReAct 论文摘要 | `https://arxiv.org/abs/2210.03629`（HTTP 200） | Yao 等，2022-10-06 | 工具/子任务结果是下一轮推理的 observation；失败应作为 observation 返回调用方 | 理论映射：错误回传 main agent |

## 4. 外部 Agent 框架对比

| 框架/项目 | 版本/提交 | 架构与机制 | 依赖/组件 | 优势 | 代价/风险 | 对 OpenCreative 的适配性 |
|---|---|---|---|---|---|---|
| rig-core / rig-harness | crates.io 0.48.0-rc.5；本地 `96958b725c`；上游 `55796a73bc` | Agent 持有连接/模型等配置；`ForkAgent` 按组件 fork 规则复制连接与缓存键；未见独立的父子动态模型继承 resolver | Rust；`rig-core` 5.97M 下载，MIT | 模型是显式绑定、可持久化的运行时配置；Fork 的 Copy/Reset/Never 语义可借鉴 | 依赖 ECS 与自身抽象；直接引入会改变本项目架构边界 | 高（抽象参考）；不直接依赖 |
| AgentScope | 2.0.13；`818e574b50` | `ReActAgent` 以构造配置持有模型；`StateModule` 自动注册状态，`JSONSession` 按 session ID 保存/加载 | Python；Apache-2.0 | 状态序列化边界清晰；模型/工具是显式配置 | 无父子模型继承协议；Python 运行时无法复用 | 中（状态与显式配置参考） |
| OpenAI Agents SDK | 0.30.0；`528f409c85` | Agent 声明 `model`，Runner/RunConfig 负责执行；session 持久化对话；HITL 用 `RunState` 序列化；没有父模型继承的专门 resolver | Python；MIT | 显式模型与运行状态分离；错误/中断可回传调用方 | 子代理/工具调用模型策略需上层自行编排 | 中（显式模型与错误传播） |
| LangGraph | 1.3.6；`8f0eb9294b` | 图状态、checkpoint、节点执行与持久化分离；无“agent 子代理模型继承”机制 | Python/TS；MIT | 证明模型选择属于执行器/Agent 定义而非状态图持久化 | 不覆盖本主题的模型选择策略 | 低（仅作边界对照） |
| PydanticAI | 2.85.0；`ef5b3405d6` | 类型化 Agent，模型由 Agent/运行配置提供；本轮仅核对元数据，未纳入源码级模型继承对比 | Python；MIT | 显式类型配置 | 未检索到与父模型继承/显式锁定直接对应的一等机制 | 低（记录候选与排除理由） |

## 5. 理论基础、论文与标准映射

| 论文/标准/报告 | 作者/机构/年份 | 核心结论 | 落地映射 | 不适用边界 |
|---|---|---|---|---|
| ReAct（arXiv:2210.03629） | Yao 等，2022 | 模型根据外部观察交替推理与行动；工具结果进入下一轮观察 | 子代理失败（模型不可用/无额度）作为工具错误 observation 回传给 main agent，由 main agent 决定改派、自行处理或停止 | 论文不规定多租户模型配额与审批；本项目需额外做错误分类与脱敏 |
| FrugalGPT（arXiv:2305.05176） | Chen, Zaharia, Zou，2023 | 模型级联/回退可优化成本与质量，但依赖调用方策略与误差预算 | 仅对**未显式配置模型**的继承路径保留普通恢复 fallback；显式模型必须先满足用户意图，禁止隐式替换 | 论文的查询路由/评分器不适用于“用户已固定模型”场景 |
| AI Agents That Matter（arXiv:2407.01502） | Kapoor 等，2024 | Agent 评估必须同时报告成本、准确率与可复现条件 | 在 `SubagentStarted`/`SubagentCompleted` 记录生效模型与来源；测试用确定性 Provider 验证不切换模型与调用次数 | 论文不提供具体 Rust 架构；只提供评估与可观察性约束 |

## 6. 候选开源组件成熟度矩阵

本主题不需要新增第三方 crate。候选是运行期配置/解析实现路径；外部框架不直接作为依赖。

| 候选 | 版本 | 许可证 | stars/下载量/生产采用 | 最近 release/commit | 维护与安全 | 功能/协议覆盖 | 测试/文档 | 适配性 | 参考 Agent 采用 | 结论 |
|---|---|---|---|---|---|---|---|---|---|---|
| `SettingsProvider` + `TransformedSettings`（现有） | 仓库当前 | 项目许可证 | 项目内生产代码路径 | `HEAD f74b183` | 已有派生视图与热更新 | 可覆盖 `default_model`，但不能表达来源/锁定/技能覆盖策略 | 已有设置测试 | 高（作为末端执行层） | 本项目既有 | **采用**为执行层，不单独承担解析 |
| `SessionSettingsResolver` + `ConfigScopeResolver`（现有） | 仓库当前 | 项目许可证 | 项目内生产代码路径 | `HEAD f74b183` | 已有项目/模式/画像/会话作用域解析 | 解析父会话默认模型；无法读取父循环瞬时 `effective_model` | 已有作用域测试 | 高（作为父模型回退来源） | 本项目既有 | **采用**为父模型解析来源之一 |
| 新增 `SubagentModelResolver` 端口 + 默认实现 | 计划 0.1.0 | 项目许可证 | 新领域服务，非通用开源组件 | 待实施 | 纯逻辑 + 作用域读取；可测试 | 完整覆盖优先级、来源、显式锁定、父模型回退 | 计划含单元/集成测试 | 高 | 参考 Codex/OpenCode/Claude Code/OpenClaw/DeepSeek 语义 | **采用（推荐）** |
| 在 `DefaultSubagentManager::prepare` 内联 if/else | 计划 | 项目许可证 | 无独立复用 | — | 易随子代理扩展膨胀，难复用与测试 | 能短期满足优先级，但策略散落 | 需要重复测试 | 中 | 不采用 | **拒绝** |
| 把模型写进子会话 `session` 作用域配置 | 计划 | 项目许可证 | 复用配置中心 | — | 写入用户配置历史/Outbox，语义混杂；取消/重跑需清理 | 会话最高优先级可锁定模型，但污染配置中心 | 需要额外清理逻辑 | 中 | 不采用 | **拒绝** |
| 直接依赖 rig-core / AgentScope | 0.48.0-rc.5 / 2.0.13 | MIT / Apache-2.0 | 5.97M 下载 / 高 star | 2026-12-30 | 外部运行时/语言栈不匹配 | 无本项目所需父循环模型与显式锁定语义 | 成熟但与架构边界冲突 | 低（只借鉴） | 是 | **不引入依赖** |

自研边界：只实现领域解析策略、来源判定与错误分类；模型目录、Provider 调用、配置作用域解析、恢复重试均复用现有端口与组件。

## 7. 方案对比与推荐

### 7.1 备选方案

1. **方案 A（推荐）：类型化解析器 + 模型策略锁定**
   - `SubagentModelResolver` 解析优先级：请求模型 > 画像模型 > 父会话当前生效模型（工具注入的 `current_model`，否则父会话作用域解析）。
   - 生成 `ResolvedModelPolicy { model, source, parent_model, allow_fallback, allow_skill_override }`。
   - 显式配置（`request`/`profile`）时锁定模型：禁用跨模型 fallback 与 Skill 模型覆盖；同模型瞬态重试/压缩仍按原策略执行；模型不可用、鉴权失败、无额度等错误直接作为工具错误回传 main agent。
   - 继承父模型时保持普通恢复策略；在 `SubagentStarted` 事件记录模型与来源。
   - 收益：完全符合用户要求；可审计、可测试；不新增依赖/表/配置项（复用 `recovery.fallback_models` 但显式路径忽略）。
   - 代价：需要贯通 `ToolContext -> SubagentRequest -> LoopRequest -> LoopState/RecoveryInput` 的模型策略，改动面较广。
2. **方案 B：仅清空子代理 `recovery.fallback_models`**
   - 收益：改动小。
   - 代价：无法阻止 Skill 的 `model` 覆盖显式模型；没有 `model_source` 可审计；父模型继承仍需额外作用域逻辑；容易产生“看似锁定、实际被 Skill 改走”的漏洞。
3. **方案 C：显式模型完全禁用所有错误恢复**
   - 收益：错误路径最严格。
   - 代价：流中断、输出截断等同模型瞬态问题也不恢复，子代理成功率下降；与“不要自动切换模型”的原始要求不一致。

### 7.2 推荐方案

- 推荐：**方案 A**。
- 默认选择：无显式配置时继承父当前模型；显式配置时锁定模型、禁止跨模型 fallback 与 Skill 覆盖；模型错误回传 main agent，不自动切换、不自动探测配额。
- 放弃其他方案的原因：B 存在策略绕过；C 过度收紧且损伤可用性。
- 自研边界：仅领域解析/策略类型；不重写 Provider 模型目录、配置解析、恢复策略框架。

## 8. 用户确认

- 确认方式：用户已在后续对话中明确确认“全部按推荐方案 A 执行”；实现前未启动编码，符合选项确认门禁。
- 确认结果：已确认方案 A（父当前模型继承、显式模型锁定、错误回传 main agent）。
- 关联 ADR：`docs/adr/0037-subagent-model-resolution.md`（已接受）。

## 9. 实现边界、风险与不采纳项

- 目标：
  - `SubagentModelSource` 与 `ResolvedModelPolicy` 类型化，来源/锁定策略随子代理进入 `LoopRequest`，并写入 `SubagentStarted` 事件。
  - 父循环当前模型与策略从 `ToolStep` 的 `LoopState::effective_model()`/`model_policy` 合成后注入 `ToolContext.current_model_policy`/`SubagentRequest.parent_policy`；缺失时回退父会话作用域解析。
  - `DefaultRecoveryPolicy` 接受 `allow_model_fallback`，显式模型下 `SwitchModel` 永不产生；`LoopState::effective_model()` 在锁定时忽略 Skill 覆盖与恢复切换。
  - 错误在 foreground 工具结果与 background 完成通知中都包含失败类别与模型来源，供 main agent 决策；不包含密钥/请求头。
- 非目标：不实现按供应商目录自动选择最便宜模型；不实现“显式模型失败后询问用户再切换”的自动流程；不改变子代理深度/并发/预算语义。
- 风险：
  - `LoopRequest`/`StateMachineAgentLoop` 的模型策略需要与 Skill 覆盖、恢复状态、fork/子代理复用保持一致；修改时需回归所有 `effective_model` 调用点。
  - 父循环当前模型在子代理工具调用时是否已受 fallback 影响需以实际 `effective_model()` 为准；测试覆盖 fallback 后的继承场景。
  - 模型标识可能包含 provider 前缀/自定义 ID；仅做非空、长度与控制字符校验，不做过窄的白名单，实际不可用由 Provider 返回并回传。

## 10. 验收与回归计划

- 新增测试（集中到 `crates/oc-core/tests/` 与 `src/testing/subagent/`，不堆叠生产文件测试）：
  1. 无请求/画像模型：子代理调用父会话当前模型；父会话在子代理创建后切模型不影响已创建子代理。
  2. 优先级：请求模型 > 画像模型 > 继承父模型；空白/非法模型被拒绝。
  3. 显式模型 + 全局 `recovery.fallback_models`：过载/不可用/无额度错误不触发 `SwitchModel`，Provider 只收到显式模型的请求，错误回传父代理。
  4. 显式模型 + Skill `model` 覆盖：子代理仍使用显式模型。
  5. 继承模型 + 全局 fallback：按既有恢复策略工作。
  6. 嵌套子代理继承其直接父代理（子代理）的当前模型。
  7. `SubagentStarted` 事件含 `model`/`model_source`/`parent_model`，不含敏感信息。
- 回归：`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --offline -- -D warnings`、`cargo test --workspace --offline --exclude oc-sandbox-native`、`cargo xtask schema --check`（若事件/协议载荷常量变化）。
