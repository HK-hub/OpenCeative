# ADR-0051：后台异步压缩（Background Async Compaction）

- 状态：已接受（2026-12-31）
- 关联调研：`docs/research/20261231-background-async-compaction.md`
- 关联设计：`docs/design/harness/42-后台异步压缩.md`

## 背景

自动阈值压缩当前在模型请求前同步执行，摘要耗时直接阻塞模型请求。Codex `session/async_compaction.rs` 在阈值触发时后台压缩并与采样并行、在检查点采纳/丢弃。本项目需要降低上下文治理对首 token 延迟的阻塞，同时保证取消/计费/事件与溢出恢复语义正确。

## 决策

1. 新增配置 `harness.background_compaction`（bool，默认 true），进入配置中心种子/解析与 `HarnessSettings`；关闭时保留原同步压缩。
2. 阈值触发时 `start_background_compaction` 完成预算/策略/PreCompact 预检后，`tokio::spawn` 运行 `CompactionEngine::compact`，句柄存入 `LoopState.background_compaction`；当前模型请求继续使用旧上下文。
3. `absorb_background_compaction` 在下一模型步、溢出恢复与回合结束前汇合：成功则记录客户账单/预算/指标、发 PostCompact、按需重载上下文；失败返回 `false` 允许同步回退；取消传播 `Cancelled`；超时按墙钟预算失败并 abort。
4. `BackgroundCompaction` 的 `Drop` 中止未汇合任务；单 turn 至多一个后台任务；不新增协议/表/依赖。

## 备选方案

- 保持同步压缩：延迟高，不采用。
- 完整移植 Codex 远程压缩 V2 与历史版本栅栏：范围过大且依赖远程压缩协议，不采用。

## 后果

- 正面：上下文接近上限时摘要与模型请求并行；回合结束/溢出/下一步均能正确汇合并记录成本；可配置回退。
- 风险：后台任务与主请求共享 Provider（测试需可控 Provider）；回合结束汇合可能延长收尾（以墙钟预算为界）；取消/超时必须 abort 避免孤儿任务。
