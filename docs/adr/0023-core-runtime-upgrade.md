# ADR-0023：核心 Harness 运行时统一、会话作用域与事件流升级

- 状态：已接受（2026-12-29，用户接受设计 16 并要求一次完成全部批次）
- 日期：2026-12-29
- 决策者：OpenCreative 团队
- 取代：无（落实设计 16 的 WP-1..WP-5 P0 工作包）

## 背景

设计 16 审计确认：`StateMachineAgentLoop` 存在多套装配路径与硬编码默认适配器；会话无模式/Agent Profile 字段，配置作用域只在 CLI/健康检查生效；上下文缺少项目指令、环境与 Todo；IPC 单连接无法异步执行 turn 并同时接收事件/审批；Policy 固定默认规则，Todo 无状态，Skill 忽略 frontmatter 扩展字段，子代理审批不冒泡。

参考证据见 `docs/research/20261229-core-runtime-upgrade.md`：Rig/Codex 的 AGENTS.md 指令链、Codex App Server 的通知/请求语义、OpenCode/OpenClaude 的 Todo 与权限规则、JSON-RPC 2.0 请求关联与通知规范、Agent Skills 开放标准。

## 备选方案

| 方案 | 说明 | 取舍 |
|---|---|---|
| A（采用） | 统一 `LoopRuntime`；会话作用域解析；持久事件流订阅 + `turn.submit`；Todo 入 SQLite；权限模式/规则入配置中心 | 一次性解决装配/作用域/上下文/事件/治理；对协议与 baseline 做 0.x 破坏性更新 |
| B | 在现有各注入点零散补参数 | 改动小，但无法消除装配分叉与端口不一致 |
| C | 引入外部消息总线/工作流引擎 | 超出本地单进程边界，破坏依赖方向与最小依赖原则 |

## 决策

1. **统一运行时**：新增 `harness::driver::LoopRuntime`，集中持有时钟、ID、遥测、上下文、预算规划、Prompt Cache、压缩、压缩触发、成本记账、预算、技能目录、失败分类/恢复策略、作用域解析、项目指令、环境上下文与 Todo 仓储；`Harness` 持有唯一 `Arc<LoopRuntime>`，`StateMachineAgentLoop::with_runtime` 与 `from_harness` 共用；Background/Cron/Team/Subagent 注入 turn 与 `AgentBuildContext` 全部注入同一运行时。`StateMachineAgentLoop::new` 仅保留为独立嵌入/测试的默认便捷构造，生产组合根不使用。
2. **会话模式与作用域**：协议 `Session`/`CreateSessionParams` 增加 `mode`（默认 `code`）与 `agent_profile`；`oc-protocol::modes` 定义四模式稳定常量；`ModeRegistry` 内置 code/work/design/team 能力包；`AgentRegistry` 提供 react/explore/plan/review 画像；`ConfigScopeResolver` 按 `project < mode < agent_profile < session` 叠加配置中心显式覆盖、模式提示词与画像策略，在 turn 开始时生成不可变 `HarnessSettings` 快照并过滤/强制工具白名单；`mode.list`/`agent.list` RPC 暴露目录；`session.create` 拒绝非法值；`session.compact` 使用同一作用域与工具过滤。
3. **上下文工程**：新增 `ProjectInstructionsLoader`（向上最多 8 层，`AGENTS.override.md`/`AGENTS.md`/`CLAUDE.md` 优先级，64KiB/文件与 128KiB 总量预算，元数据指纹缓存）、`EnvironmentContextProvider`（平台/shell/UTC 日期/Git 分支与 300ms 限时 `git status` 脏状态，失败降级）、`TodoFragment`；`ContextAssembler` 按固定优先级注入并计入估算；压缩提示词改为仅基于对话/工具结果并结构化保留决策、文件、命令、未决问题与下一步（`v2`）；每模型步重新装配，压缩后自动重建。
4. **事件流与异步 turn**：新增 JSON-RPC `turn.submit`（预分配 `run_id`/`turn_id` 立即返回，后台运行）与 `event.subscribe`（游标补发 + `event.notification`）；IPC 改为读写分离的 outbound 有界队列，单连接在 turn 运行期间继续响应审批/取消；订阅泵按游标查询持久事件，满队列发送 `event.desync`（`requires_snapshot=true`）并结束，不阻塞 Core；`LocalClient` 改为后台读写 + 请求 ID 关联 + 通知广播并提供 `subscribe_events`。`turn.start` 保留同步便捷路径；token 级 `model.delta` 列入 P1。
5. **治理与持久化**：新增 `session_todos` 表与 `SessionTodoRepository`，`todo_write` 事务替换清单并追加 `TodoUpdated`，`todo.list` RPC 查询，Todo 进入上下文；Skill 元数据映射 `allowed-tools`/`metadata`/`license`/`compatibility` 并在 `load_skill` 输出；新增 `permission.mode` 与 `permission.rules` 配置种子，`PermissionPolicyEvaluator` 每次读取设置快照支持热更新，`plan` 强制拒绝变更工具、`accept_edits` 自动允许编辑、`bypass` 仍尊重显式 deny 与安全护栏；子代理审批通过 `SessionApprovalProxy` 冒泡父会话。
6. **不变式**：`PROTOCOL_VERSION` 保持 `0.1.0`；SQLite 单一 `baseline` 原地更新；配置定义 134→136；内置工具保持 47；不新增第三方依赖；`references/` 只读忽略。

## 后果

- 收益：普通/后台/Cron/Team/Subagent turn 共享同一运行时；模式/画像/作用域真实驱动模型、提示词、工具与策略；上下文具备项目约定/环境/Todo 并在压缩后恢复；单连接可完成提交、订阅、审批、取消；Todo 与权限可持久化/配置化。
- 成本：协议 DTO 与 schema 增加方法/DTO；baseline 新增表与配置种子，旧数据库需删除重建；事件订阅采用 50ms 轮询 SQLite 换取最小依赖与正确游标语义，后续可替换通知器端口。
- 后续 P1：模型/工具 delta 事件、`turn.start` 直接异步化、命令 Hook 配置与更多 Hook 事件点、审批“本会话/始终允许”规则持久化、Skill allowed-tools 强制约束、MCP OAuth/Tasks 等见设计 16 §4。

## 验证

- 集成：`tests/core_runtime_modes.rs`、`tests/project_instructions.rs`、`tests/todo_persistence.rs`、`tests/permission_config.rs`、`tests/harness_stream.rs`；现有测试与 Eval cassette 重录回放。
- 门禁：`cargo xtask schema --check`、`cargo fmt --all`、`cargo clippy --workspace --all-targets --offline -- -D warnings`、`cargo test --workspace --offline --exclude oc-sandbox-native`、`cargo xtask check`。
