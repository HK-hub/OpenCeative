# 调研与决策：Harness P1 能力补齐批次

- 日期：2026-12-29
- 关联设计/ADR：`docs/design/harness/16-核心Harness缺口审计与补齐方案.md` §4、`docs/adr/0024-harness-p1-capabilities.md`
- 用户确认：用户要求继续完成全部未覆盖 P1 能力后再停止；本批按推荐方案直接落地并补测试。
- 结论：在既有端口与依赖上补齐工具层、压缩、Prompt/Memory 管理、子代理 fork/Profile、错误恢复 fallback 链、任务删除/过滤与后台批量等待；不引入新第三方依赖。

## 1. 本地参考与网络核对

| 项目/来源 | 提交/版本 | 证据/结论 |
|---|---|---|
| codex | `c38deaa` | `references/codex/codex-rs/app-server/` 与 `core/src/`：事件/审批/流式；本批沿用其请求关联与背景任务语义 |
| rig | `96958b7` | `crates/rig-tools/`、`docs/agent/context.md`：工具端口、AGENTS.md、技能渐进披露 |
| opencode | `b12e47f1` | `packages/core/src/session/`、`specs/v2/`：Todo/子会话/事件投影；本批对齐其子代理上下文与任务细节 |
| claude-code | `ff48a07` | `mods/types/claude-code.d.ts` + system-prompts-leaks：read/grep/edit 行范围、输出模式、Todo/通知语义 |
| openclaude | `02223d9` | `src/query.ts`、`src/utils/tokenEstimation.ts`：压缩恢复与结构化摘要 |
| agent-skills | `0.4.0` | 官方 frontmatter 规范；Skill 元数据透传不手写解析 |
| JSON-RPC 2.0 / AgentScope / LangGraph 文档 | 2026-12-29 直连 HTTP 200 | 请求关联、通知流、streaming/interrupt 分离（见上一批调研记录） |

> 其余 `references/` 项目（aider、cline、crush、deepseek-harness、gemini-cli、goose、grok-build、minimax-code、openhands、pi、qwen-code、system-prompts-leaks）已在本轮审计与上一批调研中核对；与本批直接相关的方案均以 Codex/Rig/OpenCode/OpenClaude/Claude Code 为主证据，不相关项目继续保留排除记录。

## 2. 方案与自研边界

- **工具层**：`read_file` 行范围/行号、`grep` content/files_with_matches/count、多行、文件类型与 head_limit、`edit_file` 多编辑与 `WorkspaceFs::write_atomic` 原子替换；`task_delete` 与 `background_wait` 新增工具（内置工具 47 → 49）。
- **压缩**：`ProviderSummaryGenerator` 结构化 JSON 摘要归一化为 Markdown 分节；转录渲染对旧工具结果做 2k 字符清理；`harness.compaction_model` 独立摘要模型配置（配置种子 136 → 137）；`PreCompact`/`PostCompact` Hook 可阻断/注入/观察。
- **Prompt / Memory**：`prompt.list`/`prompt.preview` 与 `memory.list`/`memory.delete` RPC，复用现有 `PromptRegistry` 与 `MemoryStore`。
- **子代理**：`fork_context` 复制父会话消息（上限 200 条）；Profile 支持 `model` 与 `max_model_calls` 配置。
- **错误恢复**：`recovery.fallback_models` 多模型链，按顺序跳过当前/已尝试模型，不引入新依赖。
- **任务/后台**：`task_delete` 依赖保护与 `task_list` 状态过滤（工具 + `task.list`/`task.delete` RPC）；后台 `wait_terminal` 端口与批量等待工具。
- 不新增依赖；所有新增协议 DTO 由 `oc-protocol` 生成 schema；测试集中放置于 `crates/oc-core/tests/`。

## 3. 未纳入本批的 P1/P2

- Provider 多模态 content parts、provider-native search、模型目录云端刷新。
- Memory 向量/语义检索与自动提炼、Team worker 重启恢复/ReviewGate、Worktree merge/PR、Subagent worktree 隔离与跨重启恢复。
- MCP OAuth/企业认证、sampling/elicitation、Tasks 扩展、ACP/Sidecar；命令 Hook 配置化与审批永久规则。

## 4. 验收

- 新增 `tool_use_features.rs`、`compaction_upgrade.rs`、`catalog_rpc.rs`、`subagent_fork.rs`、`background_wait_tool.rs`、`task_delete_filter.rs` 测试。
- Eval cassette 重录回放；`cargo xtask schema --check`、`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --offline -- -D warnings`、`cargo test --workspace --offline --exclude oc-sandbox-native`、`cargo doc --workspace --no-deps --offline`。
