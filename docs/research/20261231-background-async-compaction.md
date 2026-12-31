# 后台异步压缩（Background Async Compaction）调研与选型

- 日期：2026-12-31
- 范围：`oc-core` 自动压缩触发、后台摘要任务、汇合记账/事件与溢出恢复协同。
- 关联设计：`docs/design/harness/42-后台异步压缩.md`；关联 ADR：`docs/adr/0051-background-async-compaction.md`

## 1. 问题与目标

当前自动阈值压缩在模型请求前同步执行：上下文达到上限时先阻塞生成摘要，再发起模型请求，摘要耗时（数秒）直接叠加到首 token 延迟。Codex `session/async_compaction.rs` 在阈值触发时启动后台压缩任务，与当前采样并行，并在检查点采纳结果、对过期/失败结果丢弃；OpenClaude `query.ts` 也在单循环中集中管理 microcompact/auto-compact 挂点。目标：达到阈值时启动后台压缩任务与当前模型请求并行；在下一模型步准备、溢出恢复或回合结束时汇合并记录成本、事件与 PostCompact；取消/抛弃时中止任务；关闭开关时回落原同步压缩。

## 2. 本地参考项目全量扫描（references/，2026-12-31）

| 项目 | 提交/证据 | 结论 |
|---|---|---|
| codex | `c38deaa`；`codex-rs/core/src/session/{async_compaction,turn,context_window,compaction_replacement}.rs` | **采用**：阈值触发后台压缩、与主采样并行、检查点采纳/丢弃、会话关闭取消；不采用远程压缩 V2 与 rollout 历史版本机制 |
| openclaude | `02223d9`；`src/query.ts`、`src/query/tokenBudget.ts`、`src/services/compact/*` | **采用**：单循环集中压缩挂点与取消传播；不采用 microcompact 细分策略 |
| deepseek-harness | `agent-loop/src/{agent,inbox}.ts`（step 边界与 turn 结束） | 参考回合结算与取消边界；无后台压缩，排除实现复用 |
| claude-code / grok-build / qwen-code / opencode / rig | 各自 `session`/`context`/`compact` 源码与提示词 | 压缩通常在请求前同步执行；无后台摘要任务证据，排除 |
| 其他 references（aider/cline/crush/gemini-cli/goose/minimax-code/openhands/pi/system-prompts-leaks） | 目录与 `rg compact` 检查 | 未发现可复用的后台压缩架构；排除（system-prompts-leaks 仅作提示词语义参考） |

## 3. 网络检索记录（2026-12-31）

`web_search` 工具不可用（schema 错误），改用 curl：

| 来源 | URL | 状态 | 用途 |
|---|---|---|---|
| OpenAI Agents SDK Streaming | `https://openai.github.io/openai-agents-python/streaming/` | HTTP 200 | 运行期事件流；无内建后台压缩 |
| LangGraph Streaming | `https://docs.langchain.com/oss/python/langgraph/streaming` | HTTP 200 | 节点流式；上下文管理不在后台并行 |
| PydanticAI Agents | `https://ai.pydantic.dev/agents/` | HTTP 200 | 消息历史管理；无后台压缩 |
| AgentScope Quickstart | `https://docs.agentscope.io/latest/en/quickstart/` | HTTP 200 | 会话/记忆基础；无后台压缩 |
| Mastra Streaming Overview | `https://mastra.ai/docs/streaming/overview` | HTTP 200 | 流式输出；无后台压缩 |

结论：后台异步压缩仅见 Codex 等少数 Agent 实现；外部框架默认同步管理上下文。本次采用保守的“触发即后台、回合/步边界汇合”模型。

## 4. 理论/标准映射

1. **SEDA（Welsh, SOSP 2001, DOI 10.1145/502034.502057）**：将耗时阶段解耦为异步阶段并以队列/边界控制资源；映射为把摘要生成从请求关键路径移到后台任务，在模型步/回合边界汇合。
2. **Codex `async_compaction.rs`（2026-12-31 本地源码）**：后台候选请求、检查点采纳、会话关闭取消、丢弃仍计费；映射为本项目 `BackgroundCompaction` 句柄、汇合时记录摘要 usage、`Drop` 中止与取消传播。

## 5. 方案与确认

| 方案 | 描述 | 结论 |
|---|---|---|
| A（推荐） | 阈值触发时通过 `start_background_compaction` 启动摘要任务并与当前模型请求并行；下一模型步准备/溢出恢复/回合结束通过 `absorb_background_compaction` 汇合：成功则记账+PostCompact（+按需重载上下文），失败降级为 `false` 允许同步回退，取消传播 `Cancelled`；`harness.background_compaction`（默认 true）可关闭回落同步 | **采用** |
| B | 保持同步压缩 | 延迟高；不采用 |
| C | 完整移植 Codex 远程压缩 V2 与历史版本栅栏 | 需要重写压缩存储/替换协议，超出本批；不采用 |

- Default 模式无选项式 ask-user-question 工具；按规则记录后采用推荐方案 A。

## 6. 自我否定批评

1. **“后台压缩是否会与新的消息写入冲突？”** 压缩引擎在任务内读取当前消息并生成摘要；本 turn 单写者串行，消息链 append-only；若响应后追加新消息，压缩记录的 `first_kept_message_id` 仍指向旧切点，后续投影按切点保留新消息，语义安全。
2. **“是否会重复压缩/重复计费？”** 同一 turn 仅允许一个 `background_compaction` 句柄；触发前先汇合已有句柄；成功汇合只记账一次并清空句柄；失败返回 `false` 后才允许同步压缩回退。
3. **“回合结束任务未完成怎么办？”** `handle_done_step` 在完成回合前汇合（成功记账/发 PostCompact）；若回合取消或状态被丢弃，`BackgroundCompaction::drop` 中止 JoinHandle，且任务内取消令牌随 turn 取消传播。
4. **“是否会改变现有同步语义与测试？”** 新增配置默认开启；对需要验证同步压缩阶段/时机的既有测试显式设置 `background_compaction=false`，同时新增后台并发测试验证新路径。
5. **“是否重复造轮子？”** 复用现有 `CompactionEngine`/`CompactionRepository`/`PreCompact`/`PostCompact`/计费器与事件，不新增依赖/协议/表。

## 7. 影响矩阵与验收

- 配置：`harness.background_compaction`（boolean，默认 true）进入常量、种子（Harness 种子 30→31）、运行时解析与 `HarnessSettings`。
- 代码：`driver/context_step/{background,compaction,mod,load}.rs`、`driver/loop_runner.rs`、`driver/pipeline/{cycle,turn_run}.rs`；拆分超限 `context_step/mod.rs`。
- 测试：`tests/background_compaction.rs`（摘要与主请求并发、回合结束汇合、压缩持久化、ContextCompacted 事件、两条账单）；既有溢出/压缩/阶段测试回归；全量门禁。
