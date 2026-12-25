# OpenCreative v3 Alpha 范围与验收

## 1. Phase 0：当前交付

本阶段只完成需求、架构与仓库架构初始化，不创建客户端代码、业务实现或工程 workspace：

1. v3 决策、架构、选型、协议与规范文档。
2. 产品与模式需求文档（`docs/requirements/`）。
3. monorepo 目录边界、阶段说明与客户端原型门禁。
4. 研发规范、代码规范、架构规范、ADR/RFC 与评审流程。

## 2. Phase 1：工程骨架（已完成基础版，2026-12-24）

在原型评审前可推进 Core/协议工程骨架，但不得提前实现客户端页面：

1. Cargo workspace + pnpm workspace 最小骨架。
2. `oc-protocol` 类型、JSON-RPC 与 JSON Schema/TS 生成链路。
3. `oc-agent` 纯状态机与确定性测试。
4. `oc-core` SQLite 存储、控制器租约基础与健康 RPC。
5. 统一检查、依赖边界检查与 CI 骨架。

已落地：`oc-protocol`、`oc-agent`、`oc-plugin-api`、`oc-core`、`oc-client`、`oc-cli`、`xtask` 与 `oc-plugin-code`；协议 JSON Schema 已生成；本地 IPC、SQLite 单写者存储、controller 租约、事件游标、CLI 与统一检查均有测试覆盖。客户端代码保持未实现。

服务端 Harness 首批也已落地（2026-12-24）：`StateMachineAgentLoop`、`ChatProvider` 端口与 Mock/OpenAI Chat SSE 适配器、首批本地工具注册表、`RulePolicyEvaluator` 默认策略、`ApprovalBroker`、`turn.start`/`turn.cancel`/`approval.respond`、消息与 turn/审批事件持久化；详见 `docs/research/20261224-harness-agent-loop.md`。

长会话上下文压缩与 CLI 真实 Provider 配置也已接入：自动阈值 + `session.compact` 手动压缩、`ContextCompacted` 事件与上下文投影、`--model`/`--base-url`/`OPENAI_API_KEY`；详见 `docs/research/20261224-context-compaction.md`。

## 3. Phase 2：首个 Code Alpha（原型评审后）

- 会话创建：选择项目目录，可选 Git 分支/worktree，固定 cwd。
- 对话与流式事件：Electron 展示文本、工具卡片、审批与错误恢复。
- 工具：读写/增删改移文件、`list_dir`、`glob`、`grep`、`run_command`（PTY）、`web_fetch`、`web_search`、`todo_write`。
- Provider：三种 wire adapter，API Key 凭据引用与系统凭据库。
- 上下文：自动 + 手动压缩，压缩事件化追加。
- 扩展：MCP client；ACP 后置。
- 多端：单 active controller + observer；事件游标补发。
- 权限：allow/ask/deny 规则 + 审批；v1 无 OS 沙箱并明示。
- 客户端 UI 以评审通过的原型与交互契约为前置输入。

## 4. 验收标准

- `cargo xtask check` 通过；CI 在 Windows、macOS、Linux 执行构建与测试。
- TypeScript 协议生成物与 Rust schema 完全一致。
- Electron Renderer 无 Node 访问；preload 只暴露白名单方法。
- Web UI 全部基于 shadcn/ui；新增组合有组件检索记录，无替代 UI 框架或自造基础件。
- 首期关键页面与状态在 Light/Dark 与 `zh-CN`/`en-US` 下均通过验证。
- Core 可按需启动、附着、健康检查与正常退出；重启后 SQLite 状态可恢复。
- 控制器冲突、事件游标、非法 JSON-RPC 与协议版本不匹配有确定性测试。
- 任何新增公共接口、依赖方向或持久化不变量都有文档/ADR 依据。

## 5. 明确不在 Alpha

- work/design/team 完整运行时与团队 UI。
- OAuth 订阅登录。
- OS 沙箱后端（Landlock/Seatbelt/AppContainer 等）。
- ACP 适配器实现、动态 ABI 插件、WASM 插件运行时。
- 正式 Rust/TS Agent SDK 与 TUI 验收。
- 云端/多用户/局域网协作。
