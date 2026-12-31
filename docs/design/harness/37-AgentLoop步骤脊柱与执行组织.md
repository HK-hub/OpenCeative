# 37 AgentLoop 步骤脊柱与执行组织

- 状态：已实施并验证（2026-12-31，方案 A；选项工具在 Default 模式不可用，按规则记录后采用推荐方案）
- 关联调研：`docs/research/20261231-agentloop-step-spine.md`
- 关联 ADR：`docs/adr/0046-agentloop-step-spine.md`
- 覆盖范围：`oc-core::harness::driver`（Step 编排、Step 事件、工具快照绑定、失败结算、恢复）、`harness/tools`（Pinned 工具/步骤快照）、`harness/tool_executor`（工具绑定）、`oc-protocol`（事件枚举）、持久化事件映射、投影与测试。

## 1. 目标与非目标

### 1.1 目标

1. 把成熟 Agent 的核心执行单元落到 OpenCreative：**一个逻辑 Step = 一次模型请求 + 该响应触发的工具批次**。
2. 每个 Step 有持久生命周期：`StepStarted`（模型/提示词指纹/上下文与工具统计）→ 模型/工具事件 → `StepEnded`（状态/结果/耗时/token）。
3. 每步捕获不可变的 `StepToolCatalog`；模型请求、工具并发调度与工具执行都绑定同一快照，消除动态注册表漂移。
4. Step 内重试复用已准备上下文与工具快照；仅在上下文真实变化（压缩、模型切换、续写消息）时显式重建。
5. 工具调用失败/取消时，为所有未完成的 tool call 写入合成错误结果（`not_started` / `outcome_unknown`）；启动崩溃恢复同样补齐，保持 assistant tool_calls 与 tool_result 配对。
6. 拆分超限的 `turn_lifecycle/start.rs` 与 `tool_step.rs`，让 Turn/Step/Tool 阶段各司其职。

### 1.2 非目标（后续阶段）

- 不重写为 DeepSeek Harness 式完整事件溯源 Session Log（`deriveMessages` 替换消息表/压缩/分叉/检查点）。
- 不实现流式模型与工具并发执行（需要可更新 assistant 流式状态/StepAttempt 持久化与副作用结算协议）。
- 不新增 `agent/pre-step`/`request-finish`/`turn-stopping` 全量瀑布扩展点；不替换现有 Hook 总线（PreStep/RequestFinish/Step 观察后续由 39 号方案补齐；`Stop` 即 turn-stopping 等价点）。
- 不统一 Inbox dispatcher 与 OuterPolicyBus 为单 SessionRunner（已由 38 号方案/ADR-0047 实现）；本轮 Step 脊柱对两者透明。
- 不新增依赖、不改变默认系统提示与工具 schema。

## 2. 目标流程

```text
TurnPipeline::run
  ├─ Prepare（会话/设置/scope/cwd）
  ├─ run_single_turn
  │    ├─ Start（Hook、输入解析、Inbox 投递、检查点、TurnStarted）
  │    └─ run_loop
  │         ├─ CallModel { step }
  │         │    ├─ emit ModelResolved
  │         │    ├─ prepare_model_context → 捕获 StepToolCatalog + Context 统计
  │         │    ├─ 写 StepStarted（prompt_sha256/tool/message/token/compaction）
  │         │    ├─ attempt loop：PreModelRequest → Provider stream → Post/Failed
  │         │    │    ├─ RecoveryAction 决定 retry；必要时重建 context/packet
  │         │    │    └─ 成功：文本落库或 assistant(tool_calls) 落库
  │         │    ├─ 若有工具调用：AgentRun CallTools → 用同一步工具快照执行工具批次
  │         │    ├─ 失败/取消：结算未完成工具调用（合成 tool_result）
  │         │    └─ 写 StepEnded（completed/failed/cancelled + outcome/duration）
  │         └─ Done → Stop Hook → TurnCompleted
  └─ Goal 续跑（外层循环，新一轮 Turn/Step）
```

## 3. 关键组件与数据结构

### 3.1 `StepToolCatalog` 与 `PinnedTool`

- `PinnedTool(Arc<dyn Tool>)`：可 Clone + Debug（仅输出工具名），确保执行阶段使用模型请求时同一工具实例。
- `StepToolCatalog`：由 `load_visible_tools` 在同一次快照中从 `ToolRegistry` 收集“允许的已注册工具”（含 deferred，以保留直接调用激活语义），保存 `Vec<ToolCatalogEntry>` 与 `BTreeMap<String, PinnedTool>`。
- 可见 schema 由 `select_visible_tools` 基于同一组 entries 计算；`ModelTurnPacket.tool_catalog` 携带快照，`LoopState.step_tools` 在模型步设置，工具步使用后清空。
- `ToolExecutionRequest.tool_binding: ToolBinding::{Pinned(PinnedTool), Registry, Unavailable}`：driver 一律传 `Pinned` 或 `Unavailable`；`DefaultToolExecutor::prepare_call` 只接受绑定工具，若 `Unavailable` 返回工具错误“工具不在本步骤快照中”，不回退实时注册表。

### 3.2 逻辑 Step 编排

- `driver/step/` 模块：
  - `StepRuntime { step, started_at }`：一次逻辑 Step 的运行期信息；写入 `StepStarted` 关联事件记录。
  - `ModelStepSummary { finish_reason, input_tokens, output_tokens, tool_call_count }`。
  - `StepEndSummary { outcome: Text|Tools, ... }`。
  - `run_step`：包住 `model_step` 与随后的工具批次；`run_step_inner` 处理工具票；任何错误/取消先调用 `settle_unanswered_tool_calls`（内部 `write_unanswered_tool_results`）结算缺失工具结果，再在已写 `StepStarted` 的前提下写 `StepEnded`，最后返回错误；未成功写 `StepStarted` 时禁止写孤立 `StepEnded`。
- `model_step` 接收 `step` 编号与 `resolved`，返回 `ModelStepSummary`；内部 attempt loop 复用 `ModelTurnPacket`，`RecoveryOutcome::Retried { rebuild_context }` 控制重建。
- `run_loop` 收到 `CallTools` 视为内部不变量错误（工具批次只能在模型 Step 内执行），保证逻辑 Step 不可被拆开。

### 3.3 Step 持久事件

`EventKind` 新增：

- `StepStarted`：`{run_id, turn_id, step, model, prompt_sha256, system_prompt_chars, message_count, tool_count, deferred_tool_count, estimated_tokens, compaction_applied, memory_count, skill_count}`。
- `StepEnded`：`{run_id, turn_id, step, status: completed|failed|cancelled, outcome: text|tools|failed|cancelled, tool_call_count, input_tokens, output_tokens, duration_ms, finish_reason?, error_code?}`。

事件顺序不变量：`TurnStarted → StepStarted → (Model/Tool/Compaction/Recovery events) → StepEnded → TurnCompleted/TurnFailed/TurnCancelled`；`StepStarted` 写入失败不得发起模型请求；未成功写 `StepStarted` 时不得写 `StepEnded`；`StepEnded` 在成功路径写入失败视为 turn 失败。

### 3.4 缺失工具结果结算

新增常量（`constants::event_status`）：`OUTCOME_UNKNOWN="outcome_unknown"`、`NOT_STARTED="not_started"`。

- Live 路径：`LoopState.started_tool_calls` 在执行每个工具批次前登记；step 失败/取消时，`write_unanswered_tool_results` 为 `pending_tool_calls - completed_tool_calls` 中每个调用：
  - 已进入执行批次 → `outcome_unknown`，消息提示“结果未知，重试前先核验外部状态”；
  - 尚未进入批次 → `not_started`，消息提示“被中断未执行”；
  - 同一 UoW 内追加 `Tool` 消息 + `ToolCallCompleted` 错误事件；清空 pending/completed。
- Crash 路径：`TurnRegistry::with_recovery` 注入 `Repositories`；`recover_incomplete` 对每个未完成快照的 `pending_tool_calls` 在同一 UoW 内补齐 `outcome_unknown` tool_result 消息 + 事件，再写 `TurnFailed` 并保存终止快照（清空 pending）。
- 问题恢复交互：`ask_user_question` 是跨重启可恢复工具调用，若仍存在同 run 的 pending 问题记录，崩溃恢复跳过该调用的合成结果，由用户作答后补齐真实答案；若问题在恢复后过期且无实时等待者，则关闭问题并在同一事务补齐过期工具结果，避免重复或缺失 tool_result。

## 4. 并发、取消、恢复与安全

- Step 内并发工具仍由 `DefaultToolSchedulingPolicy` 分批判调度；快照只固定“可执行工具集合与实现”，不改变策略/审批/沙箱。
- 取消信号作用于模型流与工具执行；取消时保留已持久化的 assistant 消息，并通过合成结果补全配对历史；StepEnded 记录 `cancelled`。
- 事务状态提交顺序：`finish_text_response`、`finish_tool_response` 与工具结果应用都先在 `AgentRun` 克隆上推进状态并构造快照，UoW 提交成功后才提交内存 `run/state`；提交失败不会把未落库的工具调用留在“已完成”，随后由 Step 结算写入 `outcome_unknown`，保持单次调用配对。
- 重试：Provider 重试在 `Provider` 层；driver 恢复（stream/empty/truncated/fallback/compaction）在 step attempt loop；`ContinueOutput`/`EmptyResponse`/`ReactiveCompact`/`SwitchModel` 标记重建上下文，其余复用同一 `ModelTurnPacket`。
- 安全：StepStarted 只存提示词 SHA-256 与计数，不落 prompt 正文、工具参数或 Secret；合成工具错误不包含密钥；工具执行仍 fail-closed 绑定快照。

## 5. 配置与兼容

- 无新增配置项；无默认工具/系统提示改动；`PROTOCOL_VERSION` 保持 `0.1.0`。
- 协议枚举新增事件属于 0.x 破坏性演进：同步 `cargo xtask schema` 生成物；事件持久化 mapper 与投影折叠新增分支（投影不新增列，保持 `SessionSummary` 不变）。
- 旧数据库不迁移：单一 baseline 下不需要 schema 变更（事件仍是同一张 `events` 表，kind 为新字符串）。

## 6. 测试与验收

- `tests/step_lifecycle.rs`：文本/工具 Step 事件配对与顺序、StepStarted 指纹/统计、StepEnded 状态/耗时/工具数、上下文准备失败不写孤立 StepEnded、取消结算。
- `tests/step_tool_binding.rs`：模型请求期间替换/新增注册表工具不影响当前步骤快照，快照外调用 fail-closed。
- `tests/tool_result_atomicity.rs`：工具结果事务回滚后只保留 `outcome_unknown` 合成结果且历史保持配对。
- `tests/harness_recovery.rs` 扩展：未完成快照含 pending tool calls 时，恢复后消息历史配对完整且事件含合成结果。
- `tests/question_recovery.rs`：崩溃恢复跳过待回答问题的合成结果，用户作答后写入真实结果；恢复后问题过期补齐配对结果。
- `tests/budget_limits.rs`：预算在工具执行前拒绝批次时写入 `not_started` 合成结果，不标记工具已执行。
- 既有全量测试 + `cargo xtask schema --check` + `cargo xtask check` 通过。
