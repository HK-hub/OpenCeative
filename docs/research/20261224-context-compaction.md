# 调研：上下文压缩与长会话可用性

- 日期：2026-12-24
- 关联需求/ADR：`docs/requirements/02-公共内核需求.md`、`docs/design/v3/02-协议与数据模型.md`
- 参考快照：`docs/references/agent-projects.md`

## 问题与约束

当前 `StateMachineAgentLoop` 每次把会话全部消息投影给模型，长会话会突破上下文窗口导致请求失败。需要在不破坏原始历史与审计的前提下，支持手动压缩与自动压缩，并让后续 turn 使用摘要 + 最近保留段重建模型上下文。

约束：压缩必须是 append-only 事件；原始消息不可删除/改写；Rust Core；无 OS 沙箱；未知或未配置 Provider 时不得静默伪造压缩成功。

## 参考对比

| 项目 | 压缩触发 | 摘要与边界 | 上下文重建 | 启示 |
|---|---|---|---|---|
| Pi | `contextTokens > contextWindow - reserveTokens` 或 `/compact`；默认保留最近约 20k token | 生成 `CompactionEntry`，保存摘要 + `firstKeptEntryId` + 原 token 数 + system/tool checkpoint | 最新 compaction 摘要 + 保留段 + 其后消息 | 摘要事件化、保留起点与原始历史不可变 |
| Codex | `context_manager`/`compact*` 系列按预算与模型限制触发 | 有 token 预算、保留工具输出与摘要恢复路径 | 通过 history/rollout 重建 | 压缩必须按预算控制输入与摘要输出 |
| OpenCode | Provider 协议级 compaction/checkpoint（如 Responses compact），并作为会话步骤结果处理 | 支持溢出恢复、checkpoint 与失败重试 | Runner 在下一步前替换请求上下文 | 压缩应纳入步骤状态与事件，而非页面逻辑 |
| Goose | `oi-kit-agent` 独立 compaction 模块 | 生成摘要与布局 | 会话状态机加载压缩后历史 | 压缩是 Agent 内核组件 |

## 决策

交互提问工具在 Default 模式下不可用，按推荐方案实施并在本文件留痕：

- 新增 `HarnessSettings` 压缩配置：`auto_compact`、`context_window_tokens`、`reserve_tokens`、`keep_recent_tokens`、`max_compaction_input_chars`；有效上下文预算 = `context_window_tokens - reserve_tokens`。
- Token 估算采用保守近似（2 字符/token + 消息/摘要/工具 schema 开销）；后续可替换为模型 tokenizer。
- 触发：`turn.start` 每次 `CallModel` 前检查阈值自动压缩；新增 `session.compact` 手动压缩 RPC（需有效 controller）。
- 算法：按 `keep_recent_tokens` 从最近消息回扫确定保留起点；更早消息生成中文摘要；摘要请求不携带工具声明；摘要为空或不匹配时返回错误，不写假记录。
- 持久化：向 `compactions` 表追加记录并追加 `ContextCompacted` 事件，原始消息保持完整；上下文投影 = 系统提示 + 最新摘要 + 保留起点之后的消息。
- 可配置 Provider：CLI 支持 `--model`、`--base-url`（`OPENCREATIVE_MODEL`/`OPENCREATIVE_BASE_URL`）；检测 `OPENAI_API_KEY` 时启用 `OpenAiChatProvider`。

## 不纳入本轮

- 精确模型 tokenizer 与 provider 原生 compact 端点；
- 会话树分支摘要（branch summarization）与多级摘要增量合并；
- 检索式长期记忆/RAG；
- `glob`/`grep`、MCP、流式事件等后续批次，在下一批继续按调研流程决定。
