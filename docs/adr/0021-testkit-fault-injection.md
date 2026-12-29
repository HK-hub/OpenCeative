# ADR-0021：H6 测试支撑 oc-testkit 与故障注入矩阵

- 状态：已接受（2026-12-29，用户验收通过）
- 日期：2026-12-29
- 决策者：OpenCreative 团队（选项工具在 Default 模式不可用，已按规则记录并采用推荐方案）
- 取代：无（补全设计 11 的 TestSupport、故障注入与性质测试缺口）

## 背景

设计 11 要求 `TestSupport: FakeClock/FakeId/FaultInjector/ScriptedProvider/CassetteProvider/InMemoryStores`、故障注入矩阵（429/5xx/超时/流中断/取消/Repository 提交失败/进程崩溃/损坏 SSE/超大输出）与「关键纯算法有性质测试」。当前仅有零散 `tests/common/` 夹具，缺少：

1. 可跨 crate 复用、仅存在于测试侧的端口级故障注入器（Provider/Transport/Tool/UnitOfWork）；
2. 供应商/传输/工具/事务边界故障矩阵的确定性集成测试；
3. 关键纯算法的性质测试（Rust 侧仅少量表驱动单测）。

同时，`docs/standards/rust-large-scale-proposal.md` 已确认测试组织方案 A 包含 `crates/oc-testkit`，但该 crate 尚未建立。

参考证据（详见 `docs/research/20261229-testkit-fault-injection.md`）：

- Rig `test-support/rig-test-support/src/stream_faults.rs`、`rig-live-fakes`：脚本化 SSE 流故障、虚拟时钟、帧记录与到达同步；
- OpenCode `crates/service/src/testing.rs`（`Reply::{Status,Refused,Hang}`）与 `crates/opencode-ai/src/testing.rs`（脚本化 `TestLlm`、请求捕获、arrival 等待）；
- DeepSeek Harness `packages/test-support/tool-testkit`、Gemini CLI `packages/test-utils`、Goose `goose-test-support`：测试支撑独立成包；
- AgentScope `MockModel.set_responses`（含异常与流中途异常）、LangGraph `FakeChatModel`、PydanticAI `TestModel`/`FunctionModel`、OpenAI Agents SDK `agents.testing`；
- 论文：QuickCheck（DOI 10.1145/351240.351266）、Fault Injection Techniques and Tools（DOI 10.1109/2.585157）；Principles of Chaos Engineering。

## 备选方案

| 方案 | 说明 | 取舍 |
|---|---|---|
| A（推荐） | 新增 `crates/oc-testkit`：`FaultInjector` + Provider/Transport/Tool/UnitOfWork 装饰器 + `ScriptedTool` + `TestDir` + 事件断言；dev-dependency 引入 `proptest = 1.12.0` 补性质测试；故障矩阵与性质测试离线进 CI | 零生产代码侵入、可跨 crate 复用、确定性离线；新增仅测试用 workspace member |
| B | 只在 `oc-core/tests/common/` 扩充辅助 | 不新增 crate，但无法被其他 crate 测试共享，目录继续膨胀，与已确认方案 A 冲突 |
| C | 生产代码使用 `fail-rs` failpoint 宏 + `wiremock` 本地 HTTP 服务器 | 生产代码被故障点污染/发布包带故障逻辑；socket 端口增加 CI 抖动，当前 `HttpTransport` 端口已可无网络注入 |

## 决策

采用方案 A：

1. **测试支撑 crate（`crates/oc-testkit`）**：
   - `FaultInjector` + `Trigger::{Once(u32), First(u32), Always}`：确定性按调用序号命中，记录 `calls()`/`injections()`；
   - `FaultInjectingProvider`（`ProviderFault::{Error, AbortStreamAfter, Hang}`）：注入限流/5xx/超时/过载/取消/流中断/挂起；挂起/注入时通过 `Notify` 暴露到达信号，测试无固定 `sleep`；
   - `FaultInjectingTransport`（`TransportFault::{Error, Response, AbortBody, Hang}`）：注入连接错误、429+Retry-After、503、损坏 SSE、截断流、超大 SSE 事件；
   - `FaultInjectingUnitOfWorkFactory` + `with_injected_unit_of_work_fault`：在提交阶段返回 `StoreError::Unavailable` 并回滚底层事务；
   - `FaultInjectingTool`（`ToolFault::{FailBefore, FailAfter, ReturnOutput}`）+ `ScriptedTool`：工具副作用前后失败与超大输出；
   - `TestDir`（`Drop` 自动清理临时工作区）与 `assertions::{assert_contiguous_event_seq, count_events, last_event}`。
2. **故障矩阵测试（`crates/oc-testkit/tests/fault_*.rs`）**：
   - Provider：429 重试成功、5xx 重试耗尽→`TurnFailed` 且无半截助手消息、流中断恢复无重复文本、挂起取消；
   - Transport：429 `Retry-After`→`RateLimited`、503→`Transient`、损坏 SSE/超大 SSE→`Protocol`、截断流→`StreamAborted`、连接错误→`Http`；
   - Tool：副作用前失败不执行内部工具、副作用后失败保留副作用可见性、超大输出截断并写入 Spill；
   - UnitOfWork：提交失败原子回滚（消息/事件均不落库）且后续重试成功；AgentLoop turn 启动提交失败无部分状态、重试成功。
3. **性质测试（`proptest` dev-dependency）**：
   - `oc-core/src/testing/properties.rs`（白盒）：SSE 分块边界不变性、超大 SSE 事件拒绝、`resolve_workspace_path` 拒绝 `..` 逃逸、`TiktokenTokenEstimator` 非负/空串 0/消息开销、`RecentTokenCutPointSelector` 不切断工具对；
   - `oc-testkit/tests/property_state_policy.rs`：`AgentRun` 预算/重复 ticket/JSON 往返、`RulePolicyEvaluator` 优先级与同级更严格动作胜出、`DefaultContextBudgetPlanner` 窗口/预留/阈值公式。
4. **依赖与边界**：`oc-testkit` 仅作为 dev-dependency 被测试使用，生产二进制不引用；`proptest = "=1.12.0"` 仅 dev-dependency；不新增生产依赖、不新增配置/工具、不改协议。

## 后果

- 收益：故障矩阵与性质测试离线可在 CI 运行；端口装饰器直接验证生产 AgentLoop/工具执行器/事务边界；测试支撑可被后续 TUI/SDK/客户端 crate 复用；失败路径断言错误分类、事件序号连续与无脏状态。
- 成本/约束：`oc-testkit` 与端口签名耦合，端口变更需同步装饰器；新增仅测试用 crate 与 dev-dependency；故障矩阵需保持确定性（50ms 最小合法重试延迟、`Notify` 到达信号替代固定 `sleep`）。
- 后续：criterion 性能/并发基准与 SLO 阈值、fuzz（bolero/cargo-fuzz）、MCP 级故障注入、真实 HTTP 集成测试（wiremock）留待后续。

## 验证

- 契约/集成：`injector_contract.rs`、`fault_provider.rs`、`fault_transport.rs`、`fault_repository.rs`、`fault_tool.rs`；
- 性质测试：`src/testing/properties.rs`、`tests/property_state_policy.rs`；
- 全量门禁：`cargo fmt --all`、`git diff --check`、`cargo clippy --workspace --all-targets --offline -- -D warnings`、`cargo test --workspace --offline --exclude oc-sandbox-native`、`cargo xtask schema --check`、`cargo xtask check`。
