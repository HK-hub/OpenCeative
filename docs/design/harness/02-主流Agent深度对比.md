# 02 主流 Agent 深度对比

> 状态：已审核（2026-12-25）  
> 源码快照见 `docs/references/agent-projects.md`；所有结论来自 `references/` 源码/文档或公开规范。

## 1. 总览矩阵

| 维度 | Codex | OpenCode | Pi | rig | Goose (oi-kit) | DeepSeek Harness |
|---|---|---|---|---|---|---|
| 总体架构 | Rust 多 crate；core 下 agent/host/control、tools、context、state/rollout、mcp、guardian 分层 | TypeScript + Effect 服务化；SessionRunner、Tool、AI、Snapshot、Bus 由 Effect Context 注入 | TS monorepo；agent 内核、coding-agent、pi-ai、pi-tui、MCP 解耦 | Rust 多 crate；rig-core 提供 Provider/Tool/Catalog，rig-agent 提供可恢复 run，harness 插件化 | Rust；oi-kit-agent 状态机/Operation/Inference，goose 应用、ACP、MCP 分离 | pnpm 多包；core spine + 50+ capability family；Service Definition / Provider / Consumer 分层 |
| Loop 形态 | agent host/control 管理 turn、委托、审批与工具编排 | `SessionRunner` drain/step/attempt，带重试、溢出恢复、队列 | `agentLoop` + `EventStream`，事件驱动 | 纯 `AgentRun` + driver，步骤 `CallModel/CallTools/Done` | `StateMachine` + `Step::Operation/Inference`，effects 外置 | 可替换 `dsh-agent-loop`，与 agent 服务解耦 |
| 模式选择 | 条件分支 + host/control 协调，turn 状态显式 | 根据 Outcome（Retry/Compacted/OutputLimit/...）继续尝试 | 事件循环 + 错误分支 | 状态机 + 可恢复 run protocol，ticket 外部回答 | Step 链式状态机，最大轮次/取消等 operation 组合 | capability seam + 依赖注入，loop 可替换 |
| Provider 抽象 | `codex-api` + `codex-client` + catalog/capabilities | AI Service + provider 协议/目录 | `pi-ai` provider + wire API 分离 | `rig-core` completion/client/catalog | `oi-kit-providers` + provider types | `llm` 能力族 + provider adapters |
| 工具抽象 | tools registry/router/orchestrator + approvals/sandboxing | Tool 插件 + ToolOutput/权限 | 工具 validation + 输出截断 + 渲染器 | `rig-tools`/Tool trait/动态工具 | 工具 Operation + MCP 工具适配 | shell/fs/web/lsp/office 等各自能力族，Service/Provider/Consumer |
| 上下文压缩 | compact_* 系列 + context_manager + token/图片预算 | Runner 内 compaction/recover 策略 + provider 协议 compaction | 文档完整：阈值=窗口-reserve，保留 keepRecentTokens，摘要+firstKept | run transcript/policy/spec | compaction 模块独立 | compaction 独立能力族 |
| 审批/安全 | approvals + sandboxing + execpolicy + guardian 多层 | permission policy/saved + 浏览器 sandbox 局部 | 不内置权限系统，推荐容器/扩展 | 以宿主/工具边界为主 | tool_approval 状态机 + security inspector | interaction/guard/sandbox 独立能力族 |
| 持久化/恢复 | rollout/state/context snapshot，暂停/恢复复杂 | Event + snapshot + cursor + durable inbox | SessionManager JSONL 树 + CompactionEntry | 可序列化 AgentRun，跨进程恢复但声明版本限制 | 会话加载/效果应用 | session 数据面 + session-query + spill/storage 独立 |
| 扩展协议 | MCP + app-server 协议 + plugins/hooks | MCP + 插件 + 多客户端 server | MCP + extensions + RPC | 插件/harness，工具集可组合 | MCP + ACP（桌面通过 ACP 驱动） | MCP/ACP + extensions + capability bundles |
| 最值得吸收 | 工具编排/审批/策略分层、能力发现 | Effect 服务边界、Outcome/恢复状态、工具并发取消 | 压缩算法、事件流、最小内核 | 纯状态机 + driver + ticket | Step/effects 建模与最大轮次 | capability seam、包级边界与可替换 loop |
| 应避免照搬 | 极大内部复杂度与产品耦合 | Effect 深度绑定与 TS 运行时 | 无内置安全边界 | 版本状态兼容边界（run 序列化不保证跨版本） | alpha 依赖与宿主耦合 | 包数量与配置体系过重 |

## 2. 架构结构与设计模式拆解

### Codex

- 结构：`core/src/agent/{host,control}` 管理多代理与 turn 生命周期；`tools/{registry,router,orchestrator,approvals}` 分层；`context_manager` 与 `state/rollout` 独立；`execpolicy` 与 sandbox crates 隔离。
- 模式：Orchestrator、Registry、Policy as Data、Command/Event、Guardian 审核。
- 启示：工具执行不是“调用函数”，而是 registry → router → orchestrator → approvals/sandboxing 管线；审批与策略必须是独立层。
- 风险：状态面庞大，直接复制会超出个人本地 Agent 的维护能力。

### OpenCode

- 结构：Effect Service 注入 `SessionRunner`、`AI`、`Tool`、`Snapshot`、`Bus`；runner 拆分为 `index`（drain 位置/队列）、`step`（attempt/并发工具/取消）、`retry`、`recover`。
- 模式：Effect-based dependency injection、Tagged Enum Outcome、Durable Inbox/Queue、Publisher、Snapshot。
- 启示：循环必须把 Retry、Compacted、OutputLimit、Aborted 等作为显式 Outcome；工具并发与取消是 step 的正常路径。
- 风险：与 TS/Effect 深度耦合，Rust 实现应吸收状态与端口思想而非 API 形态。

### Pi

- 结构：`packages/agent` 仅保留 loop/types/stream；`coding-agent` 组合 session、tools、compaction、settings、MCP；`pi-ai` 负责 provider；`pi-tui` 独立。
- 模式：EventStream、TypeBox schema validation、Session tree、CompactionEntry/ContextEditEntry、extensions hooks。
- 启示：压缩算法与 session 投影设计成熟；工具参数先校验；消息树与原始历史不可变。
- 风险：无内置权限系统；loop 与存储/recovery 的边界不如 rig/OpenCode 清晰。

### rig

- 结构：`rig-core`（catalog/client/completion/driver/tool/serve）、`rig-agent`（agent/run/completion/tool/handlers）、`rig-harness`（Bevy 插件生态）。
- 模式：Ports & Adapters、纯状态机 + driver、外部回答 ticket、catalog 驱动、cassette 回放。
- 启示：`AgentRun` 无 IO、可序列化，driver 只解释步骤；ticket 把审批/宿主工具统一成协议。
- 风险：Bevy ECS harness 复杂度高；README 明确 run 序列化不保证跨版本兼容。

### Goose / oi-kit-agent

- 结构：`machine.rs` 组合 `Step::Operation/Inference`；`Operation`/`Inference` 由 effect handler 执行；`max_turns`、`tool_approval`、`compaction`、`events` 等独立模块。
- 模式：State Machine + Effect/Handler + Step Pipeline + Trait objects。
- 启示：把预算、审批、压缩做成 Operation/Step，而非硬编码在循环；effect 显式化利于测试与回放。
- 风险：async_trait/Arc dyn 较多，依赖以 alpha 版本演进；需要控制抽象层数与性能。

### DeepSeek Harness

- 结构：`core` 作为 product API spine；`llm`、`shell`、`fs`、`compaction`、`context`、`interaction`、`mcp`、`session`、`sandbox`、`guard`、`subagent`、`team` 等能力族独立。
- 模式：Service Definition / Provider / Consumer（capability seam）、可替换 loop、插件组合 bundle、持久化数据面独立。
- 启示：每类能力拆“定义/实现/使用方”，扩展插件只依赖 Service Definition；这正是 100% 抽象与可替换的工业样本。
- 风险：包与配置体系庞大；本地个人产品初期应保留能力 seam，但无需一次拆成 50 个 crate。

## 3. 其他项目补充

- **OpenHands**：运行时/沙箱与事件流在 agent 之外，适合参考“执行环境作为适配器”。
- **Cline**：任务状态与 checkpoint 与 IDE 交互紧密，提示长任务恢复需要显式 checkpoint 与用户审批。
- **Claude Code / Gemini CLI / Qwen Code / Crush / Aider**：更多体现 CLI/TUI、扩展/权限、repo map、编辑格式与体验层；其产品策略可参考，但不是 Harness 内核抽象的主要样本。

## 4. 共识与分歧

共识：

1. 循环、Provider、工具、上下文、审批、持久化必须分层；没有成熟项目把全部逻辑塞进一个 loop。
2. 纯/可测试的执行内核与 IO driver 分离是高质量实现共同趋势（rig 最彻底，OpenCode/Goose 用 Outcome/Effects 逼近）。
3. 压缩必须保留原始历史，通过追加摘要重建可见上下文（Pi 最清晰）。
4. 审批、取消、重试、预算是一等状态，不是异常分支。
5. 工具需要注册、Schema 校验、权限判定、输出治理与可观测，而不是直接函数调用。

分歧：

1. 是否把插件/扩展做到运行时热加载（DeepSeek/Codex 重）还是编译期能力包 + 进程外协议（OpenCreative 已选后者）；
2. 循环是否用 ECS/状态机/Effect（rig-harness 最重，OpenCreative 不采用 ECS）；
3. 沙箱是否内核级（Codex 最完整，OpenCreative v1 仅规则 + 审批，需保留端口）；
4. 序列化恢复的严格版本校验（rig 明确不保证；OpenCreative 以显式版本号直接拒绝未知/旧格式）。

## 5. OpenCreative 设计立场

- **采用**：rig 的纯状态机 + ticket；DeepSeek 的 capability seam；Goose 的 Step/Effect 思想；OpenCode 的 Outcome/恢复/取消；Pi 的压缩投影；Codex 的工具编排/审批/策略分层。
- **拒绝**：Bevy ECS、运行时动态 ABI、TS/Effect 绑定、50+ 包的初期过细拆分、无权限默认、复制源码。
- **目标**：接口数量可控但边界完整；所有外部依赖与算法可替换；每个组件用一个 trait + 默认实现 + 合同测试，而不是为每个私有函数造接口。
