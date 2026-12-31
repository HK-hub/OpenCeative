# 39 AgentLoop Hook 瀑布与步骤扩展点

- 状态：已实施并验证（2026-12-31，方案 A；Default 模式无选项工具，按规则记录后采用推荐方案）
- 关联调研：`docs/research/20261231-agentloop-hook-waterfall.md`
- 关联 ADR：`docs/adr/0048-agentloop-hook-waterfall.md`
- 覆盖范围：`oc-core::harness::hooks`（HookEvent/Outcome/Payload/Command）、`driver/{model_step,step}`（PreStep/RequestFinish/Step Hook 接线）、配置中心 hooks 配置与测试。

## 1. 目标与非目标

### 1.1 目标

1. 补齐 AgentLoop 生命周期的两个关键扩展点：`PreStep`（步骤/上下文装配前）与 `RequestFinish`（模型尝试成功后、响应结算前）。
2. 将持久 `StepStarted/StepEnded` 暴露为只读 Hook 观察事件，使监听器/命令 Hook/审计可订阅步骤生命周期。
3. `HookOutcome` 增加有界 `retry_reason`；命令 Hook JSON 支持 `decision:"retry"`；`RequestFinish` 支持 retry / updatedOutput / block / context。
4. 将现有 `Stop` Hook 明确为 DeepSeek `agent/turn-stopping` 的等价终止检查点；不新增同义 `TurnStopping`。
5. 新增 `hooks.request_finish_max_retries`（默认 1，0..=5）进入配置中心，防 Hook 无限重试。

### 1.2 非目标

- 不实现事件溯源 Session Log，也不改写已落盘用户消息（PreStep 仅阻断/注入上下文）。
- 不新增 `TurnStopping` 同义事件；不重命名 `Stop`。
- 不实现流式工具执行、HTTP/MCP Hook 传输、Cordis waterfall 中间件。
- 不改变 `RequestFinish` 之外的现有事件语义与默认行为；无监听器时执行结果与之前完全一致。

## 2. 生命周期顺序

```text
TurnStart
  └─ Step loop
       ├─ PreStep Hook（可阻断/注入上下文；此时尚未写 StepStarted）
       ├─ ModelResolved → PromptAssemble/Assembled → ContextReady
       ├─ 持久 StepStarted 事件
       ├─ StepStarted Hook（只读观察）
       ├─ PreModelRequest Hook → Provider stream → PostModelRequest Hook
       ├─ RequestFinish Hook（成功响应后；retry / updatedOutput / block / context）
       ├─ AssistantMessage / 工具批次
       ├─ 持久 StepEnded 事件
       └─ StepEnded Hook（只读观察）
  └─ Stop Hook（等价 turn-stopping；可阻断反馈续跑）
```

## 3. HookEvent 扩展（37→41）

- `PreStep`：模型步开始、上下文装配之前触发。可 `Block`（不发起模型请求、不写 `StepStarted/StepEnded`，turn 以 `hook_blocked` 失败）或通过 `additionalContext` 注入本步提示词。
- `RequestFinish`：一次模型请求成功返回、`PostModelRequest` 之后触发。支持：
  - `retry`：重跑当前逻辑 Step 的模型尝试；未注入上下文时复用 `ModelTurnPacket`，有注入时重建；受 `hooks.request_finish_max_retries` 限制，超限返回 `HookRetryExhausted`（`hook_retry_exhausted`）。
  - `updatedOutput`：覆盖响应文本（可作用于纯文本或有工具调用响应的前置文本）；未提供时保持原响应。
  - `Block`：终止 turn（`HookBlocked`），不写 assistant/tool 结果。
  - `additionalContext`：按 `inject_hook` 规则加入 turn 的 Hook 上下文；retry 时配合重建 packet。
- `StepStarted`：在持久 `StepStarted` 事件写入后触发，只读观察（payload: step/model/status="started"）；Hook 返回 Block 仅记日志，不影响执行。
- `StepEnded`：在持久 `StepEnded` 事件写入后触发，只读观察（payload: step/model/status/outcome）；Hook 返回 Block 仅记日志。
- `Stop`：既有事件保持为自然完成前的终止反馈检查点（DeepSeek `agent/turn-stopping` 等价物）。

## 4. HookOutcome 与命令 Hook

```rust
pub struct HookOutcome {
    verdict: HookVerdict,
    additional_context: Vec<String>,
    updated_input: Option<Value>,
    updated_output: Option<String>,
    retry_reason: Option<String>,
}

impl HookOutcome {
    pub fn retry(reason: impl Into<String>) -> Self;
    pub fn with_retry(mut self, reason: impl Into<String>) -> Self;
    pub fn retry_reason(&self) -> Option<&str>;
}
```

- 聚合顺序：`Block` > `retry` > `Allow` > `Continue`；多个 retry 取首个非空原因；`additional_context`/`updated_output` 合并规则与现有实现一致。
- `RequestFinish` 处理顺序：先检查 Block → 再检查 retry（含上限）→ 最后应用 `updated_output`。
- 命令 Hook JSON：
  - `{"decision":"retry","reason":"..."}` → retry；
  - 既有 `block`/`allow`/`updatedInput`/`updatedOutput`/`additionalContext` 保持兼容；
  - `retry` 仅对 `RequestFinish` 生效，其他事件忽略（与 `updatedInput` 仅工具事件生效一致）。

## 5. 负载模型

- 新增 `StepPayload { step: u32, model: String, status: Option<String>, outcome: Option<String> }`，用于 `PreStep`/`StepStarted`/`StepEnded`。
- `ModelPayload` 增加 `content_chars: Option<usize>`：`PostModelRequest`/`RequestFinish` 填写模型响应文本字符数，不落响应正文，避免 Hook JSON 携带完整私有文本；`updatedOutput` 由监听器显式提供替换文本。
- `HookPayload::Step` 新变体；JSON 序列化字段：`step`、`model`、`status`、`outcome`；`match_value` 对 Step 返回 `model`（可按模型匹配 Hook）。

## 6. 配置与重试上限

配置键：`hooks.request_finish_max_retries`（整数，默认 `1`，范围 `0..=5`）。

- 含义：同一逻辑 Step 内允许 `RequestFinish` Hook 要求 retry 的最大次数；0 表示不允许（收到 retry 即 `hook_retry_exhausted`）。
- 进入配置中心种子、运行时解析与 `HooksSettings::validate`；非法值在启动/热重载拒绝。
- retry 计数仅在当前 `model_step` 调用内有效，跨 Step/Turn 重置；不使用现有 provider recovery 重试预算（两者语义独立）。

## 7. 并发、取消、恢复与安全

- Hook 执行仍由 `HookRegistry` 的超时/失败策略/并发上限控制；RequestFinish retry 在每次尝试后同步求值，不使用后台 listener 决策。
- `PreStep`/`RequestFinish` 的 Block 在 assistant/tool 落盘前发生，因此不会留下未配对历史；`RequestFinish` retry 不写 assistant 消息，回到模型尝试循环。
- `StepEnded` 观察 Hook 在持久事件写入后执行，失败/取消路径仍写 `StepEnded` 事件，Hook 异常不回滚不改变返回值（仅日志）。
- 无新增 Secret 读写；`ModelPayload` 仅记录 content 字符数，不输出模型正文；命令 Hook stdin 仍受命令输出/上下文截断与脱敏机制约束。

## 8. 影响矩阵

| 区域 | 变更 |
|---|---|
| `harness/hooks/event.rs` | 新增 4 事件，ALL 37→41，parse/as_str |
| `harness/hooks/outcome.rs` | `retry_reason`、`with_retry/retry_reason`、聚合顺序 |
| `harness/hooks/command.rs` | JSON `decision:"retry"` |
| `harness/hooks/payload/{mod,structures,json}.rs` | `StepPayload`、`HookPayload::Step`、`ModelPayload.content_chars` |
| `harness/hooks/context.rs` | `pre_step/step_started/step_ended/request_finish` 构造器 |
| `harness/hooks/settings.rs`、`config_system/{constants,mod}.rs`、`runtime_config/resolver/extensions.rs`、`migrations/seeds/hooks.rs` | 新配置键/默认值/校验/种子 |
| `harness/driver/model_step/{mod,hooks}.rs` | PreStep 前置、RequestFinish 求值/重试 |
| `harness/driver/step/events.rs` | StepStarted/StepEnded 持久事件写入后触发只读 Hook 观察 |
| `harness/error.rs` | `HookRetryExhausted` / `hook_retry_exhausted` |
| 测试/文档 | 新增 hook waterfall 测试、命令 Hook 解析测试、配置测试；更新 README/ADR/standards/config 数量 |
| 协议/Schema/数据库表 | 无变更；`PROTOCOL_VERSION` 保持 `0.1.0` |

## 9. 测试与验收

- `tests/hook_waterfall.rs`：
  - PreStep 注入上下文生效（模型请求消息/系统提示可观察）；PreStep Block 不发请求、无 StepStarted/StepEnded；
  - RequestFinish retry 一次后成功，模型调用次数符合预期（同一 Step 内尝试）；重试上限耗尽返回 `hook_retry_exhausted`；
  - RequestFinish updatedOutput 覆盖最终助手文本；RequestFinish Block 终止且无 assistant；
  - StepStarted/StepEnded 观察 Hook 收到 step/model/status/outcome，且 Block 不改变流程；
  - 既有 Stop 反馈续跑回归保持。
- `src/testing/hooks.rs`：HookOutcome retry 聚合与命令解析单测；更新 ALL 遍历测试。
- `tests/hook_config.rs`：hooks 种子 8→9，默认/覆盖/非法值。
- 既有 `hook_event_wiring`、`s20_hooks_lifecycle`、`runtime_p2`、`model_step`/`recovery`、全量 workspace 回归。
- 门禁：fmt、workspace Clippy、workspace tests、`cargo xtask schema --check`、`cargo xtask check`。
