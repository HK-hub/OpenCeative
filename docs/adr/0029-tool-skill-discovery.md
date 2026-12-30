# ADR-0029：工具发现（`tool_search`）与技能发现（`skill_search`）

- 状态：已接受（2026-12-30，采用方案 B）
- 日期：2026-12-30
- 决策者：OpenCreative 团队
- 调研：`docs/research/20261230-tool-skill-discovery.md`
- 设计：`docs/design/harness/20-工具与技能发现机制.md`

## 背景

1. `oc-core` 原先每次模型请求都携带注册表全部工具定义（内置工具 + 全部 MCP 工具），系统提示词 tools section 也全量渲染；MCP 工具增长后上下文成本持续上升。主流 Agent（Claude Code、OpenClaude、Codex、Qwen Code、PydanticAI、OpenAI Agents SDK、MiniMax Code、Rig、Pi、DeepSeek Harness、Grok Build）已普遍采用 deferred tool + `tool_search`。
2. 技能索引受 `skills.max_tokens` 限制且截断后不提示遗漏，`load_skill` 只能按精确名称加载；Codex `skills.list`、PydanticAI `list_skills`、OpenClaude `DiscoverSkills`、Meta `muse.skill_search` 提供同类发现能力。
3. 用户评估后选择 **方案 B**：不做会话级激活持久化，避免历史会话在版本升级后无法使用新工具；激活工具只按所选 Agent 模式/具体 Agent 的白名单限制（code/work/design/team 及未来 creative 等模式可有不同工具集）。

## 决策

1. 命名采用 `tool_search` 与 `skill_search`（与 `memory_search`、`load_skill` 及主流 `tool_search` 一致），不保留 `find_tool`/`find_skill` 兼容别名。
2. 引入 `ToolExposure`/`search_hint`、`ToolCatalog`/`RegistryToolCatalog`、`ToolExposurePolicy`；MCP 工具通过 `McpToolAdapter::exposure()` 默认延迟，`tools.deferred_tools`（默认 `["mcp__*"]`）与 `tools.always_load_tools` 支持 glob 配置；`tool_search` 支持 `select:` 多选、关键词 BM25、`+required`、`mcp__<server>` 前缀与 `limit`。
3. 采用 `ToolActivation` 端口 + `InMemoryToolActivation`：每 turn 在 `LoopState` 创建独立激活集合，turn 结束释放；**不新增数据库表、不持久化激活**。模型直接调用延迟工具时由 `DefaultToolExecutor` 自动激活（幂等）。
4. 工具候选集合严格受 `模式 ∩ Agent 画像 ∩ 已加载 Skill 白名单` 过滤（`tool_step` 把 `effective_allowed_tools()` 注入 `ToolExecutionRequest`/`ToolContext`）；发现原语 `load_skill`/`skill_search`/`tool_search` 保留，但搜索结果只暴露白名单内工具。
5. 引入 `skill_search`：只返回模型可见技能名称与描述（过滤 `disable-model-invocation`），不返回正文；修复技能索引省略提示（`SkillIndexSelection` + `render_skill_index(skills, omitted)`）。
6. 复用 `bm25 = "=2.3.2"`（MIT，Codex/Grok Build 已验证）+ 轻量 `DiscoveryTokenizer`（中英文分词）；复用 `globset = "=0.4.22"`（已在 Cargo.lock）做延迟 glob；不引入 `tantivy`/SQLite FTS5。
7. 新增配置（种子 165 → 171）：`tools.tool_search_enabled`、`tools.deferred_tools`、`tools.always_load_tools`、`tools.tool_search_default_limit`、`skills.search_enabled`、`skills.search_default_limit`；进入配置中心 seed/RuntimeConfig/HarnessSettings/作用域覆盖，支持按模式/Agent Profile 覆盖。
8. 白名单/策略：`tool_search`/`skill_search` 只读默认可放行；work/design 模式与子代理只读画像包含；`effective_allowed_tools` 始终保留发现原语。

## 不变式与后果

- `PROTOCOL_VERSION` 保持 `0.1.0`；不保留兼容别名/旧行为分支；不修改 `oc-agent` 纯状态机约束。
- 无数据库表/迁移变更；激活状态不持久化，跨 turn/重启需重新搜索（用户明确的取舍：工具集随模式/画像与版本更新自然演进）。
- 工具/技能描述视为不可信元数据，输出限长并提示不可执行；搜索不绕过允许列表/策略/审批。
- 配置种子 165 → 171；`Tool` 实现 55 → 57（静态内置 50 → 52，MCP 动态 5 不变）；协议仅新增常量。
- 已同步 `docs/design/harness/README.md`、`docs/adr/README.md`、调研记录与 `agent-verified-components.md`。
