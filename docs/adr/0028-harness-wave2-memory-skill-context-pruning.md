# ADR-0028：Harness Wave 2——旧工具结果裁剪、长期记忆搜索与 Skill 扩展字段

- 状态：已接受（2026-12-30）
- 日期：2026-12-30
- 决策者：OpenCreative 团队
- 调研：`docs/research/20261230-harness-wave2-memory-skill-pruning.md`
- 设计：`docs/design/harness/19-记忆搜索、技能扩展与工具结果裁剪.md`

## 背景

Wave 1（ADR-0027）完成后，Harness 仍有三个高影响缺口：

1. 长会话中较早的工具结果持续占用上下文窗口，只在 token 超限时触发有损摘要压缩，缺少低成本、不修改历史的投影前裁剪。
2. 长期记忆只有模型步自动召回（`recall_memory`），模型无法在需要时主动检索、核实或引用已有记忆。
3. Skill 只解析 Agent Skills 标准字段，遇到 Claude Code 的 `model` / `disable-model-invocation` 扩展字段或未知字段会整条丢弃；技能模型覆盖与恢复 fallback 存在优先级冲突，可能反复切回已失败模型。

## 决策

1. **旧工具结果裁剪（投影前微压缩）**
   - 新增纯函数 `harness::context::prune_tool_results(messages, keep_recent, prune_chars)`：只处理 `MessageRole::Tool` 消息；除最近 `keep_recent` 条之外、内容超过 `prune_chars` 字符的结果替换为带原字符数与恢复指引的占位文本；`prune_chars == 0` 关闭裁剪。保留 `tool_call_id` 等元数据，不修改持久化消息。
   - `context_step::load_model_messages` 在每次模型步与压缩后重载时执行裁剪；不改变 SQLite 消息、快照与事件。
   - 新增配置 `harness.tool_result_keep_recent`（默认 6，范围 1..=100）与 `harness.tool_result_prune_chars`（默认 4000，0..=1_000_000），进入 baseline 种子、`RuntimeConfig`、`HarnessSettings` 与 session 作用域覆盖。
   - 对齐依据：OpenClaude `microCompact.ts` 的旧工具结果清除、Codex `executed_tool_calls` 采样前裁剪元数据、AgentScope Context 的 tool-result offload；不采用其缓存编辑/LLM 选摘机制。

2. **长期记忆搜索工具 `memory_search`**
   - 协议新增 `tools::MEMORY_SEARCH = "memory_search"`；新增一工具一目录 `harness/tools/memory/search.rs`，实现统一 `Tool` 接口。
   - 输入 `query`（必填）、`scope`（`user|project|session`）、`kind`（`preference|fact|decision|procedure`）、`limit`（1..=50）；输出条目 `id/scope/kind/importance/pinned` 与正文（每条截断 1200 字符）。
   - 行为：`memory.enabled=false` 返回工具级错误；查询词经 `query_terms` 归一化且空查询拒绝；省略 scope 时有会话则使用 `recall_scopes`（user+project+session），无会话只查 user+project；检索经 `HybridMemoryRetriever`（词面+可选语义），按 kind 过滤后用 `DefaultMemoryRanker` + `ExponentialMemoryDecay` 排序取 limit。
   - `ToolContext` 新增 `clock: Arc<dyn Clock>` 端口并由 `ToolExecutor` 注入，工具禁止直接读取系统时间；`BuiltinToolDeps` 新增 `memory_retriever`，Harness 组合根注入 `LoopRuntime.memory_retriever`，为空时不注册工具。
   - 默认只读策略放行；`work`/`design` 模式白名单与 `explore`/`plan` 只读子代理白名单加入 `memory_search`。

3. **Skill 扩展字段与宽松加载**
   - `FileSkillCatalog` 改用 `agent_skills::LenientSkillDirectory` 加载，允许 Claude Code 风格未知 frontmatter 字段并忽略，不再因扩展字段整条丢弃技能。
   - 使用 `agent-skills` 既有传递依赖 `serde_yml`（提升为直接依赖，workspace 固定 `=0.0.12`）解析扩展字段：`model`（非空、≤256 字符、无控制字符）与 `disable-model-invocation`（布尔）；`metadata.model` 作为 `model` 后备来源。
   - `disable-model-invocation: true` 的技能不进入模型可见技能索引，`load_skill` 工具返回明确错误拒绝加载（用户显式路径仍可通过 `SkillCatalog` 读取）。
   - 加载带 `model` 的技能后，本 turn 后续模型调用使用该模型；`load_skill` 输出标注模型覆盖。

4. **恢复 fallback 与技能模型覆盖优先级**
   - `RecoveryState` 新增显式 `model_switched` 标志与 `record_attempted_model`；`switch_model` 置位 `model_switched`。
   - `LoopState::effective_model` 不变量：恢复 fallback 已切换时以 `recovery.model()` 为准；否则最近加载 Skill 的模型覆盖优先，最后回退 `recovery.model()`。
   - 模型步在每次恢复决策前记录实际尝试过的模型，防止 fallback 链再次选中已失败模型导致重试循环。

## 不变式与后果

- `PROTOCOL_VERSION` 保持 `0.1.0`；不保留任何兼容别名、旧配置键或旧行为分支。
- 不新增数据库表/列；不改变 SeaORM DDD 分层；配置种子总数 163 → 165；内置工具实现 54 → 55（静态内置 49 → 50，MCP 动态工具 5 不变）。
- 裁剪仅作用于模型投影，日志/快照/审计仍保留原始工具结果，满足只追加与可恢复要求。
- 收益：长会话上下文压力下降；模型可主动检索长期记忆；Claude Code 风格技能可直接使用且不会因未知字段丢弃；恢复 fallback 不再被技能模型覆盖卡死。
- 风险：裁剪按字符近似而非 token，阈值需按模型与场景调优；未知 frontmatter 字段被静默忽略可能掩盖拼写错误；`model` 覆盖依赖 Provider 支持该模型，失败时由恢复策略 fallback。
