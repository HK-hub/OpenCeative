# TUI 深度调研：功能对标、架构设计与技术选型（Codex / OpenCode / Claude Code 等）

- 日期：2027-01-01
- 范围：OpenCreative TUI 客户端（先 TUI、先 C0 前置；用户确认 `2A`，按“先 TUI + 先 C0”解读并记录）。
- 关联设计：`docs/design/48-TUI客户端架构与实施计划.md`
- 关联前序：`docs/research/20270101-client-readiness-tui-desktop.md`、`docs/design/47-客户端就绪评估与TUI技术方案.md`

> 选项工具说明：本轮处于 Default 模式，`request_user_input` 不可用；用户已在消息中明确选择 `2A`（先 TUI 方向 + 先 C0 前置），并明确要求写 TUI 前深度完整 research opencode、claude code、codex 等 Agent 的 TUI 功能、架构、实现、依赖包、SDK、框架。本文件为该深度调研记录。

## 1. 问题、目标与约束

1. 深度拆解 Codex、OpenCode、Claude Code 以及 Grok Build、Crush、Gemini CLI、Qwen Code、Cline、DeepSeek Harness、miniMax Code、pi、Goose、OpenHands、Aider、Rig、OpenClaude 等项目的 TUI/终端交互功能、架构分层、事件流、状态管理、依赖与测试方式。
2. 以 OpenCreative 现有 `oc-protocol`/`oc-client`/Core 边界为约束，确定 TUI 的架构、功能分期（T1/T2/T3）、C0 前置（客户端 SDK 与协议缺口）与验收标准。
3. 约束：TUI 只能依赖 `oc-protocol` 与 `oc-client`，不得依赖 `oc-core`；Rust 2024、`forbid(unsafe_code)`；所有 UI 文案/主题/键位/状态可配置；必须先复用成熟 crate（ratatui/crossterm/syntect/pulldown-cmark/unicode-* 等）；遵守 400 行文件/50 行函数等编码规范。

## 2. 本地参考项目全量扫描（references/，2027-01-01）

| 项目（提交） | 相关性 | 证据路径 | 技术栈/依赖 | 架构与 TUI 要点 | 取舍 |
|---|---|---|---|---|---|
| **codex**（`c38deaa`） | **TUI 核心对标** | `references/codex/codex-rs/tui/`、`app-server/`、`app-server-client/`、`app-server-daemon/`、`app-server-transport/`、`app-server-protocol/`；`tui/Cargo.toml`；`codex-rs/Cargo.toml`（ratatui `0.30.2`、crossterm `0.29.0`、ratatui-macros `0.7.2`） | Rust；`ratatui 0.30.2`（features: scrolling-regions/unstable-backend-writer/unstable-rendered-line-info/unstable-widget-ref）、`crossterm 0.29`（base-layout-key/bracketed-paste/event-stream）、`ratatui-macros 0.7.2`、`syntect 5`（parsing/plist-load/regex-onig）+ `two-face 0.5`、`pulldown-cmark`、`unicode-width/segmentation/linebreak/bidi`、`textwrap`、`diffy`、`image`、`vtparse`、`insta`/`pretty_assertions`（测试）、平台剪贴板（Windows `clipboard-win`、Linux `wl-clipboard-rs`、macOS `objc2 NSPasteboard`） | **进程/协议分层**：TUI 只是 `app-server` 的客户端（`codex-app-server-client`：`AppServerClient`/`InProcessAppServerClient`/`RemoteAppServerClient`；`app-server-daemon`、`app-server-transport` 独立）；**Elm 风格事件循环**：`app.rs` 顶层 App + `AppEvent` 枚举 + `AppEventSender`（unbounded mpsc）+ `FrameRequester`/帧率限制 + `custom_terminal`/`SynchronizedUpdate`；**转录/内联渲染**：`chatwidget`、`transcript_view`、`pager_overlay`、`insert_history`、`alternate_screen`、`terminal_capabilities`（键盘模式/滚动策略/终端能力探测）、`render`（markdown+syntect 高亮）、`diff_render`、`resume_picker`、`statusline_provider`、`notifications`、`external_editor`、`file_search`、`mentions_v2`、`command_popup`、`bottom_pane`（composer/approval/mcp elicitation/async questions/feedback/picker）、`keymap`（按 context 分组绑定 + vim normal/operator/text-object + 用户覆盖）；**slash 命令** 70+（`/model` `/permissions` `/plan` `/goal` `/compact` `/new` `/resume` `/fork` `/worktree` `/review` `/diff` `/status` `/usage` `/theme` `/statusline` `/keymap` `/vim` `/mcp` `/skills` `/hooks` `/agents` `/subagents` `/ps` `/stop` `/raw` `/export` `/copy` `/daemon` `/rc`…）；**测试**：`test_backend.rs` + `insta` 快照（`src/snapshots/*.snap` 数百个）+ 大段行为测试 | **采用**：协议/客户端/TUI 分层、Elm 事件循环 + frame requester、ratatui 组件与依赖组合、快照测试、上下文 keymap、审批/提问/对话/文件搜索/命令弹窗交互范式；**不照搬**：云账号/语音/Pets/Remote Control/巨量 slash 命令与 70+ 子模块，MVP 只做核心子集 |
| **opencode**（`b12e47f1`） | **TUI 核心对标** | `references/opencode/packages/tui/`（`package.json`、`src/app.tsx`、`src/routes/{home,session}`、`src/component/**`、`src/context/**`、`src/config/keybind.ts`、`test/**`）；`packages/client`（codegen、`src/promise|effect|solid`、SSE 解析）；`packages/server` | TypeScript/Bun；`@opentui/core`/`@opentui/keymap`/`@opentui/solid 0.9.18`、`solid-js`、`effect`、`fuzzysort`、`get-east-asian-width`、`remeda`；client 由 schema 生成（`packages/client/script/generate.ts`），SSE `/event`（最大 16MB 帧，CRLF 归一），`solid/data.ts` 做流式重放/合并（`live`/`reloaded` 状态解决增量与重载竞态） | **组件化 TUI**：Solid 响应式；`dialog-*` 覆盖 model/agent/session-list/theme/MCP/skill/worktree/workspace/diff/shell-output/image-preview/command-palette/status/config/usage/pair 等；`prompt/` 自动补全、draft stash、附件；`routes/session` 含 sidebar、find、permission、composer、jobs/shell/subagents tabs；`keybind.ts` 采用 Leader（`ctrl+x`）+ 上下文绑定 + schema 校验；`context/` 分离 client/data/route/theme/permission/clipboard/editor/location；测试用 Bun + `test/fixture/tui-client.ts` 模拟 SSE + simulation 目录 | **采用**：schema codegen 客户端、事件增量重放状态机（对应我们的 `event.delta` + `stream_reset`）、Leader 键位与上下文键位、dialog/panel 组件清单、ts 侧不要照搬 OpenTUI；**不采用**：OpenTUI/Solid/Bun 运行时（与 Rust Core 类型割裂、需额外分发） |
| **claude-code**（`ff48a07`，闭源/仅文档与类型） | **UX 功能对标** | `references/claude-code/CHANGELOG.md`（TUI 变更日志）、`mods/types`、`commands/`、`system-prompts-leaks`；`openclaude` 为其开源兼容实现参考（React 19 / Ink 系） | 官方为 Node/Ink（React）；`openclaude/package.json` 含 `react 19.2.4`；无官方源码可读 | **从 CHANGELOG 还原的功能清单**：全屏/经典渲染器切换、vim 模式（含 CJK 词边界修复）、screen reader 模式（VoiceOver/NVDA）、主题/自定义 theme、可配置 status line 与 terminal title、`Ctrl+O` 转录面板、图片缩略图（iTerm2/kitty/Ghostty）、鼠标横向滚动/悬浮提示/链接点击、对话框 dim 背景、权限提示可点选/按键、Shift+Tab 模式切换、plan mode、`/rewind`（检查点回滚）、`/branch` `/fork` `/resume`、`/compact` `/autocompact`、`/permissions` `/config` `/context` `/cost` `/usage` `/export` `/doctor` `/mcp` `/hooks` `/skills` `/agents` `/goal` `/background` `/btw` 等 | **采用**：功能清单与交互细节（见 §5 对标矩阵）；**不采用**：闭源实现无法复制；Ink/Node 栈不采用 |
| **grok-build**（`2bdd1d6`） | TUI 对标 | `crates/codegen/xai-grok-pager/`（`src/app/{dispatch,effects,agent_view,status_line,snapshots,leader_cluster}`、`src/views/*`、`src/slash/*`、`src/settings`、`src/acp`）；`Cargo.toml` | Rust；`ratatui`（crossterm/unstable-widget-ref）、`crossterm`（event-stream/bracketed-paste）、自研 `xai-ratatui-textarea`/`xai-ratatui-inline` | **结构**：pager 作为独立 crate，`app` 按 dispatch/effects 分模块，`views` 含 dashboard/dock/prompt_widget/suggestion_controller/file_search/list_pane/status_line/modal 列表/extensions/mcps/memory/settings/history_search/goal_detail/context_bar；`slash` 有 registry/matcher/mru/mode_support；`acp` handler 与 `acp` 子命令；`headless`/`minimal` 多种前端模式 | **采用**：app dispatch/effects 分层、Leader 键位（`leader_cluster`）、slash registry/MRU、多前端（TUI/headless）共享领域模型；**不复制**其 textarea/inline 源码（优先社区 crate） |
| **crush**（`815e019`） | TUI 参考 | `references/crush/go.mod`（`charm.land/bubbletea/v2 v2.4.1`、`lipgloss/v2 v2.0.6`） | Go Bubble Tea/Lipgloss | Elm 风格 MVU（Bubble Tea），成熟终端布局/主题/对话框体验 | 不采用（Go 运行时与 Rust 客户端割裂）；仅记录 MVU 与主题参考 |
| **gemini-cli**（`6506765`）、**qwen-code**（`b41dd701`） | TUI 参考 | `packages/cli/package.json`：`ink 6.x/7.x`、`react 19` | Node Ink/React | Ink 组件化 TUI、slash 命令、对话框，验证 React 模型在 TUI 可行 | 不采用（Node 运行时、跨语言协议绑定） |
| **cline**（`9989d14`） | TUI/Desktop 参考 | 根 `package.json`（`@opentui/core`/`@opentui/react 0.4.3`、`@opentui-ui/dialog`）；`apps/examples/desktop-app/package.json`（Tauri 2 + sidecar + `@base-ui/react` + Radix） | TS；OpenTUI/React；桌面 Tauri + sidecar | 桌面端把 sidecar 进程作为 Core 桥接；OpenTUI/React 作为 TS TUI 路径 | 桌面不采用 Tauri（AGENTS 锁 Electron）；TUI 不采用 OpenTUI |
| **deepseek-harness**（`e018ed8b`） | Desktop 参考 | `apps/desktop/package.json`（`electron ^44.11.5`、`react ^19.3.1`、`vite ^6.4.3`、`electron-builder`、`electron-updater`）；`apps/desktop-host`；`apps/cli` | Electron + React + Vite | Electron 主进程管理 bundled runtime 与外部插件；桌面宿主/driver 拆分 | 后续桌面端架构参考（main 管理 Core sidecar、renderer React）；TUI 不采用 |
| **openhands**（`d013c64`） | Desktop 参考 | `electron/package.json`（`agent-canvas`、React 19、Monaco、Tailwind、HeroUI） | Electron + React | Electron 桌面 + Monaco diff/编辑 + Tailwind 生态 | 参考 Electron 桌面；TUI 不采用 |
| **openclaude**（`02223d9`） | Claude Code 行为参考 | `package.json`（React 19）、`src/commands/desktop`、`src/commands/terminalSetup`、`src/utils/tmuxSocket.ts`、`tests/sdk/*` | TS/React（Claude Code 兼容实现） | 桌面入口/终端安装引导；tmux socket 做外部终端复用 | 参考 `terminal/desktop` 引导与 tmux 复用；不复制代码 |
| **pi**（`a6f957f`） | TUI/应用参考 | `apps/p2/package.json`（React 19、`@earendil-works/elanor-react`）、`apps/p2/src/tui`、`plugins/terminals` | TS/React | 自研 React TUI/应用框架；终端插件 | 参考交互组织；不采用栈 |
| **minimax-code**（`83d6ef8`） | TUI 参考 | `packages/tui/`、`packages/agent-tools/src/desktop` | TS TUI | 有独立 TUI 包与桌面工具；未作为首选依据（栈不一致） | 参考功能；不采用栈 |
| **goose**（`bdaead1`） | 终端交互参考 | `crates/goose-cli/Cargo.toml`（`crossterm 0.29`）、`src/session/elicitation/terminal*` | Rust CLI + crossterm | 终端 elicitation（表单/选择）交互与 Windows 分支实现 | 参考 elicitation/提问组件；非完整 TUI 框架 |
| **aider**（`5dc9490`） | CLI 参考 | `requirements.txt`（`rich 14.3.3`） | Python Rich | 文本流式 diff/回复渲染、CLI 交互 | 不采用（非 TUI 框架、Python） |
| **rig**（`96958b7`） | 架构参考 | `plugins/rig-acp`（`agent-client-protocol 3.6`、ACP 路由/会话） | Rust | 提供 ACP 互操作；无 TUI 组件 | 参考 ACP 与端口抽象；不采用 TUI（无） |
| **system-prompts-leaks**（`b805324`） | 提示词参考 | 提示词快照 | 文本 | 无 TUI 实现 | 排除（仅提示词素材） |

## 3. 网络检索记录（2027-01-01）

`web_search` 不可用；使用 `curl.exe` 与 `cargo info` 核对（失败均记录，不臆测）：

| 目的/查询 | URL/命令 | 状态 | 结论/用途 |
|---|---|---|---|
| ratatui 官方文档 | `https://docs.rs/ratatui/latest/ratatui/` | 200 | 确认 API/版本入口；`cargo info` 得 `ratatui 0.30.2` |
| ratatui 官网 | `https://ratatui.rs/` | 000（超时） | 记录失败，改用 docs.rs + references 实证 |
| crossterm 版本 | `cargo info --registry crates-io crossterm` | 成功 | `crossterm 0.29.0` |
| 文本输入候选 | `cargo info ratatui-textarea` / `tui-textarea` | 成功 | `ratatui-textarea 0.9.5`、`tui-textarea 0.7.0`（实施前 `cargo tree` 校验与 ratatui 0.30 兼容） |
| 渲染依赖 | `cargo info ratatui-macros/syntect/pulldown-cmark/insta/arboard/unicode-width/unicode-segmentation` | 成功 | `ratatui-macros 0.7.2`（MIT）、`syntect 5.3.0`（MIT）、`pulldown-cmark 0.13.6`（MIT）、`insta 1.49.0`（Apache-2.0）、`arboard 3.7.0`（MIT/Apache-2.0）、`unicode-width 0.2.3`、`unicode-segmentation 1.14.0` |
| Unicode 东亚宽度标准 | `https://www.unicode.org/reports/tr11/` | 200 | CJK 宽度与 ambiguous width 处理依据（UAX #11） |
| xterm 控制序列 | `https://invisible-island.net/xterm/ctlseqs/ctlseqs.html` | 200 | 备用屏、bracketed paste、鼠标、synchronized update（DEC 2026）等终端协议依据 |
| The Elm Architecture | `https://guide.elm-lang.org/architecture/` | 200 | Model-View-Update / 单向数据流理论依据 |
| Ink 仓库 | `https://github.com/vadimdemedes/ink` | 200 | 确认 Ink 活跃；作为对比项 |
| Tauri 官网 | `https://tauri.app/` | 200 | 桌面端对比项（本轮不采用） |
| Opencode 仓库 | `references/opencode`（`b12e47f1`）本地源码核对 | — | `@opentui/* 0.9.18`、SSE 客户端与 Solid 数据层实证 |
| Electron 官网 / OpenTUI GitHub / Agentscope 等 raw README | 尝试 curl | 000/空 | 记录抓取失败；不用于结论 |
| Agent 框架文档可达性 | `docs.agentscope.io` / `docs.langchain.com` / `ai.pydantic.dev` / `openai.github.io/openai-agents-python` | 均 200 | 确认外部框架文档可达；其客户端形态为 Web Studio/Playground 或示例 CLI，无可复用 Rust TUI 组件 |

## 4. 外部 Agent 框架对比（候选池全部逐项记录）

> 说明：TUI 主题下，外部框架主要对照“客户端形态/事件流/状态管理”，不存在可直接复用的 Rust 终端 UI 组件库。所有候选权重相同：

| 候选 | 核对/检索 | 客户端形态 | 是否提供可复用 TUI 组件 | 结论 |
|---|---|---|---|---|
| rig-core | 本地 `references/rig`（`rig-acp`、`rig-agent`） | SDK + ACP 插件；无 TUI | 否 | 采用其 ACP/端口分层思想；不引入 TUI 依赖 |
| AgentScope | 文档可达（200）；常见形态为 SDK + AgentScope Studio（Web） | Web Studio/SDK | 否 | 排除为 TUI 组件来源 |
| LangGraph | 文档可达（200）；LangGraph Studio 为 Web | Web Studio | 否 | 排除；其状态图/事件流思想对照 reducer |
| AutoGen / Microsoft Agent Framework | 官方文档/仓库（未提供 Rust TUI） | SDK/Web 调试 | 否 | 排除 |
| Semantic Kernel | 官方文档（.NET/Python/Java SDK） | SDK | 否 | 排除 |
| OpenAI Agents SDK | 文档可达（200）；SDK + Tracing UI | SDK/Web 追踪 | 否 | 排除 |
| PydanticAI | 文档可达（200）；SDK + 示例 CLI | CLI/SDK | 否 | 排除（无可复用组件） |
| Mastra | 官方文档；Playground（Web） | Web Playground | 否 | 排除 |
| CrewAI | 官方文档；Crew Studio（Web） | Web Studio | 否 | 排除 |
| LlamaIndex | 官方文档；Web 示例 | SDK/Web | 否 | 排除 |
| Haystack | 官方文档；Pipeline UI | SDK/Web | 否 | 排除 |

结论：TUI 技术选型以 **本地参考 Agent（Codex/OpenCode/Grok/Claude Code 行为）** 为主证据；外部框架不提供可复用的 TUI 运行时。

## 5. TUI 功能对标矩阵（参考 → OpenCreative 映射）

| 功能域 | Codex TUI | OpenCode TUI | Claude Code TUI（CHANGELOG 实证） | Grok pager | OpenCreative 协议现状 | TUI 计划 |
|---|---|---|---|---|---|---|
| 连接/启动 | app-server 内嵌/远程/daemon | server + client（HTTP/SSE） | 本地 CLI 进程 | ACP/本地运行时 | `serve` + `oc-client`（IPC）；无启动器 | C0-2 启动器 + T1 连接/重连；C0-1 类型化客户端 |
| 流式对话 | 文本/reasoning/工具/流式 markdown | 增量重放 + live/reloaded 状态 | 流式；`stream_reset` 类比 | 流式；markdown | `event.delta`（text/reasoning/tool）+ `stream_reset` + `event.desync` | T1 事件 reducer + 草稿复位 + desync 快照 |
| 对话历史/回放 | resume_picker/transcript_view/pager_overlay | session list/timeline/gallery | `/resume` `/rewind` `/branch` | dashboard/history_search | `session.list/get/fork`、`checkpoint.*`、`event.list` | T1 会话列表/切换、T2 `/rewind` 检查点、`/fork` |
| 输入框 | textarea/vim/mentions/命令弹窗/粘贴/草稿 | prompt autocomplete/stash/attachments | vim 模式、粘贴图片、历史 | prompt_widget/suggestion_controller | 无 UI；`prompt_input` 在服务端解析 `@`/`$`/`/` | T1 多行输入/历史/粘贴/`@`/`$`/`/` 补全；T2 vim/草稿栈 |
| Slash 命令 | 70+（`/model` `/permissions` `/plan` `/goal` `/compact` `/new` `/resume` `/fork` `/diff` `/status` `/theme`…） | 命令面板 + dialogs | 100+（`/permissions` `/context` `/cost` `/usage` `/rewind` `/export` `/doctor`…） | slash registry/MRU | 部分对应 RPC；缺 `session.update`、`workspace.search_files` 等 | T1 核心 `/model` `/mode` `/agent` `/new` `/session` `/compact` `/permissions` `/status` `/help` `/quit`；C0-5 补 `session.update` |
| 审批/权限 | approval_overlay、MCP elicitation、permission profiles | permission.tsx + dialog | 可点击/按键、sandbox/auto/plan modes、`/permissions` | elicitation/modal | `approval.list/respond`、`permission.explain`、`config` | T1 审批弹窗（Allow/Allow Session/Deny + 理由）、模式切换；T2 规则页 |
| 用户提问 | request_user_input/async_questions | form.tsx/permission | 问答组件、Esc 取消 | elicitation_view | `question.list/respond` + 事件 | T1 表单（单选/多选/自定义答案/补充） |
| 待办/任务/目标 | todo/plan、goal display、agents overview | todo/plan/goal/jobs/subagents tabs | `/goal`、todo、`/agents` | goal_detail/agent_status | `todo.list`、`task.list`、`goal.*`、`team.*`、`cron.*`、`background.*` | T2 侧栏/面板（Todo/Task/Goal/Cron/Background/Subagents） |
| 模型/模式 | `/model`、`/permissions`、presets | dialog-model/dialog-agent/dialog-variant | `/model`、Shift+Tab 模式、`/effort` | models/dashboard | `model.list`、`mode.list`、`agent.list`；缺 `session.update` 切 mode/agent；模型可用 `config.set` session 作用域 | C0-5 `session.update`；T1 模型/模式选择器 |
| 终端 | `/ps` `/stop`、内联命令输出 | shell tab、dialog-shell-output、session-terminals | `!` shell 模式、后台命令 | pty_wrap、最小/headless | `terminal.*` + `background.*` | T3 终端面板（游标增量读取）；T1 后台任务查看 |
| 文件/上下文 | mentions_v2、file_search、IDE context | prompt autocomplete、local-attachment、dialog-workspace-file-changes | `@` 文件、`/add-dir`、图片粘贴 | file_search/context_bar | 无客户端文件搜索 RPC；服务端 `@` 解析 | C0-5 `workspace.search_files`；T1 `@` 补全与附件 |
| Diff | diff_render/`/diff` | diff-viewer | `/diff`、检查点文件恢复 | block_viewer | 无客户端 diff RPC | T2 工具参数/结果 diff 展示；T3 `/diff`（`workspace.git_diff` 或终端） |
| 设置/主题/键位 | config_panel、theme_picker、`/keymap` `/statusline` `/title` `/vim` | dialog-config/theme-list/keybind schema | `/config` `/theme` `/statusline` `/vim` `/keymap` | settings_modal | `config.*` 已具备；UI 偏好本地配置待定义 | T3 设置页（config 中心 + 本地 TUI 偏好）；T2 主题 + 键位覆盖 |
| 通知/状态 | 终端标题/进度/桌面通知/statusline | attention/sounds/notifications/status | terminal title、桌面通知、statusline | status_line/notifications | 无；TUI 可本地实现 | T2 状态栏（模型/模式/分支/context%/cost）；T3 终端标题与通知 |
| 可访问性 | screen_reader 模块 | — | screen reader 模式（VoiceOver/NVDA） | — | — | T3 高对比/减少动画/屏幕阅读器友好输出 |
| 多客户端/控制权 | app-server 多会话/远程 | client-service contender | 终端/桌面并发提示 | — | `session.controller.claim/release/transfer`（无 TTL，崩溃遗留需显式 transfer 接管） | C0 控制器封装：claim、冲突时提示并提供“接管（transfer）”与释放；T1 接入 |
| 测试 | `TestBackend` + `insta` 快照数百、行为测试 | Bun 测试 + SSE fixture + simulation | 闭源 | snapshots/测试模块 | 服务端有大量契约测试；客户端无 | TUI：reducer 单测 + `TestBackend`/`insta` 快照 + fake client + PTY 冒烟 |

## 6. 理论、标准与工程依据

1. **The Elm Architecture（Model-View-Update）**：`UiState`（Model）+ 纯函数 `reduce(state, UiEvent)` + 立即模式渲染（View）；所有异步结果/终端输入/客户端事件统一进入单一事件队列（参考 Codex `AppEvent`、Crush Bubble Tea）。适用：单线程 UI 所有者 + 异步 worker 通过 channel 回传；不适用：在多线程 UI 中共享可变状态（本方案禁止）。
2. **Unicode UAX #11 East Asian Width & UAX #29（文本分段）**：终端字符宽度计算必须显式处理 CJK 全角、Emoji ZWJ、组合字符与 ambiguous width；映射 `unicode-width` + `unicode-segmentation` + `unicode-linebreak` + `unicode-bidi`，并写入快照测试（中英混排/长中文/Emoji）。
3. **xterm 控制序列（invisible-island ctlseqs）**：备用屏（1049）、bracketed paste（2004）、焦点事件（1004）、鼠标（1000/1006）、synchronized update（2026）等；映射 crossterm 启用策略与 `SynchronizedUpdate` 包裹每帧绘制，避免闪烁。
4. **Nielsen 响应时间三界限（1993：0.1s/1s/10s）**：按键即时反馈、流式合并每帧 ≤33ms、长任务显示进度/可取消；映射帧率限制与 `FrameRequester`。
5. **事件溯源 + 投影重同步（Fowler 2005 Event Sourcing；CQRS）**：持久事件按 `seq` 投影为 UI 状态，瞬时 delta 仅用于当前尝试渲染；`event.desync`/`requires_snapshot` 时丢弃本地流式草稿并重建快照；映射 C0 事件客户端与 TUI reducer。

## 7. 候选组件成熟度矩阵

| 组件 | 版本 | 许可证 | 证据/采用 | 结论 |
|---|---|---|---|---|
| ratatui | `0.30.2` | MIT | Codex/Grok 采用；docs.rs 可达；`cargo info` 核对 | **采用**（核心 TUI 框架） |
| crossterm | `0.29.0` | MIT | Codex 采用（`event-stream`/`bracketed-paste`/`base-layout-key`）；`cargo info` 核对 | **采用**（终端后端/事件/能力） |
| ratatui-macros | `0.7.2` | MIT | Codex 采用 | 采用（减少布局样板） |
| ratatui-textarea / tui-textarea | `0.9.5` / `0.7.0` | MIT | 社区维护；待校验与 ratatui 0.30 依赖兼容 | 候选（先校验；不兼容则用 Codex 式轻量自研 textarea 模块，封装为独立组件） |
| syntect + two-face | `5.3.0` / `0.5` | MIT | Codex 采用（`two-face` 提供主题） | **采用**（代码高亮，T2） |
| pulldown-cmark | `0.13.6` | MIT | Codex 采用（`html` feature 用于渲染/剥离） | **采用**（Markdown 解析；自研 ratatui 渲染层） |
| unicode-width / segmentation / linebreak / bidi | `0.2.3` / `1.14.0` / 工作区版本 | MIT/Apache-2.0 | Codex 采用 | **采用**（CJK/Emoji/断行） |
| insta | `1.49.0` | Apache-2.0 | Codex TUI 使用快照测试 | **采用（dev）**（组件快照） |
| pretty_assertions / tempfile | 工作区/社区 | MIT/Apache-2.0 | Codex 采用 | 采用（dev） |
| arboard | `3.7.0` | MIT/Apache-2.0 | 跨平台剪贴板（读图/写文本）；Codex 采用平台分包 | 候选（T2 剪贴板图片；先文本粘贴，图片按平台验证） |
| ignore + globset | 已在 `oc-core` 依赖 | MIT | Core 搜索复用 | C0 `workspace.search_files` 复用（TUI 不直接扫描文件系统） |
| OpenTUI / Ink / Bubble Tea | `0.9.18` / `6.x` / `v2.4.1` | MIT | OpenCode / Gemini-Qwen / Crush | 不采用（运行时与协议类型割裂） |

## 8. 自我否定批评（Anti-pattern 审视）

1. **“直接照搬 Codex TUI 的 70+ slash 命令与 70+ 子模块会过度设计”**：Codex TUI 是长期产品沉淀，包含云账号、语音、Pets、Remote Control、云任务等 OpenCreative 暂无的能力。修订：MVP 仅实现与 OpenCreative 协议对齐的子集（§5 的 T1/T2/T3），命令用 registry 注册表按能力动态展示，未实现的命令不出现在补全里。
2. **“Rust ratatui 开发效率不如 Ink/OpenTUI”**：Rust 样板多、缺少 React 组件生态。修复：采用 ratatui 声明式布局 + `ratatui-macros` + 组件模块化 + `TestBackend`/`insta` 快照降低回归成本；与 Core/协议共享 Rust 类型、单二进制分发（无需 Node），长期维护成本更低；团队为 Rust 技术栈（AGENTS 已锁定）。
3. **“全屏 alt-screen 丢失终端回滚历史，且与 Codex 的内联历史策略不一致”**：Codex 有 `custom_terminal`/`insert_history`/`alternate_screen` 两套渲染；OpenCode/Claude Code 采用全屏/经典切换。修订：MVP 默认 alt-screen 全屏 + 转录 overlay（`Ctrl+O`）保证稳定；T2 提供 raw/scrollback 模式或复制友好模式；不在 MVP 实现内联历史插入（复杂度高、跨终端差异大）。
4. **“协议缺口会让 TUI 变成半成品”**：当前缺 `session.update`（会话改名/切换 mode/agent）、`workspace.search_files`（`@` 补全）、`workspace.git_diff`（`/diff`）、图片粘贴链路、控制器租约无 TTL（崩溃遗留）。若直接写 UI，会把绕行逻辑写进 TUI 层导致坏架构。修订：C0 先补 `session.update` + `workspace.search_files` + 能力常量 + `oc-client` 类型化/重连/启动器/控制器接管；`workspace.git_diff` 与图片粘贴列入 T2/T3 并在设计文档登记。
5. **“事件 reducer 做在 TUI 里会与未来 Desktop 重复”**：若 reducer 写在 `apps/tui`，桌面端会重写一套流式合并逻辑。修订：把“事件→消息模型”的纯数据规则下沉到 `oc-client`（或独立 `oc-client::reducer` 模块），TUI/未来 Desktop 共用；TUI 只持有渲染状态。
6. **“控制器租约无 TTL 会把用户锁死”**：`session.controller.claim` 无过期，客户端崩溃后另一客户端无法 claim；现有 `session.controller.transfer` 可携带当前 controller 的 `client_id/lease_epoch` 强制转移。修订：C0 控制器封装检测冲突后由 UI 明确提示“另一客户端持有控制权”，提供“接管（调用 transfer）”与“只读查看”两个选项，避免静默抢占或用户卡死；不新增服务端表结构。
7. **“中文字符/Emoji 在终端宽度不同（Windows Terminal/VS Code/xterm）会错位”**：必须用 `unicode-width` 的 CJK 宽度并处理 ambiguous width；修订：统一宽度工具函数 + 快照用例覆盖中英混排/Emoji/长行截断；保留 `unicode-bidi` 以防 RTL 注入。
8. **“测试依赖真实 Core 会不稳定”**：修订：TUI 层使用 fake `ClientEvent` 流做 reducer/快照测试；`oc-client` 用真实 Core（mock provider / 内存库）做契约测试；PTY 冒烟单独标记，不依赖外网或真实模型。
9. **“引入过多依赖”**：MVP 仅引入 ratatui/crossterm/ratatui-macros/unicode-*/pulldown-cmark；syntect/two-face/insta/arboard 分期引入；所有新依赖必须写入 workspace 依赖统一版本并写调研记录。

## 9. 方案选项（记录）

| 方案 | 描述 | 结论 |
|---|---|---|
| A（推荐，已选） | Rust `ratatui 0.30.2` + `crossterm 0.29.0`；先 C0（`oc-client` 类型化/重连/启动器/控制器/`session.update`/`workspace.search_files`），再 T1/T2/T3；事件 reducer 下沉共享 | 采用（用户 `2A`） |
| B | TS OpenTUI/Solid（OpenCode 路线） | 需 Node/Bun 运行时与跨语言类型，与 Rust Core/单二进制目标冲突；不采用 |
| C | TS Ink/React（Gemini/Qwen 路线） | 同上；组件生态偏 Web 思维、终端能力有限；不采用 |
| D | Go Bubble Tea（Crush 路线） | 双后端运行时，无法复用 `oc-protocol`/`oc-client`；不采用 |

## 10. 实施边界与验收（摘要，详见 48 号设计）

- **C0（客户端 SDK 前置）**：`oc-client` 类型化 facade + 自动重连/游标续订/desync + 控制器 claim/transfer + Core 启动器（随机 Token/就绪探测/退出回收）；`oc-protocol` 增补 `session.update`、`workspace.search_files`、能力常量；服务端 handlers 与测试；共享事件 reducer 数据模型（`oc-client::projection` 或 `oc-protocol` 纯类型？按依赖方向放 `oc-client` 或 `oc-protocol`——最终落位见 48 号设计）。
- **T1**：TUI 壳（连接/会话/流式对话/工具卡片/审批/提问/取消/模型与模式切换/`@` 补全/`/` 命令/状态栏）。
- **T2**：Inbox 队列与 steer、检查点 rewind、会话 fork、Todo/Task/Goal/Cron/Background/Subagents 面板、Markdown+syntect、主题、键位覆盖、历史搜索、diff 展示。
- **T3**：终端面板（`terminal.*`）、设置页、通知/终端标题、屏幕阅读器/无障碍、图片粘贴与缩略图（按终端能力降级）。
- 每个阶段独立 commit；每阶段跑 `cargo xtask check` + TUI 快照/契约/PTY 冒烟测试。
