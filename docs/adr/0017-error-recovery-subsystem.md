# ADR-0017：Harness 错误恢复子系统（s11）

- 状态：已接受（2026-12-29）
- 日期：2026-12-29
- 决策者：OpenCreative 团队（用户要求按 s11 完整实施；选项工具在 Default 模式不可用，已按规则记录并采用推荐方案）
- 取代：无（补全 AgentLoop 的 s11 错误恢复能力）

## 背景

现有 Provider 层已有限流（`governor`）、熔断（`atomic-circuit-breaker`）、429/瞬态重试与 Retry-After；AgentLoop 已有单次 context overflow reactive compact、预算/取消与 run 快照启动恢复。但缺少统一失败分类、输出截断升级/续写、529 过载 fallback、流中途中止恢复、空响应纠正、工具失败环护栏，以及跨模型的 `RecoveryAttempted` 事件/指标。教学 s11 明确要求“分类并恢复”，Claude Code/OpenClaude 实际实现包含 13+ transition，说明恢复必须是可解释、有界、可观测的子系统，不能靠无条件重试。

## 备选方案

| 方案 | 说明 | 取舍 |
|---|---|---|
| A（推荐） | Provider 层继续负责 429/瞬态/限流/熔断；新增 `FailureClassifier`/`RecoveryPolicy`/`RecoveryState`，在 AgentLoop 模型步执行结构性恢复（截断升级/续写、reactive compact、529 fallback、stream retry、空响应、工具失败环） | 与 PydanticAI“单一重试所有者”一致；恢复有界、事件可观测；需要改 ChatRequest/ChatResponse/ProviderError 与 AgentLoop |
| B | 把所有重试（含 429/瞬态）都上移到 AgentLoop | 与现有 Provider 弹性重复，重试次数相乘；需要移除/绕过成熟限流/熔断/Retry-After 能力 |
| C | 仅继续现有 context overflow 单次压缩，不增加其他恢复 | 不满足 s11；生产上仍会因 max_tokens/529/stream abort 直接失败 |

## 决策

采用方案 A：

1. **Provider 事实层**：
   - `ChatResponse` 增加 `finish_reason`（三协议 `ResponseCompleted` 透传），供恢复分类；`ChatRequest` 增加 `max_output_tokens` 单请求覆盖（`None` 表示 Provider 默认）。
   - `ProviderError` 增加 `Overloaded { retry_after_ms, attempts }`、`Timeout`、`StreamAborted`；HTTP 529 → Overloaded，408/504 → Timeout，SSE 传输错误 → StreamAborted；`RetryingProvider` 在最终失败时回填尝试次数。Provider 仍是 429/瞬态重试、限流、熔断的唯一边界。
2. **分类与策略端口**：`harness/recovery/` 提供 `FailureClassifier`、`RecoveryPolicy`、`RecoveryState`、`RecoveryDecision`、`RecoverySettings`；`DefaultFailureClassifier` 归一化 ProviderError/finish reason，`DefaultRecoveryPolicy` 执行“升级 → 续写 → compact → fallback → fail-closed”。
3. **AgentLoop 执行**：每个 turn 初始化 `RecoveryState`；`model_step` 对成功响应的 finish reason 与失败错误做恢复循环；升级输出上限不追加截断输出，续写追加部分输出 + 官方语义续写提示；上下文超限复用 `recover_context_overflow`；529 在 Provider 尝试次数达到阈值后切换 `ChatRequest.model`；流中止用可取消退避重试；不可恢复保留原错误/截断收尾。
4. **工具失败环**：`tool_step` 以 `tool_name + arguments_digest` 计数，达到 `recovery.tool_failure_threshold` 追加 `RecoveryAttempted` 并返回 `HarnessError::ToolFailureLoop`，防止模型无限重复同一失败调用。
5. **事件与协议**：新增 `EventKind::RecoveryAttempted`，payload 仅含稳定 reason/action/attempt/model；`PROTOCOL_VERSION` 提升为 `2026-12-29.1` 并重生成 schema；不改变现有事件语义。
6. **配置**：新增 9 条 `recovery.*` 配置（enabled、升级 token 上限、续写次数、过载 fallback 阈值/模型、工具失败阈值、流重试次数、重试基础/最大延迟），全部进入配置中心/单一 baseline/HarnessSettings 校验；配置总数 118 → 127。
7. **失败与恢复边界**：恢复状态不持久化；崩溃恢复继续“标记终止、不重放非幂等工具”；不自动重试已部分输出的工具调用；恢复等待取消感知并受墙钟约束。

## 后果

- 收益：输出截断、上下文超限、429/529、流中断、空响应与工具失败环均有明确恢复路径；失败分类统一；恢复动作可观测；Provider 成熟弹性不被重复实现。
- 成本/约束：`ChatRequest`/`ChatResponse`/ProviderError 与协议事件均为破坏性/生成物同步变更；需要更新各协议适配器、测试与 schema；`ProviderError::Overloaded.attempts` 依赖 RetryingProvider 包装，直接使用裸 Provider 时可能按 1 次计。
- 后续：fallback 链/冷却持久化、模型能力精确 max output cap、崩溃后续跑、跨进程恢复、UI 错误恢复状态、工具幂等键。

## 验证

- 白盒测试：分类、max output 升级/续写/耗尽、overload fallback 阈值、stream retry、工具失败计数、延迟上限、禁用恢复。
- 集成测试：真实 AgentLoop 的截断升级不重复写历史、续写写入部分输出/提示、529 fallback 切换 model、stream abort 重试、相同工具参数三次失败终止、9 条恢复配置解析。
- 全量门禁：`cargo fmt --all`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`、`cargo xtask schema --check`、`cargo xtask check`。
