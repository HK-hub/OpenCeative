# 调研与决策：Cron 暂停/恢复与工具结果事件原子性

- 日期：2026-12-30
- 关联设计：`docs/design/harness/24-Cron控制与工具结果原子性.md`
- 关联 ADR：`docs/adr/0033-cron-controls-and-tool-result-atomicity.md`
- 关联规则：`AGENTS.md` 第 9、10 节、`docs/rules/reference-research.md`
- 用户要求：继续推进剩余清单（Cron pause/resume、工具结果与 `ToolCallCompleted` 同事务等）。

## 1. 问题与约束

- 问题 1（Cron 生命周期不完整）：当前 `CronStatus` 只有 `Active/Done`，工具仅 `cron_create/cron_list/cron_delete`，RPC 仅 `cron.list/cron.delete/cron.run_now`，无法暂停长周期任务并在稍后恢复；主流调度器（OpenCode/DeepSeek job、cron 系统）均提供 pause/resume 状态与恢复时重算下一次触发。用户清单中明确列出 `Cron pause/resume`。
- 问题 2（工具结果与完成事件非原子）：`ToolExecutor` 在返回前直接追加 `ToolCallCompleted` 事件，而工具结果消息与 RunSnapshot 在 `driver/tool_step` 的另一个 `UnitOfWork` 中提交；若消息/快照事务提交失败（例如存储不可用），事件已落库但工具结果丢失，违反 `AGENTS.md` 第 7.5 条“多语句写操作必须在 Repository 内同一事务完成”与事件溯源一致性要求。用户清单中明确列出“工具结果与 `ToolCallCompleted` 同事务”。
- 约束：不新增依赖/配置种子/数据库列（Cron 状态复用现有 `status` 文本列）；`PROTOCOL_VERSION` 保持 `0.1.0` 并重新生成 schema；Cron pause/resume 幂等且终态（Done）拒绝；恢复从当前注入时钟重算下一次触发，过期任务拒绝恢复；工具结果消息 + `ToolCallCompleted` + 快照在同一 UnitOfWork 提交/回滚。

## 2. 本地参考 Agent 全量调研

快照日期：2026-12-30。

| 项目 | 提交号 | 相关性 | 证据/检查路径 | 结论 |
|---|---|---|---|---|
| codex | `c38deaa` | 中 | `codex-rs/state`（SQLite 状态事务）、`codex-rs/app-server`（事件与 rollout 一致性） | 状态与事件同事务/顺序追加是通用实践；采用事务原子性思路 |
| opencode | `b12e47f1` | 中 | `packages/core/src/session/{projector.ts,message-updater.ts}`、`packages/core/src/job`（定时/后台作业状态机） | 作业存在暂停/恢复类状态流转；会话消息与投影事件保持一致性；采用“暂停不触发、恢复重算”语义与同事务落库思想 |
| deepseek-harness | `e018ed8b` | 中 | `packages/jobs-local`、`packages/goal`、`packages/sdk/server` | 本地作业有生命周期状态与恢复；无直接可复用组件（TS 运行时不同） |
| claude-code | `ff48a07` | 低 | `CHANGELOG.md` 调度/后台任务相关记录 | 后台/计划任务需可取消/暂停；无公开 Rust 实现可复用 |
| openclaude | `02223d9` | 低 | `src/` 调度与查询 | 无独立 cron pause/resume 源码证据；排除实现复用 |
| qwen-code | `b41dd701` | 低 | `packages/core/src` job/scheduler 检索 | 无直接 cron pause/resume 实现；排除 |
| grok-build | `2bdd1d6` | 低 | `xai-grok-shell` 会话与工具事件 | 无 cron 控制证据；排除 |
| minimax-code | `83d6ef8` | 低 | 检索 | 无对应实现；排除 |
| rig | `96958b7` | 低 | 检索 | 无对应实现；排除 |
| pi / crush / cline / gemini-cli / aider / goose / openhands / system-prompts-leaks | 见快照 | 低 | 各仓检索 `cron`/`pause`/`schedule` | 无直接对照实现或仅提示词语料；已检查排除 |

## 3. 网络检索记录

检索日期 2026-12-30（`web_search` 不可用，`Invoke-WebRequest` 抓取）：

| 来源 | 结论 |
|---|---|
| `https://arxiv.org/abs/2210.03629`（ReAct，HTTP 200） | 工具观察与事件反馈驱动下一步；工具结果与事件丢失会破坏可追溯性 |
| `https://arxiv.org/abs/2309.02427`（CoALA，HTTP 200） | 情节记忆需完整记录行动与观察；支持“结果 + 完成事件同事务” |
| `https://raw.githubusercontent.com/openai/openai-agents-python/main/README.md`（HTTP 200） | Runner 循环中工具执行结果与错误统一回传，支持原子化记录语义 |
| Claude Code / Codex 官方文档 | 本轮 TLS 抓取失败（EOF/0 bytes）；改用本地 `references/` 源码与既有调研记录交叉验证 |

## 4. 外部 Agent 框架对比

rig-core（Ports/Adapters、事件钩子）、AgentScope（状态/消息分层）、LangGraph（checkpoint 一致性）、PydanticAI（durable execution）均强调“状态与事件一致持久化”；无统一 cron 控制协议，本项目按自身 `CronStatus`/UnitOfWork 架构补齐即可，不引入新框架。

## 5. 理论基础与标准映射

| 来源 | 核心结论 | 落地映射 |
|---|---|---|
| ReAct / CoALA | 行动、观察、事件必须成对可追溯 | 工具结果消息与 `ToolCallCompleted` 同事务；失败整体回滚 |
| Transactional Outbox / UnitOfWork（本仓 ADR-0018） | 跨仓储写操作原子提交 | `tool_step` 单个 UoW 写入消息、事件、快照 |
| Cron/作业调度通用语义 | 暂停保留定义不触发，恢复重算下一次触发 | `CronStatus::Paused`、恢复以注入时钟重算 `next_run_at_ms` |

## 6. 候选组件成熟度矩阵

无新增依赖：复用 `sea-orm` 事务/`update_many`、现有 `CronScheduler`/`CronRepository`/`UnitOfWork`、`serde_json`、`tokio`。不引入外部调度库（`croner`/`jiff` 已在用）。

## 7. 方案对比与推荐

1. **方案 A（推荐）**：Cron 增加 `Paused` 状态 + Repository 条件更新（CAS 状态过滤）+ `cron_pause`/`cron_resume` 工具与 `cron.pause`/`cron.resume` RPC；恢复从 `Clock::now_ms()` 重算下一次触发并校验 `expires_at_ms`；`ToolCallCompleted` 事件移入 `tool_step` 的 UoW，与工具结果消息、RunSnapshot 原子提交。
2. **方案 B**：Cron 只加 RPC 不加工具；原子性只做注释/文档。能力不完整/不修缺陷，不满足清单。
3. **方案 C**：Cron 用独立 running 表记录暂停状态。引入表/迁移且无必要，拒绝。

## 8. 用户确认

Default 模式下选项式提问不可用（历史已记录）；用户明确要求继续剩余清单，按规则采用方案 A。

## 9. 实现边界与风险

- Cron：`CronStatus::{Active,Paused,Done}`；Repository `pause_schedule`/`resume_schedule` 以 `id+session_id+status` 条件更新；`pause` 对 Active 生效、Paused 幂等、Done 返回 `InvalidState`；`resume` 对 Paused 重算 next（无下一次或超过 expiry 返回错误/`InvalidState`）、Active 幂等、Done 返回 `InvalidState`；新增工具 `cron_pause`/`cron_resume`（Low、mutating、默认 Allow 归入 `CRON_MANAGEMENT_TOOLS`）；新增 RPC `cron.pause`/`cron.resume`（要求会话存在，返回 `CronScheduleResult`）；Cron DTO 纳入协议 schema。
- 原子性：`tool_executor` 不再写 `ToolCallCompleted`；`tool_step::apply_tool_result` 构建 payload 并在 `persist_tool_result` 的同一 UoW 写 `messages.append_message` + `events.append_event(ToolCallCompleted)` + `run_snapshots.save`；`ToolCallStarted`/审批事件仍在 executor（工具开始/等待审批需即时可见）。
- 风险：Cron 并发暂停/恢复通过条件更新保证幂等，状态竞争时重读并返回 `InvalidState`；暂停任务不计入活跃配额；tick 只查询 `Active`。工具结果 UoW 失败时整轮回滚消息/事件/快照，turn 标记 `TurnFailed`。

## 10. 验收与回归

- `tests/cron_controls.rs`：暂停后 tick 不认领、恢复重算 next 并成功执行；幂等；Done 任务拒绝；跨会话 NotFound；工具与 RPC 全流程；`tool_result_atomicity.rs`：注入第 2 次 UoW 提交失败时无工具结果消息、无 `ToolCallCompleted` 事件且记录 `TurnFailed`。
- 全量门禁：fmt、schema --check、clippy、doc、workspace 测试（排除既有 `oc-sandbox-native`）。
