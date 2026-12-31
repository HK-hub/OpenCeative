# ADR-0047：统一 SessionRunner 与持久化 Doorbell

- 状态：已接受（2026-12-31）
- 关联调研：`docs/research/20261231-unified-session-runner.md`
- 关联设计：`docs/design/harness/38-统一SessionRunner与持久化唤醒.md`

## 背景

OpenCreative 同时存在 `DefaultInboxDispatcher` 与 `OuterPolicyBus` 两套会话唤醒/调度实现：Inbox 维护每会话长期任务循环，外层唤醒每次创建独立任务并在忙碌时丢弃；Team 又维护自己的投递循环。它们共享 `TurnRegistry` 互斥，但唤醒事实源、任务生命周期、恢复能力与指标分散。对于目标是本地长时运行的 Agent，会话必须只有一个调度事实源，且“消息已写入但 turn 尚未启动”的窗口需要可恢复。

## 决策

1. **唯一会话调度端口**：新增 `SessionRunner` trait 与 `DefaultSessionRunner`；`try_start` 是唯一 turn 许可入口，`request_wake` 是唯一唤醒入口。删除 `OuterPolicyBus` 与 `DefaultInboxDispatcher`/`SessionInboxDispatcher`，不保留转发或兼容层。
2. **持久化 Doorbell**：单一 baseline 新增 `session_wakeups(session_id, source, created_at_ms)`（联合主键 + 会话外键级联），`WakeSource` 为领域值对象；`SessionRunnerRepository` 提供幂等 `mark_wake`、`list_wakes`、事务化 `take_wakes`、`list_wake_sessions`。
3. **事务内写 doorbell**：Inbox 入队/steer/send_now/resume、后台/子代理通知、Team claim+prompt、QuestionRecovered tool_result 与 `mark_wake` 处于同一 UoW；`request_wake` 仅 kick 并做幂等兜底。
4. **每会话单 worker + busy 合并**：`DefaultSessionRunner` 为每会话维护一个 worker 与 `Notify`；worker 在 `try_start` 成功后 `take_wakes` 并执行一次 Inbox/Injected turn，成功则继续 drain，失败结束当前 busy period。
5. **保持 busy 语义**：`WakeSource::waits_for_idle` 为 `Inbox`/`Team`；Background/Subagent/QuestionResume 忙碌时不开启并发/重复 turn（清 doorbell，消息由活动 turn 读取）；Cron 继续走直接 permit + `SkippedBusy`。
6. **启动恢复**：`CoreService::recover_pending_wakes` 扫描 doorbell 与 pending Inbox 并 kick；不绕过 `require_controller`/暂停状态。CLI `serve` 启动阶段调用。
7. **Team 投递统一**：lead 邮箱投递在单 UoW 内 claim→append prompt message→mark wake；不再自行执行 turn，仅 `request_wake(Team)` 交由 runner 等待空闲后 drain。

## 备选方案

- 仅内存统一 Runner、不落 doorbell：改动较小，但崩溃恢复不成立，后续仍要二次迁移；不采用。
- 引入外部 runner/工作流引擎（ADK-Rust 或通用 actor/durable execution）：无法复用现有 `StateMachineAgentLoop`/`TurnRegistry`/SeaORM 合同，迁移面过大；不采用。
- 保留旧 `DefaultInboxDispatcher` 并新增 runner：双事实源继续存在，无法保证唯一唤醒/许可/恢复；不采用。

## 后果

- 正面：会话调度唯一事实源；消除无界一次性任务；忙碌唤醒按来源保持契约；doorbell 崩溃可恢复；Inbox/Team/Background/Subagent/Question/Cron 的许可与指标统一；删除旧调度代码与技术债。
- 风险/约束：新增内部表属于 baseline 变更；删除公共 harness 导出 `OuterPolicyBus`/`SessionInboxDispatcher` 需同步更新测试夹具与调用方；Team 投递改为“先 claim+append 再 kick”，必须验证原子回滚；runner 后台任务需在测试关闭时无孤儿。
- 回退：开发期 0.x 无旧库兼容，回退需整体回退本提交与 baseline 表；不提供双读/双写或兼容门面。
