# 客户端就绪评估与 TUI/Desktop 技术选型调研

- 日期：2027-01-01
- 范围：`OpenCreative` 是否可开始 TUI/桌面客户端开发；若可，先做 TUI 还是桌面端；TUI 与桌面端技术栈、参考 Agent 实现与架构。
- 关联设计：`docs/design/47-客户端就绪评估与TUI技术方案.md`

## 1. 服务端就绪度评估

### 1.1 已具备（可支撑客户端）

| 能力 | 证据 | 状态 |
|---|---|---|
| 本地 IPC JSON-RPC 2.0（Windows 命名管道 / Unix socket） | `crates/oc-core/src/ipc.rs`、`crates/oc-client/src/lib.rs`（握手、请求 id 关联、通知广播） | 就绪 |
| 协议与 schema | `crates/oc-protocol`（`PROTOCOL_VERSION=0.1.0`）、`cargo xtask schema` 生成 `packages/protocol/schema/protocol.schema.json` | 就绪 |
| 会话/项目/控制器租约 | `session.*`、`project.*`、`session.controller.*` RPC | 就绪 |
| 异步 turn 与流式输出 | `turn.submit`/`turn.cancel`、`event.subscribe`、`event.delta`（文本/reasoning/tool delta + `stream_reset`）、`event.desync` | 就绪 |
| 交互闭环 | `approval.*`、`question.*`、`session.inbox.*`（排队/编辑/steer/send_now） | 就绪 |
| 模型与配置 | `model.list`、`config.*`、`prompt.*`、`skill.*`、`memory.*` | 就绪 |
| 持久终端 | 第二批新增 `terminal.list/spawn/write/read/resize/kill/remove`、`oc-pty-daemon` 跨重启重附着 | 就绪 |
| 自动化 | Cron、事件触发、后台任务、Goal、Task、Team、MCP、Checkpoint/Fork | 就绪 |
| 外部互操作 | ACP v1 stdio（`opencreative-core acp`） | 就绪 |
| 质量门禁 | `cargo xtask check`（schema/fmt/clippy/test/doc）全量通过 | 就绪 |

结论：服务端 Harness 与第一方协议已具备客户端开发所需的全部运行面，**可以开始客户端开发**。

### 1.2 客户端前置缺口（不阻塞启动，但需在第一批客户端工作内补齐）

| 编号 | 缺口 | 影响 | 处理建议 |
|---|---|---|---|
| G1 | `oc-client` 过薄：仅 `connect/initialize/health/subscribe_events/call` | 客户端需自行拼接类型化方法、重连与事件分流，易重复/漂移 | 扩展 `oc-client`：类型化 facade、自动重连 + 游标重订阅/desync 快照、通知分流（持久事件/瞬时 delta/审批/问题） |
| G2 | `packages/protocol` 仅有 JSON Schema，无 TypeScript 生成物 | 桌面端无法直接获得类型安全协议客户端 | 在 `cargo xtask schema` 增加 TS 生成（含 `stream_reset`/`event.delta` 通知联合类型） |
| G3 | 能力常量未声明 `terminal.*`/`event_trigger.*` | 客户端无法按能力降级 | 在 `oc_protocol::capabilities` 增补常量并在 initialize 白名单登记 |
| G4 | 无客户端启动器：`serve` 需显式 endpoint/token/database | TUI/桌面端需自行管理 Core 生命周期与一次性 Token | 提供 `launch`/`connect` helper：自动发现或拉起 Core、生成随机 Token、就绪探测、退出清理 |
| G5 | 缺少客户端侧 E2E 契约测试（真实 Core 二进制 + mock provider 的流式/审批/重连） | 协议回归只能靠服务端测试发现 | 增加 `oc-client` 契约测试与 TUI 冒烟测试夹具 |
| G6 | 桌面端 UI/UX 原型未提供 | Electron Renderer 无法进入实现（AGENTS §13 要求先检索 shadcn 组合并评审原型） | 等待原型后单独走桌面端设计评审 |
| G7 | 旧文档冲突：`docs/design/05-技术选型文档.md` 仍写 Electron 35/@lobehub 且称废弃 shadcn/Rust | 与现行 AGENTS.md（§12 Electron 安全、§13 shadcn/ui、apps/README Rust ratatui）矛盾 | 以 AGENTS.md 为最高优先级；新设计文档显式声明旧章节作废，后续清理 |

## 2. 本地参考项目扫描（references/，2027-01-01）

### 2.1 TUI 参考

| 项目 | 证据 | 实现方案 | 对本项目启示 | 结论 |
|---|---|---|---|---|
| codex | `codex-rs/tui`、`app-server`、`app-server-client`、`app-server-daemon`、`app-server-transport`；`tui/Cargo.toml`（`ratatui 0.30.2`、`crossterm 0.29.0`、`ratatui-macros 0.7.2`、`syntect 5`、`unicode-width/bidi/linebreak/segmentation`） | Rust `ratatui` TUI 作为 `app-server` 的薄客户端；服务端/客户端/传输/守护进程拆 crate；CJK 宽度与代码高亮用成熟 crate | 与本项目“Core 独立 + 本地 IPC + Rust 客户端”最接近；直接借鉴其架构分层与 ratatui 依赖组合，不复制源码 | **采用架构范式** |
| grok-build | `crates/codegen/xai-grok-pager/Cargo.toml`（`ratatui` + `crossterm` + `xai-ratatui-textarea`/`xai-ratatui-inline`）；`xai-acp-lib` | Rust `ratatui` pager + 自研 textarea/inline 控件 | 验证 Rust TUI 与 ACP 并存；输入框/内联控件可优先寻社区维护 crate（`ratatui-textarea 0.9.5`） | 参考 |
| crush | `go.mod`（`charm.land/bubbletea/v2`、`lipgloss/v2`） | Go Bubble Tea + Lipgloss | 成熟 TUI 体验参考（主题/布局）；但与 Rust Core 异构，需双运行时 | 不采用 |
| opencode | `packages/tui/package.json`（`@opentui/solid` + `solid-js`） | TypeScript + OpenTUI/Solid | 证明“非 Rust TUI”可行；但需 Node/Bun 运行时且与 Rust `oc-protocol` 类型分离 | 不采用 |
| gemini-cli / qwen-code | `packages/cli/package.json`（`ink` + `react 19`） | Node Ink/React TUI | CLI 生态成熟；但 TUI 启动依赖 Node、与 Rust 客户端 SDK 不共享类型 | 不采用 |
| minimax-code / pi / deepseek-harness | `packages/tui`、`apps/p2/src/tui`、`apps/cli` | TS/自定义 TUI | 交互范式参考；技术栈不匹配 | 排除 |

### 2.2 桌面端参考

| 项目 | 证据 | 实现方案 | 启示 | 结论 |
|---|---|---|---|---|
| deepseek-harness | `apps/desktop/package.json`（`electron ^44.11.5`、`react ^19.3.1`、`vite ^6.4.3`、`electron-builder`、`electron-updater`）；`apps/desktop-host` | Electron + React + Vite + 独立 host | 与本项目 Electron + React 方向一致；验证 Electron 现代版本与 electron-builder 打包路径 | 参考（后续桌面端） |
| cline | `apps/examples/desktop-app/package.json`（Tauri 2 + `@tauri-apps/api` + sidecar + Radix/Base UI） | Tauri + Web 前端 + Node sidecar | Tauri 体积优势明显，但 AGENTS §12/§13 已锁定 Electron + shadcn；不改变现行规则 | 不采用（记录对比） |
| opencode | `packages/desktop/apps/desktop`（Rust host + 嵌入式浏览器引擎 + 自有 Windows 平台适配） | 自研 Rust 桌面宿主 | 控制力强但工程量大；不符合团队 React/shadcn 技能与规则 | 不采用 |
| openhands | `electron/package.json`（Electron `agent-canvas`） | Electron 桌面 | 验证 Electron 路线；安全配置需按 AGENTS §12 加固 | 参考 |
| claude-code / openclaude | `openclaude/src/commands/desktop`、`terminalSetup` | 桌面入口 + 终端安装引导 | 客户端启动/安装体验参考 | 参考 |

## 3. 网络检索记录（2027-01-01）

`web_search` 不可用；使用 `curl.exe` 与 `cargo info` 核对：

| 来源 | URL/命令 | 状态 | 用途 |
|---|---|---|---|
| Tauri 官网 | `https://tauri.app/` | 200 | 确认 Tauri 2 活跃；作为桌面候选对比 |
| Ink 仓库 | `https://github.com/vadimdemedes/ink` | 200 | 确认 Ink 生态活跃 |
| ratatui 官网 | `https://ratatui.rs/` | 000（超时） | 改用 `cargo info` 与 references 实证 |
| electron 官网 | `https://www.electronjs.org/` | 000（超时） | 以 references 与 crates/npm 生态实证 |
| crates.io（rsproxy） | `cargo info ratatui` / `crossterm` / `ratatui-textarea` / `tui-textarea` | 成功：ratatui 0.30.2、crossterm 0.29.0、ratatui-textarea 0.9.5、tui-textarea 0.7.0 | 版本与维护核对（实施时以 `cargo tree` 校验兼容） |
| shadcn/ui | 已有 AGENTS §13 强制规则 + 既有调研 | — | 桌面端 UI 必须走 shadcn/Radix/Tailwind + 组合检索（AI Elements 等） |

## 4. 理论/标准映射

1. **CQRS/事件驱动 UI（Fowler 2014；Young 2010）**：Core 持久事件 + 瞬时 delta + 游标重同步；映射 TUI/桌面事件 reducer 与 desync 快照重载。
2. **SSE/增量流语义（W3C EventSource；本项目 `event.delta`/`stream_reset`）**：尝试复位丢弃草稿增量；映射 TUI 流式缓冲清空。
3. **人机交互响应时延（Nielsen, “Response Times: The 3 Important Limits”, 1993）**：TUI 输入/流式渲染需即时反馈；映射 ratatui 帧驱动 + 批量合并增量。
4. **命令模式与分层架构（GoF；Hexagonal Architecture, Cockburn 2005）**：TUI/Desktop 仅依赖 `oc-protocol`/`oc-client` 端口，不链接 Core。
5. **Electron 安全基线（Electron Security Checklist；AGENTS §12）**：contextIsolation/sandbox/CSP/白名单 preload（桌面端阶段）。

## 5. 方案对比与建议

### 5.1 先做 TUI 还是 Desktop

| 方案 | 描述 | 结论 |
|---|---|---|
| A（推荐） | 先 TUI：Rust `ratatui + crossterm` 薄客户端；先补 `oc-client` 类型化/重连（G1）+ 启动器（G4）+ 能力常量（G3），再做 TUI 主流程 | **推荐** |
| B | 先 Desktop：Electron + React + shadcn | 阻塞于 UI 原型未提供（G6）、TS 协议生成（G2）与 Electron 安全脚手架；且客户端价值验证更慢 |
| C | 并行 | 同时推进会导致 `oc-client` 契约未稳定时两套客户端分叉；共享协议/重连语义需先冻结 |

理由：TUI 是纯 Rust，与 `oc-protocol`/`oc-client` 共享类型、单一二进制、无需 Node 运行时；Codex/Grok 已验证 Rust ratatui 路线；TUI 可在无 UI 原型情况下先做交互与协议验证，为桌面端沉淀事件 reducer/状态机设计。

### 5.2 TUI 技术栈

| 候选 | 版本/证据 | 优点 | 缺点 | 结论 |
|---|---|---|---|---|
| Rust ratatui + crossterm（Codex 0.30.2/0.29.0、Grok） | 参考项目实证；`ratatui 0.30.2`、`crossterm 0.29.0` 可获取 | 与 Core 同语言、单二进制、共享协议类型、性能与 CJK 宽度生态完善（unicode-width/segmentation/linebreak/bidi） | 团队需写 Rust UI 样板 | **采用** |
| TS Ink | Gemini/Qwen 采用 | React 模型、组件生态 | 需 Node 运行时、跨语言协议类型 | 不采用 |
| TS OpenTUI + Solid | OpenCode 采用 | 现代终端渲染 | 新生态、Node/Bun 运行时、与 Rust 类型割裂 | 不采用 |

配套候选：`ratatui-textarea 0.9.5`（多行输入，实施前校验与 ratatui 0.30 兼容）、`syntect 5`（代码高亮，Codex 采用）、`unicode-*` 宽度/断行。

### 5.3 桌面端技术栈（后续阶段）

| 候选 | 证据 | 结论 |
|---|---|---|
| Electron + electron-vite + React 19 + TS + Tailwind + shadcn/ui + TanStack Query + Zustand | AGENTS §12/§13、apps/desktop README、DeepSeek desktop 实证（Electron 44 + React 19 + Vite） | **锁定** |
| Tauri 2 + Web 前端 | Cline desktop-app 实证；体积小 | 与 AGENTS §12/§13 及团队栈冲突，不采用 |
| Rust 自研桌面宿主 | OpenCode desktop 实证 | 工程成本过高，不采用 |

桌面端架构建议：Electron main 进程负责 Core 生命周期（spawn `opencreative-core serve` 或 `--pty-daemon-endpoint`）与 IPC 连接（Node `net` 访问命名管道/Unix socket）；preload 仅暴露白名单方法；Renderer 仅使用 `packages/protocol` 生成的类型与 `packages/ui` 的 shadcn 组件，通过 main 转发 RPC/事件，不接触文件系统/Core socket/Token。

> 选项确认工具说明：本轮处于 Default 模式，`request_user_input` 工具不可用（返回 “request_user_input is unavailable in Default mode”），因此按规则记录无法询问原因，方案保持“待用户确认”状态，不开始任何客户端编码。

> 后续补充（2027-01-01）：用户确认“先 TUI + 先 C0”后，实施中发现另一个协议缺口——缺少读取会话活动时间线历史消息的 RPC（客户端无法恢复完整对话与工具结果）。已在 C0 中补充 `session.messages`（`SessionIdParams -> SessionMessagesResult`），与 `session.update`、`workspace.search_files` 一并见 `docs/adr/0056-tui-c0-protocol-and-client.md`。

## 6. 方案选项（待用户确认）

| 选项 | 内容 |
|---|---|
| 1 | 先 TUI（推荐）：先完成 C0（`oc-client` 类型化 + 重连/desync + 启动器 + 能力常量 + 契约测试），再实现 TUI 主流程 |
| 2 | 先 Desktop：先补 TS 协议生成与 Electron 安全脚手架，等待 UI 原型 |
| 3 | 并行推进 TUI 与 Desktop |

TUI 技术栈默认推荐 **Rust `ratatui 0.30.2 + crossterm 0.29.0`**，配套 `ratatui-textarea`/`syntect`/`unicode-*`；桌面端锁定 **Electron + React 19 + TypeScript + Tailwind + shadcn/ui**。

## 7. 自我否定与风险

1. **“协议已齐是否等于可以直接写 UI？”** 否。`oc-client` 缺少类型化封装与自动重连/desync 处理，TUI 若直接裸用 `call` 会把重连与事件分流逻辑散落在 UI 层；因此把 G1/G3/G4 纳入 TUI 第一阶段（C0）前置。
2. **“Electron vs Tauri 是否需要重新选？”** AGENTS §12/§13 已锁定 Electron + shadcn；DeepSeek desktop 实证 Electron 44 + React 19 + Vite。Tauri 仅记录对比，不推翻现行规则。
3. **“旧技术选型文档说废弃 shadcn/Rust 怎么办？”** AGENTS.md 为最高优先级；旧 `05-技术选型文档.md` 相关章节标记为历史内容，后续单独清理，避免用旧文档指导客户端实现。
4. **“TUI 是否直接调用 Core 内部？”** 禁止：只能依赖 `oc-protocol` 与 `oc-client`（AGENTS §1/§2），否则违背端口适配器与依赖方向。
5. **“桌面端是否需要等 TUI 完全结束？”** 不必须；但应在 `oc-client` 契约与事件 reducer 稳定、UI 原型到位后再启动 Renderer 实现，避免返工。
