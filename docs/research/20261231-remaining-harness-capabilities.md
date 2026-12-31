# 调研与决策：Harness 剩余能力补齐（编排/多模态/子代理续聊/OAuth/microVM）

- 日期：2026-12-31
- 关联需求：用户要求消除 AgentLoop 编排剩余差距与 `docs/design/harness/README.md` “尚待后续阶段”能力
- 关联规则：`AGENTS.md` 第 9、10、16 节、`docs/rules/reference-research.md`
- 关联设计：`docs/design/harness/34-AgentLoop编排与Harness一体化.md`、`docs/design/harness/35-Harness剩余能力补齐.md`
- 关联 ADR：`docs/adr/0043-agentloop-orchestration.md`、`docs/adr/0044-harness-capability-parity.md`
- 调研结论：按用户明确指令采用方案 A——统一执行器构造、补齐子阶段遥测、引入外层策略总线、实现子代理续聊与审批镜像回归、实现多模态工具结果、实现 MCP 交互式 OAuth 授权码流程、增加 Kata Containers microVM 沙箱后端；持久 PTY 跨重启 supervisor、ACP/Sidecar、OTLP logs、Cron update/事件触发、厂商精确 tokenizer、出口代理白名单、桌面/TUI 客户端列为后续明确剩余项。

## 1. 问题与约束

### 1.1 本轮前差距（基线 `07b52e7`）

1. 默认执行器由 `harness/assembly/builders.rs::build_executor` 构造，作用域执行器由 `driver/assembly.rs::build_loop_executor` 构造，两份薄实现容易漂移。
2. Turn 阶段遥测只有 Prepare/Start/Loop/Finish，Context/Model/Tool/Compaction/Stop 子阶段没有独立耗时/span。
3. 外部唤醒分散在 Inbox/后台/子代理/团队/Cron/问题恢复，各自 `TurnRegistry::try_start` 并构造 loop；Goal 续跑与 Inbox 优先级判断在 pipeline 内单独实现。
4. 子代理只能新建，不能续聊已完成的子会话；审批中心已支持子代理冒泡但缺少独立回归测试。
5. `ToolOutput` 只有文本，`read_file` 对图片/PDF 直接按二进制拒绝，Provider 工具结果消息不支持多模态内容块。
6. MCP OAuth 仅支持 SEP-1046 客户端凭据，无浏览器授权码 + PKCE + 环回回调与令牌持久化。
7. 沙箱有 gVisor/容器等 OCI 运行时集成，但没有 microVM 运行时后端。

### 1.2 不变量与约束

- 依赖方向不变；`oc-core` 是唯一组合根/IO 适配层；`oc-protocol` 只放协议 DTO/常量；`oc-agent` 保持 sans-IO 状态机。
- 不引入 Bevy ECS；禁止复制第三方源码；只吸收设计模式并复用成熟 SDK（`rmcp`、`portable-pty`、`base64`、Kata Containers）。
- 0.x 开发期不做内部兼容；新增工具/配置/后端同步更新注册、策略、schema/生成物与文档。
- 安全底线：OAuth 令牌不得进入普通配置/SQLite/日志/错误/测试快照；受限文件仅作凭据存储（Unix `0600`）；环回回调仅绑定 `127.0.0.1`/`localhost`；子代理续聊必须校验父会话归属、运行状态、委派深度与模型策略。
- 不改变默认 `builtin_code` 工具集（评测 cassette 使用它）；新增的 `subagent_resume` 仅在 Harness 装配中注册。

## 2. 本地参考 Agent 全量调研

快照日期：2026-12-31。本轮关注：执行器组合、外层调度、工具结果多模态、子代理续聊/审批、MCP OAuth、microVM、PTY。

| 项目 | 提交号 | 本轮相关性 | 证据路径 | 设计模式/实现 | 可借鉴与不适用项 |
|---|---|---|---|---|---|
| aider | `5dc9490` | 低 | `references/aider/aider/coders/base_coder.py` | 单 Coder 循环、编辑格式 | 已检查；无外层策略总线/多模态工具结果/OAuth，不适用 |
| claude-code | `ff48a07` | 中（闭源代理） | `references/claude-code/mods/agents-md/hooks/names/main-loop.ts`、`mods/types/claude-code.d.ts` | 主循环 + 工具/审批/Hooks 行为契约 | 参考其多模态工具结果、子代理与审批外部行为；不复制闭源代码 |
| cline | `9989d14` | 低 | `references/cline/sdk/packages/core/src/**` | 流式工具与审批、SDK 会话 | 已检查；无对应 OAuth/microVM 编排，不采用 |
| codex | `c38deaa` | 高 | `references/codex/codex-rs/core/src/session/{turn,context_window,async_compaction}.rs`、`tasks/*`、`tools/parallel.rs`、`protocol/src/hooks.rs` | Turn/Task 分层、上下文管理、工具 Hook、并行工具 | 借鉴统一调度/阶段边界；不照搬其多 crate 规模 |
| crush | `815e019` | 低 | `references/crush/internal/backend/agent.go`、`internal/hooks/runner.go` | 后端单活 run、Hook runner | 已检查；无目标能力对应实现 |
| deepseek-harness | `e018ed8b` | 中 | `.agents/notes/archived/simplification/2026-07-24-agent-loop-observable-state-machine.zh.md`、`packages/{session,goal,subagent,mcp}` | 正交状态、少扩展边界、目标策略外层化 | 借鉴“外层策略/少边界/用户输入优先”；不采用其 Cordis 体系 |
| gemini-cli | `6506765` | 低 | `references/gemini-cli/packages/core/src/core/coreToolHookTriggers.ts` | 工具 Hook 触发 | 已检查；本批无新增对应能力 |
| goose | `bdaead1` | 低（用户降权） | `references/goose/crates/goose/src/agents/` | Rust Agent + Extensions | 已检查；不作为主参考 |
| grok-build | `2bdd1d6` | 中 | `references/grok-build/crates/codegen/xai-grok-agent/src/agent.rs`、`plugins/hooks_adapter.rs` | 不可变 Agent + 策略对象 + Hook 适配 | 参考工具/策略解耦；无本批对应 OAuth/microVM 实现 |
| minimax-code | `83d6ef8` | 中 | `references/minimax-code/packages/agent-core/src/pi-turn-runner/*`、`third_party/pi-mono/packages/coding-agent/examples/extensions/gondolin/index.ts` | turn runner 职责拆分、Gondolin microVM 工具路由、媒体处理 | 参考微 VM 路由思想与 turn 守卫；Gondolin 为 Node 运行时不直接引入 |
| openclaude | `02223d9` | 高 | `references/openclaude/src/query.ts`、`src/Tool.ts`、`src/services/tools/*`、`src/utils/hooks/*` | 单入口 query 循环、流式工具执行、压缩/恢复/Stop Hooks | 参考统一工具管线与阶段恢复；不复制 TS 源码 |
| opencode | `b12e47f1` | 高 | `references/opencode/packages/core/src/session/{context,compaction,inbox}.ts`、`runner/{index,step}.ts`、`tool.ts` | SessionContext 两阶段、Position/Inbox 边界、Step 统一恢复、工具前后 Hook | 参考外层调度/Inbox 优先级与 step 边界；不引入 Effect |
| openhands | `d013c64` | 低 | `references/openhands/src/api/**` | 前后端分离会话服务 | 已检查；能力在 Python 服务端，不直接移植 |
| pi | `a6f957f` | 中 | `references/pi/packages/agent/src/agent-loop.ts` | 双层循环、steering、turn 事件 | 参考 steering 边界与消息队列；不采用单包 TS |
| qwen-code | `b41dd701` | 低 | `references/qwen-code/packages/core/src/agents/**`、`scripts/verify-pr-vm-*` | 多代理；microVM 验证脚本 | 已检查；其 microVM 依赖专用测试基础设施，不直接复用 |
| rig | `96958b7` | 高 | `references/rig/crates/rig-agent/src/agent/{engine,runner,hook}.rs`、`rig-core/src/tool/footprint.rs` | sans-IO 状态机 + driver、HookStack、工具目录快照、资源脚印 | 参考 driver/Hook 组合与工具快照；不复制源码 |
| system-prompts-leaks | `b805324` | 非 Agent | `references/system-prompts-leaks/**` | 提示词语料 | 已检查；与编排/能力实现无关 |

## 3. 网络检索记录

检索日期：2026-12-31。`web_search` 不可用，使用 `curl.exe -L` 直接抓取；文件保存于 `%TEMP%/oc-research-20261231-remaining/` 与 `%TEMP%/oc-research-20261231-agentloop/`。

| 日期 | 目的 | 来源 URL/文献 | 状态/版本 | 关键结论 | 决策 |
|---|---|---|---|---|---|
| 2026-12-31 | Anthropic tool_result 多模态 | https://docs.claude.com/en/docs/agents-and-tools/tool-use/overview | HTTP 200，322,243 B | tool_result 内容块支持 text/image/document（与 user 内容块同构），工具可直接返回图片/文件 | Anthropic 适配器在工具结果含附件时映射为内容块数组；纯文本保持字符串以兼容 cassette |
| 2026-12-31 | MCP 授权规范 | https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization（及 2025-06-18） | HTTP 000（网络不可达） | 未能直接抓取；改用已锁定依赖 `rmcp 3.17.0` 的 `transport/auth.rs` 源码与 doc 注释（AuthorizationRequest / OAuthState / DCR / PKCE / RFC 9207 `iss` 校验）作为一手实现依据 | 复用 rmcp OAuthState + AuthorizationRequest，不自行实现发现/PKCE/刷新 |
| 2026-12-31 | OAuth PKCE 标准 | https://www.rfc-editor.org/rfc/rfc7636 | HTTP 200，296,935 B | S256 code challenge/verifier 流程，公共客户端必须使用 PKCE | 授权码流程完全委托 rmcp（内部实现 PKCE），本项目只做环回回调与令牌存储 |
| 2026-12-31 | OpenAI 工具输出多模态 | https://platform.openai.com/docs/guides/function-calling、https://platform.openai.com/docs/api-reference/responses/create | HTTP 403（Cloudflare 拦截）；`raw.githubusercontent.com/openai/openai-agents-python/...` HTTP 000 | 无法直接抓取官方页面；依据本地 Provider 结构与 Responses 输入内容块（input_text/input_image/input_file）保持同构映射 | Responses `function_call_output.output` 文本时保持字符串、含附件时映射为内容数组；OpenAI Chat 将工具附件降级为后续 user 多模态消息（协议仅用户消息支持多模态） |
| 2026-12-31 | microVM 运行时 | https://github.com/kata-containers/kata-containers | HTTP 200，364,286 B | Kata Containers 为生产级 microVM 容器运行时，可作为 Docker/OCI runtime class 使用 | 新增 `KataBackend`：复用 `docker run --runtime=<runtime>` 参数构造，默认 `kata-runtime`，缺失镜像/运行时 fail closed |
| 2026-12-31 | base64 依赖成熟度 | https://crates.io/api/v1/crates/base64 | HTTP 200，68,148 B | `base64 0.22.1` 为 Rust 事实标准 base64 实现（MIT/Apache），且已在 `Cargo.lock` 传递依赖中 | 提升为直接依赖，不自行实现 base64 编码 |
| 2026-12-31 | 前序波次框架/理论证据 | `%TEMP%/oc-research-20261231-agentloop/`（AgentScope/LangGraph/PydanticAI/OpenAI Agents SDK/Mastra/ReAct/CoALA/Reflexion/Anthropic 报告均 HTTP 200） | 同前序调研记录 | 见 `docs/research/20261231-agentloop-orchestration.md` | 继续沿用其编排与理论映射 |

## 4. 外部 Agent 框架对比（本轮增量）

| 框架 | 与本批相关机制 | 对 OpenCreative 的结论 |
|---|---|---|
| AgentScope | 官方文档（前序 200）：Hook 生命周期与 Toolkit middleware；沙箱能力导航包含多类 provider | 借鉴工具结果与沙箱适配器可插拔；不引入 Python 运行时 |
| OpenAI Agents SDK | 官方文档（前序 200）：Runner lifecycle、tools/guardrails/tracing/tool error/session | 借鉴工具执行错误/审批配置与 tracing；不引入 SDK |
| PydanticAI | 官方文档（前序 200）：Hooks/Capabilities/多沙箱 provider 抽象 | 验证沙箱后端按能力注册的 port 思路；不引入 |
| rig-core（本地 `references/rig`） | sans-IO 状态机 + HookStack + 工具目录快照 | 继续作为 Turn/工具契约的主要 Rust 设计谱系；不复制源码 |
| 本地 Codex/OpenCode/OpenClaude | context/runner/step、query 循环、Hook 生命周期 | 参考外层策略与工具管线；具体实现按本项目端口落地 |

## 5. 理论基础、论文与标准映射

| 来源 | 核心结论 | 落地映射 | 不适用/边界 |
|---|---|---|---|
| ReAct（arXiv:2210.03629） | 推理与行动交替，观测回灌驱动下一步 | 多模态 ToolOutput 作为 observation 进入下一次模型步；子代理续聊复用历史观测 | 不规定持久化/OAuth/microVM 细节 |
| CoALA（arXiv:2309.02427） | 记忆/动作空间/决策循环正交 | 外层策略总线与 Turn 内阶段解耦；工具结果附件属于外部动作观测 | 概念框架，需按本项目安全边界裁剪 |
| Anthropic Building Effective Agents（2024） | 区分 workflow 与 agent，保持简单可组合 | 保持确定性 Turn 阶段与外层策略总线；不新增通用中间件引擎 | 不含 Rust 实现细节 |
| RFC 7636（PKCE） | 公共客户端授权码必须使用 PKCE 防拦截 | MCP 授权码流程复用 rmcp 的 PKCE/state 实现，仅绑定环回回调 | 不自行实现 OAuth 协议栈 |
| MCP Authorization 规范（经 rmcp 3.17.0 源码核对） | Protected Resource Metadata、AS 发现、DCR、PKCE、iss 校验、令牌刷新 | 复用 `OAuthState`/`AuthorizationRequest`/`CredentialStore` | 规范站点本轮网络不可达，证据以官方 SDK 源码为准 |
| Kata Containers 文档/仓库 | OCI 兼容 microVM 运行时，通过 runtime class 接入容器 CLI | `KataBackend` 复用容器参数并使用 `--runtime=kata-runtime` | 需要宿主安装 Docker + Kata runtime 与镜像；未安装 fail closed |

## 6. 候选开源组件成熟度矩阵

| 候选 | 版本 | 许可证 | 采用/维护 | 本轮结论 |
|---|---|---|---|---|
| `rmcp` OAuth 模块 | 3.17.0（已锁定） | Apache-2.0/MIT | 官方 MCP Rust SDK，活跃维护 | 复用 `OAuthState`、`AuthorizationRequest`、`CredentialStore`；不自行实现发现/PKCE/刷新 |
| `base64` | 0.22.1（提升为直接依赖） | MIT/Apache-2.0 | crates.io 事实标准，已在 lock 中 | 用于 read_file 内联图片/PDF，不自写编码器 |
| `portable-pty` | 0.9.0（已锁定） | MIT | WezTerm 拆分，生产使用 | PTY 基础；独立 supervisor 架构本轮未落地（列为剩余项） |
| Kata Containers | 上游主分支（2026-12-31 抓取 README） | Apache-2.0 | CNCF 项目，K8s/OpenStack 生产采用 | 作为 microVM OCI runtime 后端；不引入 Rust 依赖 |
| 自研 `OuterPolicyBus` | 本批新增 | 项目许可 | 轻量编排胶水 | 仅统一许可/执行/遥测，不实现通用调度框架 |

## 7. 方案对比与推荐

### 7.1 备选方案

1. **方案 A（采用）**：小步补齐——执行器单一装配、子阶段遥测、外层策略总线、子代理续聊/审批回归、多模态工具结果、MCP 授权码 OAuth、Kata microVM；不引入通用中间件框架；PTY supervisor 等超大组件单独评估。
2. **方案 B**：仅修文档/配置，不实现能力。未满足用户“消除差距”要求。
3. **方案 C**：一次性自研 PTY supervisor、OAuth 协议栈、microVM guest agent 与通用调度器。风险/工作量巨大，且违反“复用成熟组件”规则（rmcp 已含 OAuth；Kata 提供 microVM runtime）。

### 7.2 推荐方案

- 推荐并执行 **方案 A**。
- 自研边界：仅 `OuterPolicyBus` 薄编排、`ToolOutput` 附件字段、`KataBackend` OCI 参数适配、OAuth 环回回调/受限文件存储；其余复用 rmcp/base64/Kata/Docker。
- 默认配置：MCP OAuth 默认仍为 `client_credentials`（向后兼容既有配置）；授权码模式显式 `flow=authorization_code`；Kata 后端需显式 `backend=kata` + `container_image` + 可选 `container_runtime`（默认 `kata-runtime`）。
- 不采纳：自研 OAuth 发现/PKCE/刷新、自研 base64、自研 microVM VMM、通用可配置 Turn 中间件、复制参考项目源码。

## 8. 自我否定批评

1. **“外层策略总线会不会是第二个上帝对象？”** 总线仅持有 factory/turns/telemetry，提供 `try_start`/许可执行/`request_wake`/`wait_idle`；Goal 只把决策函数移到 `outer_policy::continuation`，不承载 turn 状态或模型逻辑。
2. **“子代理用事件恢复类型是否脆弱？”** 曾尝试写 `session.agent_profile`，导致 `ConfigScopeResolver` 校验失败（子代理类型不是 AgentRegistry 画像）；改用 `SubagentStarted` 事件中的 `subagent_type` 元数据，避免污染画像语义；若事件缺失则 fail closed `NotResumable`。
3. **“多模态工具结果会不会破坏 cassette？”** 纯文本路径保持原样（Anthropic/Responses 仍传字符串；OpenAI Chat 仅附件时新增 user 消息）；`builtin_code` 工具集未变化；仅 `read_file` 对图片/PDF 新分支。
4. **“base64 是否重复造轮子？”** 否；提升 lock 中已有 `base64 0.22.1` 为直接依赖。
5. **“MCP OAuth 令牌持久化是否违反密钥规则？”** 令牌不写入配置/SQLite/日志/错误；仅写入用户应用数据目录 `mcp-oauth/<sha256(url)>.json`，Unix 强制 `0600`；后续可扩展系统 keyring 写入端口。授权码流程复用 rmcp 的 state/PKCE/iss 校验，不自行实现协议。
6. **“Kata 后端是否只是换名 gVisor？”** Kata 与 gVisor 同属 OCI runtime class，但 Kata 使用硬件虚拟化 microVM；本项目不实现 VMM/guest agent，复用 Kata 生产运行时；缺少 Docker/Kata/image 时 fail closed。
7. **“PTY 跨重启重附着为什么没做？”** 需要独立常驻 supervisor 进程、跨进程 PTY 所有权/重连协议、会话持久化与多个终端工具；本轮在剩余预算内优先交付上述纵向能力，PTY supervisor 与 TUI 终端流保持明确待办，不以内存态 demo 冒充。

## 9. 用户确认

- 确认方式：用户在上一轮最终答复后明确要求“提交 push。然后开始消除……这些全部差距”（含执行器统一、子阶段遥测、外层策略总线、README 尚待能力）。
- 工具限制：环境无可用选项式 ask-user-question（Default 模式），按用户明确指令与 Skill 规则记录后执行方案 A。
- 关联 ADR：`docs/adr/0044-harness-capability-parity.md`。

## 10. 实现边界、风险与不采纳项

- 目标：列于 §1.1 的 7 类差距（其中 PTY supervisor 列为本轮未完成、明确残留项）。
- 端口/模块：`tool_executor/assembly.rs`、`driver/pipeline/stage.rs`、`driver/outer_policy/*`、`subagent/{ports,manager,types}`、`tools/subagent/resume.rs`、`tools/read`、`context/fragments/conversation.rs`、`provider/*`、`mcp/{config,client/oauth,oauth_store}`、`execution/sandbox/backends/kata.rs`。
- 风险：OAuth 需用户浏览器交互与可达授权服务器；Kata 依赖宿主安装；OpenAI Chat 工具附件降级为文本/图片 user 消息；`subagent_resume` 需要历史 `SubagentStarted` 事件。
- 不采纳项：系统 keyring 写端口（后续）、OAuth 设备码/客户端元数据文档（rmcp 已支持但本项目未暴露配置）、通用 TurnMiddleware、PTY supervisor、ACP/Sidecar、OTLP logs、Cron update/事件触发、厂商 tokenizer、出口代理白名单、桌面/TUI 客户端。

## 11. 验收与回归计划

- 单元/集成测试：`turn_stage_metrics`（含子阶段/压缩）、`outer_policy_bus`、`subagent_resume`、`subagent_approval`、`multimodal_tool_results`、`provider_p2`（三协议工具多模态映射）、`mcp_p2` + `testing::mcp`（OAuth 配置/凭据存储）、`sandbox_backends`（Kata）。
- 全量门禁：`cargo xtask check`、`cargo xtask schema --check`；注意新增 `SUBAGENT_RESUME` 常量不改变 JSON Schema（仅工具名常量）。
- 文档：设计 35、ADR 0044、README 进度/待办、`agent-verified-components.md` 第 8 节。
