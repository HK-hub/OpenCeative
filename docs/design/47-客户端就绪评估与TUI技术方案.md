# 47 客户端就绪评估与 TUI 技术方案（待确认）

- 状态：待用户确认（2027-01-01，调研完成，未开始编码）
- 关联调研：`docs/research/20270101-client-readiness-tui-desktop.md`

## 1. 结论

1. **可以开始客户端开发**：服务端 Harness、本地 IPC、协议 schema、异步 turn/流式事件、审批/问题、Inbox、终端会话、事件触发、ACP 均已就绪，`cargo xtask check` 全量通过。
2. **建议先 TUI、后桌面端**：TUI 为纯 Rust 薄客户端，与 `oc-protocol`/`oc-client` 同语言同类型，无需 Node 运行时；桌面端需等待 UI 原型（AGENTS §13 要求 shadcn 组合检索与原型评审）并补 TS 协议生成。
3. **TUI 技术栈**：`ratatui 0.30.2` + `crossterm 0.29.0` + `ratatui-textarea 0.9.5` + `syntect 5` + `unicode-width/segmentation/linebreak/bidi`；参考 Codex `codex-rs/tui` + `app-server` 分层与 Grok `xai-grok-pager`。
4. **桌面端技术栈（后续）**：Electron + electron-vite + React 19 + TypeScript + Tailwind + shadcn/ui + TanStack Query + Zustand；main 进程管理 Core 子进程与本地 IPC，preload 白名单桥接，Renderer 不接触 Core socket/Token。

## 2. 客户端前置工作 C0（TUI 第一阶段内完成）

| 工作包 | 内容 | 验收 |
|---|---|---|
| C0-1 `oc-client` 类型化与韧性 | 类型化 RPC 方法（session/turn/approval/question/inbox/terminal/model/config 等）；自动重连 + `event.subscribe(after_seq)` 续订；收到 `event.desync` 返回“需快照重载”信号；通知分流（持久事件、`event.delta`、审批、问题） | `oc-client` 契约测试：断线重连续传、desync、delta 序列 |
| C0-2 启动器/生命周期 | `launch` 模块：连接已有端点或拉起 Core 子进程（随机 Token、就绪探测、退出回收、日志脱敏）；`oc-cli` 提供 `opencreative` 客户端入口的底层支持 | 断开/退出无孤儿进程；Token 不落盘不入日志 |
| C0-3 能力常量 | `capabilities` 增补 `terminal.sessions`、`event_trigger.manage`（服务端与客户端协商） | initialize 能力测试 |
| C0-4 事件 reducer 契约 | 定义持久事件 + 瞬时 delta + `stream_reset` 合并为 UI 消息模型的状态机（TUI/未来 Desktop 复用同一套语义） | 单元/契约测试（草稿→reset→最终） |

## 3. TUI 架构（Rust，`apps/tui`）

```text
apps/tui (bin: opencreative-tui)
  ├── app/        启动参数、连接/拉起 Core、登录/配置
  ├── client/     oc-client facade 封装（重连、事件分流、controller 租约）
  ├── state/      纯 Rust 事件 reducer（会话、消息流、工具调用、审批、输入队列）
  ├── ui/         ratatui 组件（chat、composer、sidebar、approval、question、settings、terminal）
  ├── input/      键盘映射、命令面板、/ 命令、@ 文件、$ skill 补全
  └── theme/      dark/light 语义色 + 中英文 i18n key
```

依赖方向：`apps/tui -> oc-client -> oc-protocol`，禁止依赖 `oc-core`。

## 4. TUI 交互范围（分期）

- **T1 主流程**：连接/拉起 Core；项目与会话列表；创建会话；流式对话（文本/reasoning/工具调用卡片）；`stream_reset` 草稿清理；取消 turn（`turn.cancel`）；审批弹窗（`approval.list/respond`）；`ask_user_question` 表单（`question.list/respond`）。
- **T2 效率能力**：Inbox 队列（排队/编辑/steer/send_now）；模型/模式切换（`model.list`/`mode.list`/`agent.list`）；Goal/Task/Cron/后台任务面板；`/` 命令、`@` 文件、`$` 技能补全；Markdown + syntect 代码高亮。
- **T3 终端与设置**：`terminal.*` 会话面板（spawn/write/read/resize/kill，增量游标渲染）；设置页（`config.*` 读写，凭据仅显示 `credential:` 引用）；主题/中英文切换。

## 5. 桌面端（后续，待原型）

- 先决条件：UI/UX 原型（`apps/desktop/README.md` 要求）+ `packages/protocol` TS 生成（G2）+ Electron 安全脚手架设计（AGENTS §12）+ shadcn 组合检索记录（AGENTS §13）。
- 安全与架构：main 进程 spawn Core（`serve` 或 `--pty-daemon-endpoint`）+ 持有 Token + 连接本地 IPC；preload 白名单方法；Renderer `contextIsolation:true`/`nodeIntegration:false`/`sandbox:true`/CSP，仅通过 `@opencreative/protocol` 类型与 preload API 交互。
- UI：shadcn/ui + AI Elements（Chat/Conversation、Prompt Input、AI Message、File、Model Select、Session List、Tool/Diff、Approval、Settings、Command Palette），首期支持 dark/light 与 zh-CN/en-US。

## 6. 待确认选项

同 `docs/research/20270101-client-readiness-tui-desktop.md` §6：先 TUI（推荐）/ 先 Desktop / 并行；TUI 栈固定 Rust ratatui+crossterm；桌面端固定 Electron+React+shadcn。
