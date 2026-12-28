# 技术调研与选型规范

本规范解释 `docs/rules/reference-research.md` 的执行方法，适用于所有模块、组件、算法、架构、协议、存储、UI/TUI/桌面、依赖与工程设施决策。

## 调研目标

调研不是“找一个项目照搬”，而是回答四个问题：

1. 参考 Agent 与外部主流 Agent 分别如何解决同一问题，真实源码/文档证据是什么？
2. 相关理论、论文与标准如何定义问题和边界，有哪些已验证或争议结论？
3. 有哪些高 star、持续维护、生产验证的开源组件/SDK/工具可复用，成熟度和许可证如何？
4. OpenCreative 在本地优先、Rust Core、多客户端、多模式、安全可审计约束下应选什么，为什么不选其他方案？

## 强制触发与 Skill

- 任何非机械改动编码前 **MUST** 执行 `docs/rules/reference-research.md` 全流程，并加载项目 Skill `technical-selection-research`。
- Skill 位置：`.agents/skills/technical-selection-research/SKILL.md`、`.claude/skills/technical-selection-research/SKILL.md`、`.opencode/skills/technical-selection-research/SKILL.md`，三处内容保持一致。
- 纯格式、重命名或 ADR 已锁定的细节可跳过选项询问，但不能跳过事实核对。

## 本地参考 Agent 覆盖

默认遍历 `references/` 全部项目（以 `scripts/agent-references.json` 与 `docs/references/agent-projects.md` 为准）：

- 15 个本地快照：Codex、OpenCode、OpenClaude、DeepSeek Harness、Rig、Grok Build、MiniMax Code、Pi、Gemini CLI、Aider、Cline、OpenHands、Claude Code、Qwen Code、Crush。
- 每个项目记录提交号、证据路径、机制/模式/算法/依赖/测试、可借鉴项与不适用项。
- 不相关项目逐项写明“已检查，无对应实现/不适配”的原因与检查路径，禁止静默跳过。

## 外部网络检索（每次实施前必须执行）

### 必查来源

1. **官方文档与规范**：协议规范、SDK 文档、Schema、迁移指南、官方安全公告、定价/配额/弃用说明。
2. **代码与发布记录**：高 star 仓库源码、releases/tags、commit 活跃度、issue/PR、CI、许可证、依赖清单、安全公告。
3. **外部 Agent 框架**：本地 `references/` 之外至少选择 3 个与主题直接相关的项目做文档/源码级对比，越多越好；以下候选权重相同（列举顺序仅表示默认精读优先级），按主题选择并记录排除理由：
   - rig / rig-core（同时核对本地 `references/rig` 与最新版本；架构抽象、Ports/Adapters、AgentRun 状态机主题默认首读）
   - AgentScope（`agentscope-ai/agentscope`；arXiv:2402.14034、2508.16279；每次核对最新 commit）
   - LangGraph / LangChain
   - AutoGen / Microsoft Agent Framework
   - Semantic Kernel
   - OpenAI Agents SDK
   - PydanticAI
   - Mastra
   - CrewAI
   - LlamaIndex / Haystack
4. **理论与前沿论文**：arXiv、ACM/IEEE、官方研究/工程报告。常用基础文献包括 ReAct（arXiv:2210.03629）、CoALA（arXiv:2309.02427）、AI Agents That Matter（arXiv:2407.01502）、SWE-bench/SWE-agent（arXiv:2310.06770、2405.15793）及 AgentScope 等近年前沿工作；每次仍须按主题检索最新相关论文。
5. **工程实践与风险证据**：生产事故复盘、基准测试、安全研究、许可证/供应链分析。

### 检索记录格式

调研记录中必须保存可复核检索日志：

| 日期 | 查询词/检索目的 | 来源 URL 或文献 | 版本/提交/年份 | 关键结论 | 用于哪项决策 |
|---|---|---|---|---|---|
| YYYY-MM-DD | `...` | `https://...` | vX.Y / commit / arXiv id | ... | ... |

### 可信度分层

1. 本地参考 Agent 源码/测试、官方规范、官方 SDK 文档、论文原文；
2. 官方发布说明、issue/PR、权威工程报告、大型生产项目源码；
3. 第三方博客、榜单、社区讨论仅作线索，不得单独支撑关键结论。

只读 README 的结论标记“文档层证据”；涉及实现机制、失败路径、并发/恢复、协议边界必须有源码/测试/规范证据。闭源项目标记“无源码证据”。

## 理论与论文落地

不能只列论文链接。每个理论来源必须写清：

1. 论文/标准解决的问题、核心模型或结论；
2. 与当前模块的对应关系；
3. 哪些结论被采用到接口/算法/状态机/流程/测试；
4. 哪些前提在 OpenCreative 不成立，因此不采用或需裁剪。

非纯机械的架构、算法、状态机、上下文/压缩/记忆、调度、评测、安全、交互设计至少引用 2 个一手理论/标准来源；纯工程集成至少引用 1 个官方规范/权威工程报告并说明理论维度不适用原因。

## 开源组件成熟度矩阵

存在候选组件时，至少对比 5 个候选或列出全部检索到的候选及排除理由。矩阵字段固定：

| 候选 | 版本 | 许可证 | stars/下载量/生产采用 | 最近 release/commit | 维护与安全 | 功能/协议覆盖 | 测试/文档 | 与 OpenCreative 适配 | 参考 Agent 采用 | 结论 |
|---|---|---|---|---|---|---|---|---|---|---|

- stars 仅用于初筛，不能单独作为正确性证据；必须记录实际生产采用与维护状态。
- 许可证不兼容或安全供应链风险必须明确写出。
- 记录版本/提交与检索日期，避免使用过期记忆。
- 参考 Agent 已采用组件优先；若外部框架或高星组件更优，必须说明为何偏离参考 Agent 方案。

## 推荐格式

使用 `docs/research/0000-template.md`，至少包含：

```markdown
# 调研与决策：主题

- 日期：
- 关联规则/ADR/设计：
- 调研结论：

## 1. 问题与约束
## 2. 本地参考 Agent 全量调研
## 3. 网络检索记录
## 4. 外部 Agent 框架对比
## 5. 理论基础、论文与标准映射
## 6. 候选开源组件成熟度矩阵
## 7. 方案对比与推荐
## 8. 用户确认
## 9. 实现边界、风险与不采纳项
## 10. 验收与回归计划
```

## 判定标准

- 不把“某项目这样做”直接等同于“我们应该这样做”；
- 不把 star 数当作正确性证据；
- 不把旧调研记录当作最新事实，必须重新核对版本与安全公告；
- 推荐必须说明 OpenCreative 的独特约束：本地优先、Rust Core、多客户端、多模式、可审计、跨平台与安全边界；
- 存在成熟方案时，自研必须附 ADR 级理由与替代方案对比；
- 调研证据缺失或没有用户选项确认时，不得进入实现；
- 禁止最小演示、玩具实现和只覆盖 happy path。
