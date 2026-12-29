# 调研与决策：核心 Harness 运行时升级（WP-1..WP-5）

- 日期：2026-12-29
- 关联需求/ADR/RFC/设计：`docs/design/harness/16-核心Harness缺口审计与补齐方案.md`、`docs/adr/0023-core-runtime-upgrade.md`
- 关联规则：`AGENTS.md` 第 9、10 节、`docs/rules/reference-research.md`
- 调研结论：采用“统一 `LoopRuntime` + 会话作用域解析 + 项目指令/环境/Todo 上下文 + 配置化权限模式 + 异步 `turn.submit`/`event.subscribe` 单连接事件流”的组合方案；不新增第三方依赖，复用既有 Tokio、SeaORM、`agent-skills 0.4`、`tiktoken-rs` 与 JSON-RPC 帧协议。

## 1. 问题与约束

- 要解决的问题：设计 16 审计出的装配分叉、模式/作用域未生效、上下文工程薄、交互闭环缺失与治理不可配置。
- 必须遵守的边界：`oc-protocol <- oc-agent <- oc-core <- oc-cli`；`oc-agent` 保持纯状态机；所有 IO 在 `oc-core` 端口适配层；0.x 破坏性协议变更保持 `PROTOCOL_VERSION = "0.1.0"`；SQLite 单一 `baseline` 基线；配置统一进入配置中心；中文注释与文档。
- 既有 ADR：ADR-0003（SeaORM + DDD）、ADR-0016（配置热加载）、ADR-0018（UnitOfWork/Projection）、ADR-0022（并发/背压/SLO）。
- 用户确认：用户明确“接受。接下来一次性彻底 research 并实施完成所有批次后再总结停止”，设计 16 选项确认门禁已满足；模式/事件流取舍按推荐方案实施。

## 2. 本地参考 Agent 全量调研

快照日期：2026-12-29；提交号由 `git -C references/<project> rev-parse --short HEAD` 核对。

| 项目 | 提交号 | 相关性 | 证据路径 | 设计模式/算法/数据结构 | 可借鉴与不适用项 |
|---|---|---|---|---|---|
| aider | `5dc9490` | 间接 | `references/aider/` | 仓库地图/编辑格式；无模式/事件总线 | 排除：无本项目所需 Rust 运行时或权限/事件实现 |
| claude-code | `ff48a07` | 直接（提示词/类型快照） | `references/claude-code/mods/types/claude-code.d.ts`；`references/system-prompts-leaks/Anthropic/claude-code/` | 工具/子代理/审批语义、`todo_reminder`、CLAUDE.md 继承 | 借鉴项目指令继承、Todo 提醒、子代理审批语义；闭源主体不可复用 |
| cline | `9989d14` | 直接 | `references/cline/evals/`；`sdk/packages/core/src/cron/` | VCR cassette、后台/定时任务 | 借鉴离线回放与会话恢复；不采用其插件架构 |
| codex | `c38deaa` | 直接 | `references/codex/codex-rs/app-server/`；`core/src/`；`docs/agents_md.md` | App Server 事件通知/多路复用；AGENTS.md 指令链；审批缓存规范化 | 借鉴 AGENTS.md 顺序、同连接事件/审批、请求 ID 关联；不复制协议类型 |
| crush | `815e019` | 直接 | `references/crush/internal/config/`；`internal/session/` | 不可变配置指针、事务作用域、会话恢复 | 借鉴配置快照与热更新；不采用 Go 存储实现 |
| deepseek-harness | `e018ed8b` | 直接 | `references/deepseek-harness/packages/session/`；`packages/schedule/` | 事件投影水位、后台任务、Host 调度 | 借鉴投影与游标补发；不采用多包运行时 |
| gemini-cli | `6506765` | 直接 | `references/gemini-cli/packages/core/src/utils/retry.ts`；`tools/` | 重试/回退、工具调度、MCP 客户端 | 借鉴重试分类与工具输出约束 |
| goose | `bdaead1` | 间接 | `references/goose/crates/goose/src/` | 定时调度与扩展 | 排除：主循环抽象与优先级低于 rig |
| grok-build | `2bdd1d6` | 直接 | `references/grok-build/crates/xai-grok-memory/`；`xai-grok-mcp/`；`scheduler/` | 记忆衰减/来源权重、调度日志、沙箱封装 | 借鉴记忆排序与调度恢复；不复制 workspace 组织 |
| minimax-code | `83d6ef8` | 直接 | `references/minimax-code/packages/local-runtime/`；`memory-system/` | 本地运行时、任务/记忆、配置 | 借鉴本地运行时与任务状态；不采用 Node 栈 |
| openclaude | `02223d9` | 直接 | `references/openclaude/src/query.ts`；`src/utils/tokenEstimation.ts` | 压缩/恢复状态机、官方 token count 回退、重试 | 借鉴截断恢复与计数回退；不采用字符串状态机 |
| opencode | `b12e47f1` | 直接 | `references/opencode/packages/core/src/session/`；`specs/v2/` | SQLite inbox、subagent、子会话、背景任务 | 借鉴项目规则、Todo、权限规则与事件投影 |
| openhands | `d013c64` | 间接 | `references/openhands/` | 沙箱执行与运行时容器 | 排除：偏远端沙箱，不用于本地事件/上下文层 |
| pi | `a6f957f` | 直接 | `references/pi/packages/durable/`；`packages/ai/` | durable 提交/游标、Prompt Cache、telemetry | 借鉴提交后发布与重放；不采用 TS 运行时 |
| qwen-code | `b41dd701` | 直接 | `references/qwen-code/packages/core/src/services/chatCompressionService.ts`；`tools/agent/` | 压缩阈值与熔断、子代理白名单 | 借鉴压缩失败不循环、子代理工具裁剪 |
| rig | `96958b7` | 直接（架构首选） | `references/rig/docs/agent/context.md`；`docs/agent/files.md`；`crates/rig-tools/` | Agent/AgentBuilder、context plugin、AGENTS.md、技能、MCP | 借鉴 Ports/Adapters、根到 cwd 指令顺序、渐进式披露；禁止复制源码/Bevy |
| system-prompts-leaks | `b805324` | 提示词语料 | `references/system-prompts-leaks/` | 多 Agent 系统提示词与工具描述 | 仅参考措辞与行为约束，不作代码依赖 |

## 3. 网络检索记录

| 日期 | 查询词/目的 | 来源 URL/文献 | 版本/提交/年份 | 关键结论 | 用于决策 |
|---|---|---|---|---|---|
| 2026-12-29 | JSON-RPC 2.0 通知/请求 ID/错误语义 | https://www.jsonrpc.org/specification（HTTP 200） | JSON-RPC 2.0 | 通知无 `id`；响应按 `id` 关联；服务端可主动通知 | `event.subscribe` 通知推送、LocalClient 多路复用 |
| 2026-12-29 | AgentScope 官方文档（Agent/消息/工具治理） | https://doc.agentscope.io/（HTTP 200） | 2026 当前文档 | Agent 抽象、消息总线、中间件与追踪 | 确认 Agent Loop 端口化与事件流方向 |
| 2026-12-29 | LangGraph streaming/interrupt | https://docs.langchain.com/oss/python/langgraph/streaming（HTTP 200） | 2026 当前文档 | 流式更新、状态快照与中断/恢复分离 | 持久事件 + 可重同步游标；审批独立于事件 |
| 2026-12-29 | Codex AGENTS.md 指南（TLS 直连失败，改用本地文档/源码交叉核对） | `references/codex/docs/agents_md.md`；`references/rig/docs/agent/context.md` | Codex `c38deaa`；Rig `96958b7` | 指令从项目根/工作区向上发现并有优先级/预算 | 根→cwd、override 优先、64KiB/128KiB 预算 |

> 说明：本轮没有引入新的通用依赖或 SDK；`web_search` 工具在当前会话不可用，采用官方规范/文档直连与本地源码交叉核对，并记录 TLS 失败与替代证据。

## 4. 外部 Agent 框架对比

| 框架/项目 | 版本/提交 | 架构与机制 | 优势 | 代价/风险 | 适配性 |
|---|---|---|---|---|---|
| rig-core | 本地 `96958b7` | Agent/Builder、context plugin、工具/技能/MCP 端口 | Rust 生态最贴近，抽象清晰 | Bevy ECS 等实现不可复用 | 高：采用端口/组合思路，保留自研 AgentRun |
| AgentScope | 2026 官方文档 | Agent/Message/Tool、消息总线、可插拔服务 | 多 Agent 与中间件模型成熟 | Python 运行时 | 中高：验证事件流与审批边界 |
| LangGraph | 2026 官方文档 | 图执行、streaming、interrupt/checkpoint | 流式与恢复语义清晰 | Python/JS 依赖图模型 | 中：借鉴 streaming/interrupt 分离 |

## 5. 理论基础与标准映射

| 论文/标准 | 作者/机构/年份 | 核心结论 | 落地映射 | 不适用边界 |
|---|---|---|---|---|
| ReAct | Yao et al., 2022, arXiv:2210.03629 | 推理-行动-观察循环需要显式状态与观察回灌 | `AgentRun` 状态机 + 统一运行时 + 工具结果回灌 | 不把提示词推理当执行状态 |
| CoALA | Sumers et al., 2023, arXiv:2309.02427 | 工作记忆/长期记忆/行动空间分层 | 上下文片段分层、Todo/指令/环境/记忆与压缩后重建 | 不引入认知架构模拟器 |
| JSON-RPC 2.0 | JSON-RPC WG, 2010 | 请求 ID 关联、通知无 ID、标准错误码 | IPC 多路复用、事件通知、审批/取消同连接 | 不引入 WebSocket/HTTP 传输 |
| Agent Skills 开放标准 | Agent Skills / `agent-skills 0.4` | frontmatter 字段规范 | 映射 allowed-tools/metadata/license/compatibility | 只披露，不执行第三方脚本 |

## 6. 候选组件成熟度矩阵

| 候选 | 版本 | 许可证 | 采用情况 | 功能覆盖 | 结论 |
|---|---|---|---|---|---|
| Tokio `mpsc`/`broadcast`/`watch` | workspace 锁定 | MIT | Codex/Rig/Grok 等 | 有界队列、唤醒、取消、广播 | 复用：事件泵与客户端多路复用 |
| `tokio-util` `LinesCodec` | workspace 锁定 | MIT | Codex/OpenCode Rust 等 | 换行帧、最大帧长 | 复用：保持帧协议与大小限制 |
| SeaORM 2 + SQLite | `2.0.4` | MIT/Apache-2.0 | 本项目 ADR-0003 | 实体/Mapper/仓储/事务/单一基线 | 复用：新增 session_todos 与配置种子 |
| `agent-skills` | `0.4.0` | MIT/Apache-2.0 | Claude Code/Codex 生态标准 | frontmatter 校验与加载 | 复用：不手写解析器 |
| `serde_json`/`schemars` | workspace 锁定 | MIT/Apache-2.0 | 全部参考项目/协议生成 | DTO/Schema/规则 JSON | 复用：新增 DTO 与生成物 |
| 自研事件订阅泵 | 本项目 | 内部 | 无现成组件同时满足本地 IPC + 游标重同步 | 游标补发、有界推送、desync | 限定自研：仅编排/适配，不重写帧协议 |

## 7. 方案对比与推荐

1. 方案 A（推荐）：统一 `LoopRuntime`；会话作用域 + 模式/画像；`turn.submit` + `event.subscribe`；Todo 入 SQLite；权限配置化。
2. 方案 B：各调用点零散补参数；改动小但装配分叉无法根治。
3. 方案 C：外部事件总线/工作流引擎；能力过剩、破坏本地单进程边界。

- 推荐：方案 A；权限默认 `default`，模式默认 `code`，事件订阅轮询 50ms（后续可替换通知器端口）。
- 自研边界：仅运行时编排、作用域解析、上下文片段、Todo/权限/事件泵；帧、ORM、frontmatter、Schema、token 估算复用成熟组件。

## 8. 用户确认

- 确认方式：用户接受设计 16，并明确要求“一次性彻底 research 并实施完成所有批次后再总结停止”。
- 确认结果：接受 WP-1..WP-5 推荐路线与 0.x 破坏性更新。
- 关联 ADR：ADR-0023。

## 9. 边界、风险与不采纳项

- 目标：WP-1 统一运行时；WP-2 模式/画像/作用域；WP-3 指令/环境/Todo/压缩提示；WP-4 异步提交与单连接订阅；WP-5 Todo/Skill 元数据/权限/子代理审批冒泡。
- 非目标：模型 token 级 `model.delta`（需模型步全面切流式，列入 P1）；命令 Hook 配置化与审批永久允许写规则（P1）；MCP OAuth/Tasks（P1）。
- 失败/取消/恢复：订阅 outbound 有界，满时发送 `event.desync` 并结束；`turn.submit` 受每会话单活 turn 约束；Todo/事件同事务；权限规则解析期显式失败。
- 安全：`bypass` 仍经过护栏且尊重显式 deny；日志不输出密钥；Git 探测 300ms 超时失败降级。

## 10. 验收与回归

- 新增 `core_runtime_modes`、`project_instructions`、`todo_persistence`、`permission_config`、`harness_stream` 测试；Eval cassette 重录；全量门禁通过。
- 不变式：协议 Schema 同步；配置种子 136；工具 47；`PROTOCOL_VERSION = "0.1.0"`；生产文件 ≤400 行。
