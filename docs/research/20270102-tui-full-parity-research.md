# TUI 全量对标研究：Claude Code / OpenCode / Codex 的 TUI 功能与 OpenCreative 差距

- 日期：2027-01-02
- 范围：TUI 客户端全量功能（命令、输入、消息/Markdown、diff、终端、工具、todo、任务、子 agent、team、MCP、skill、goal、model/provider、生命周期、resume、fork、布局、配色与状态渲染）以及对 Core/协议/客户端的分层影响。
- 关联设计：`docs/design/48-TUI客户端架构与实施计划.md`
- 关联 ADR：ADR-0056（C0）、ADR-0057（T2/T3）、ADR-0058（T4 与模态结构）
- 前置研究：`docs/research/20270101-tui-deep-research.md`、`docs/research/20270102-tui-t4-parity-research.md`

> 选项确认说明：`AGENTS.md` §9.8 要求方案对比后确认；本轮用户以 `/goal` 明确要求“全面 research … 落地实现，追平每一个细节功能”，并授权“全部按推荐方案执行，中途不再询问”。本文件按该授权采用方案 A（全栈分批实施），并将每批单元拆为独立提交，记录确认依据以备复核。

## 1. 问题与约束

1. 以 Codex（`references/codex`）、OpenCode（`references/opencode`）、Claude Code（`references/claude-code` 的 CHANGELOG/文档）为主对标，补齐 TUI 的**命令面、输入体验、消息渲染、diff、终端、任务/团队面板、MCP/skill/hooks、会话生命周期、布局配色与可访问性**差距。
2. 差距不能只补 UI：需要判断是否为 **协议/Core/客户端 SDK** 缺口（如工作区 diff、会话统计、上下文用量），避免在 TUI 里伪造或绕过 Core。
3. 约束：TUI 只依赖 `oc-protocol` 与 `oc-client`；不新增“假功能”；不引入未经验证的新框架；文件/函数/注释/常量/i18n 规则全部遵守 `AGENTS.md`；协议仅做破坏性推进，`PROTOCOL_VERSION` 固定 `0.1.0`。
4. 所有清单项必须能在真实 Core 上工作，或明确记录“暂不做 + 原因 + 前置条件”。

## 2. 本地参考项目全量扫描（references/，2027-01-02）

| 项目（提交） | 相关性 | 证据路径 | 本轮提取要点 | 采用 / 不采用 |
|---|---|---|---|---|
| **codex** `c38deaa` | TUI 主对标 | `codex-rs/tui/src/slash_command.rs`、`get_git_diff.rs`、`workspace_command.rs`、`statusline_provider/`、`bottom_pane/`、`app/`、`tui/Cargo.toml` | 70+ slash 命令清单（`/status` `/diff` `/usage` `/plan` `/init` `/review` `/ps` `/stop` `/undo` 无、`/fork` `/resume` `/export` `/raw` `/theme` `/statusline` `/keymap` `/vim` `/mcp` `/skills` `/hooks` `/agents` `/goal`）；`/diff` 用 `git diff --no-textconv --no-ext-diff --submodule=short --ignore-submodules=dirty`、禁用 hooks/ext-diff、禁网；`/status` 展示模型/目录/权限/上下文剩余/用量；`/plan` 切换协作模式 | 采用命令集与 `/diff` 安全参数、状态字段；不照搬云账号/语音/Pets/Remote Control |
| **opencode** `b12e47f1` | TUI 主对标 | `packages/tui/src/app.tsx`、`component/dialog-*.tsx`（session-list/status/usage/stash/model/agent/shell-output/workspace-file-changes/themes/skill/mcp）、`keybind.ts`、`packages/tui/src/component/session-tabs*.tsx` | slash 命令：`sessions/resume/continue`、`new`、`models`、`agents`、`variants`、`themes`、`status`、`usage`、`stats`、`help`、`fork`、`undo`、`redo`、`timeline`、`diff`、`editor`、`worktrees`、`skills`、`mcps`、`find`、`rename`、`compact`、`export`、`cd`、`clear`；draft stash（`dialog-stash`）；会话标签页；多 tab 终端 | 采用命令面（`/usage`、`/undo` 思路、`/timeline` 思路、`/editor` 后续）与对话框分层；不采用 OpenTUI/Solid/Bun 运行时 |
| **claude-code** `ff48a07` | UX/命令对标 | `CHANGELOG.md`（2.1.x 全量条目） | `/status` `/context` `/cost` `/usage` `/doctor` `/init` `/review` `/plan` `/rewind` `/branch` `/fork` `/export` `/diff`（多仓库 tab）/`/stats` `/mcp` `/hooks` `/agents` `/skills` `/permissions` `/model` `/statusline` `/theme` `/vim` `/keymap` `/config` `/compact` `/resume`；全屏/经典切换、对话 dim 背景、屏幕阅读器对 `/diff`、MCP 表单、tab 的播报、图片缩略图、鼠标横向滚动、链接点击 | 采用命令面与无障碍/对话框 dim 思路；闭源实现不复制；图片缩略图依赖终端能力，暂不做 |
| **grok-build** `2bdd1d6` | TUI 结构对标 | `crates/codegen/xai-grok-pager/src/{app/{dispatch,effects,status_line},views/*,slash/*}` | slash registry/MRU、`views` 里 goal_detail/context_bar/history_search/memory/settings、minimal/headless 多前端 | 采用 registry/MRU 思路（命令补全排序已用模糊匹配近似）；不复制自研 textarea |
| **crush** `815e019` | TUI 参考 | `go.mod`（bubbletea v2/lipgloss v2） | Elm/MVU、主题与对话框体验 | 不采用（Go 运行时） |
| **gemini-cli** `6506765` / **qwen-code** `b41dd701` | TUI 参考 | `packages/cli`（Ink/React） | React 组件化 TUI、slash 命令与对话框 | 不采用（Node 运行时） |
| **cline** `9989d14` | 桌面/TUI 参考 | `package.json`（OpenTUI/React）、`apps/examples/desktop-app` | OpenTUI/React；Tauri sidecar | 不采用 |
| **deepseek-harness** `e018ed8b` | 桌面参考 | `apps/desktop`（Electron/React/Vite） | Electron 宿主管理 bundled runtime | 仅桌面参考 |
| **openhands** `d013c64` | 桌面参考 | `electron/package.json` | Electron + Monaco diff | 仅桌面参考 |
| **openclaude** `02223d9` | Claude Code 行为参考 | `package.json`、`src/commands/terminalSetup.ts`、`src/utils/tmuxSocket.ts` | 终端安装引导、tmux 复用；slash 命令面与 Claude Code 对齐 | 参考行为，不复制代码 |
| **pi** `a6f957f` | TUI/应用参考 | `apps/p2/src/tui`、`plugins/terminals` | React TUI、终端插件 | 不采用栈 |
| **minimax-code** `83d6ef8` | TUI 参考 | `packages/tui` | 独立 TUI 包、desktop 工具入口 | 不采用栈 |
| **goose** `bdaead1` | 终端 elicit 参考 | `crates/goose-cli/src/session/elicitation/terminal*` | 终端表单/选择交互与 Windows 分支 | 参考 elicit 交互 |
| **aider** `5dc9490` | CLI 参考 | `requirements.txt`（rich 14.3.3） | 流式 diff/回复渲染 | 不采用（非 TUI 框架） |
| **rig** `96958b7` | 架构参考 | `plugins/rig-acp`（`agent-client-protocol 3.6`） | ACP 互操作、端口抽象；无 TUI | 不采用 TUI（无） |
| **system-prompts-leaks** `b805324` | 提示词素材 | 提示词快照 | `/init`、`/review` 类提示词的写作参照 | 仅素材参考，不复制 |

## 3. 网络检索记录（2027-01-02）

| 检索词 / 目的 | 来源 URL | 日期/版本 | 关键结论 | 用于 |
|---|---|---|---|---|
| Claude Code CLI slash commands reference | `https://code.claude.com/docs/en/cli-reference` | 2027-01-02 抓取 | 官方命令面：`/plan`、`/rewind`、`/resume`、`/fork`、`/diff`、`/export`、`/compact`、`/permissions`、`/model`、`/statusline`、`/agents`、`/mcp`、`/hooks`、`/context` 等 | §6 命令差距矩阵 |
| Codex CLI slash commands | `https://developers.openai.com/codex/cli/slash-commands/` | 2027-01-02 抓取 | `/diff`、`/status`、`/usage`、`/plan`、`/review`、`/init`、`/ps`、`/stop`、`/fork`、`/resume`、`/export`、`/statusline`、`/theme`、`/keymap`、`/vim`、`/mcp`、`/skills`、`/hooks`、`/agents`、`/goal` | §6 命令差距矩阵 |
| OpenCode TUI 命令与对话框 | `https://github.com/anomalyco/opencode`（本地 `packages/tui` 核对） | `b12e47f1` | `sessions/models/agents/variants/themes/status/usage/stats/fork/undo/redo/timeline/diff/editor/worktrees/skills/mcps/find/rename/export` 等 | §6 命令与对话框 |
| Codex TUI 仓库结构（ratatui 版本、slash、statusline） | `https://github.com/openai/codex` + 本地 `references/codex` | `c38deaa` | 确认 `ratatui 0.30.2`、`crossterm 0.29`、`/diff` 使用 `git diff --no-textconv --no-ext-diff --no-color` 与禁网环境变量、untracked 用 `ls-files --others --exclude-standard` | `/diff` 协议与实现 |
| rig-core 仓库 | `https://github.com/0xPlaygrounds/rig` | 2027-01-02 | Rust Agent 框架；提供 provider/agent 抽象与 ACP 插件，无 TUI 组件 | 外部框架对比 |
| AgentScope 文档 | `https://doc.agentscope.io/` | 2027-01-02 | AgentScope 提供 console/TUI（Textual）与 Studio 能力；Python 栈，无 Rust 可复用组件 | 外部框架对比 |
| MCP 规范 | `https://modelcontextprotocol.io/specification` | 2027-01-02 | elicitation 为服务端→客户端请求，客户端需响应 accept/decline/cancel | MCP 面板对齐 |
| Unicode UAX #11 / #29 | `https://www.unicode.org/reports/tr11/`、`https://www.unicode.org/reports/tr29/` | — | 终端显示宽度与字素分段依据（CJK/Emoji） | 布局与截断（既有实现已遵循） |
| xterm 控制序列 | `https://invisible-island.net/xterm/ctlseqs/ctlseqs.html` | — | OSC 0/52/777、DEC 2026 同步更新、鼠标事件 | 终端集成（既有实现已遵循） |
| The Elm Architecture | `https://guide.elm-lang.org/architecture/` | — | Model-View-Update 单向数据流 | 主循环架构（既有实现已遵循） |

> 说明：检索于 2027-01-02 完成；版本与提交以本地 `references/` 核对结果为准。未对闭源 Claude Code 做源码级推断，只使用其公开 CHANGELOG 与官方文档。

## 4. 外部 Agent 框架对比（全部候选，权重相同）

| 候选 | 客户端/TUI 形态 | 是否有可复用 Rust TUI 组件 | 本轮结论 |
|---|---|---|---|
| rig-core（本地 `references/rig`） | SDK + ACP 插件 | 否 | 端口/ACP 分层继续作为协议边界参照 |
| AgentScope | SDK + Studio（Web）+ console/TUI（Textual，Python） | 否（Python 栈） | 参考其 TUI 的 Markdown/工具折叠/HITL 交互组织；不引入依赖 |
| LangGraph | SDK + Studio（Web） | 否 | 排除为 TUI 组件来源；状态图思想已用于 reducer |
| AutoGen / Microsoft Agent Framework | SDK / Web 调试 | 否 | 排除 |
| Semantic Kernel | SDK（.NET/Python/Java） | 否 | 排除 |
| OpenAI Agents SDK | SDK + Tracing UI | 否 | 排除 |
| PydanticAI | SDK + 示例 CLI | 否 | 排除（CLI 非全屏 TUI） |
| Mastra | SDK + Playground（Web） | 否 | 排除 |
| CrewAI | SDK + Crew Studio（Web） | 否 | 排除 |
| LlamaIndex | SDK / Web 示例 | 否 | 排除 |
| Haystack | SDK / Pipeline UI（Web） | 否 | 排除 |

结论：本轮 TUI 仍以本地参考 Agent（Codex/OpenCode/Claude Code 文档 + Grok）为主要证据；外部框架不提供可直接复用的 Rust TUI 组件，但其交互组织（折叠工具调用、HITL 确认、Markdown 渲染）作为设计参照。

## 5. 理论、标准与工程依据

1. **The Elm Architecture（Model-View-Update）**：`AppState`（Model）+ `update(state, AppEvent)`（Update）+ `ui::draw`（View）；所有异步结果经 `AppEvent` 进入单线程状态所有者。映射：现有 `apps/tui/src/app/{update,event,mod}.rs` 与新增能力必须走 `Effect → AppEvent → update`，不得在渲染层直接 I/O。
2. **Unicode UAX #11（East Asian Width）与 UAX #29（字素分段）**：宽度计算与截断使用 `unicode-width`/`unicode-segmentation`，CJK/Emoji 不失真。映射：`ui/text.rs`、composer、状态栏裁剪；新增 diff/健康/用量浮层同样使用 `truncate` 与 `wrap_text`。
3. **xterm ctlseqs**：OSC 0/52/777、DEC 2026 同步更新、鼠标事件作为终端能力依据；新增输出（diff 着色、对话框）不得假设所有终端支持 24-bit 色，沿用 `Palette` 语义色。
4. **Nielsen 响应时间三界限（0.1s/1s/10s）**：命令即时反馈、流式按帧合并、长任务显示状态并支持 Esc 取消；新增 `/diff`、`/usage`、`/doctor` 全部异步加载并显示等待/错误提示，不阻塞主循环。
5. **Event Sourcing / CQRS（Fowler）**：UI 状态由持久事件投影（`SessionProjection`）+ 瞬时 delta 得到；`/diff`、`/usage`、`/doctor` 是只读查询，不写会话日志，不改变事件溯源不变量。
6. **Git 安全调用基线（Codex `get_git_diff.rs` 工程实践）**：`git diff --no-color --no-ext-diff --no-textconv --submodule=short --ignore-submodules=dirty`，禁交互环境变量，显式超时与输出上限；不执行任意 diff driver（防外泄/代码执行）。

## 6. 当前实现盘点与差距矩阵

### 6.1 命令面

现状（`apps/tui/src/app/commands.rs` 等）：`help new sessions model mode agent permissions compact status theme lang clear quit inbox rewind checkpoint fork resume search copy todo tasks goal bg cron subagents rules settings terminal attach vim statusline backtrack rename export diff(仅提示未实现) prompts skills memory triggers mcp tools`。

| 能力 | Codex | OpenCode | Claude Code | 当前 | 差距 / 本轮决策 |
|---|---|---|---|---|---|
| `/diff` | 有（git diff + untracked） | 有（dialog diff） | 有（多仓库 tab） | 仅提示未实现 | **P0 实现**：新增 `workspace.git_diff` RPC + TUI 查看器 |
| `/doctor` | 无（`/debug` 类） | 有 `/debug` | 有 `/doctor` | 无 | **P0 实现**：复用 `runtime.health` 输出诊断浮层 |
| `/usage` / `/cost` | `/usage`（token 活动） | `/usage`、`/stats` | `/usage`、`/cost` | 仅状态栏摘要 | **P0 实现**：复用 `runtime.cost` 输出会话/全局账单与模型明细 |
| `/context` | `/status` 含上下文剩余 | `/status` | `/context` | 无 | **P0 实现**：`session.summary` + `harness.context_window_tokens` 配置展示上下文占用/统计 |
| `/plan` | `/plan` 切换协作模式 | —（agent 切换） | `/plan` / Shift+Tab | 需 `/permissions` 循环 | **P0 实现**：直接切到 `plan` 权限模式（`/plan off` 恢复 default） |
| `/init` | 有（生成 AGENTS.md） | — | 有（生成 CLAUDE.md） | 无 | **P0 实现**：提交内置初始化指令 turn，由 Agent 写 `AGENTS.md` |
| `/review` | 有 | — | 有 | 无 | **P0 实现**：提交内置审查指令 turn（可带补充指令） |
| `/hooks` | 有 | — | 有 | 无 | **P1**：现有 `hooks.*` 配置定义可读；本轮记录，后续做只读面板 |
| `/undo` / `/redo` | 无 | 有 | `/rewind` | `/rewind` 检查点 | `/rewind` 已覆盖回退语义；`/undo` 别名与 `/redo` 不做（协议无重做） |
| `/timeline` | — | 有 | — | 无 | **P1**：现有转录 pager + `/search` 近似；时间线跳转浮层后续做 |
| `/ps` `/stop` | 有（后台终端） | — | — | `/terminal`、`/bg` | 已由终端面板与后台面板覆盖；不做别名伪实现 |
| `/cd` `/add-dir` | `/cd`、`/pwd` | `/cd` | `/add-dir` | 会话 cwd 固定 | 需 `session.update` 扩 cwd/项目；本轮不做，记录为协议前置 |
| `/delete` `/archive` | 有 | 有（session list） | — | 无 | 需 `session.delete` 协议与仓储；本轮不做，记录 |
| `/editor` | `$EDITOR` | 有 | 有 | 无 | **P1**：需挂起 raw mode + 外部进程管理；后续做 |
| `/stash`（草稿暂存） | — | 有 | — | 无 | **P1**：本地草稿栈后续做 |
| `/share` | — | 有 | — | 本地优先无服务端 | 不做（无共享后端） |

### 6.2 输入与编辑器

- 已有：多行输入、历史、bracketed paste、撤销栈、kill-ring/yank、词级移动、行首尾、vim 模式、命令/文件/技能补全模糊排序、附件 `@`/`$`/`/` 解析（服务端）、草稿复位。
- 差距：Codex 的上下文键位（composer/approval/picker 各自 keymap）与 `Ctrl+R` 历史搜索；OpenCode 的草稿 stash 与编辑器打开；Claude Code 的粘贴图片缩略图。本轮仅实现与协议能力匹配的项，其余记录。

### 6.3 消息 / Markdown / 输出渲染

- 已有：Markdown（pulldown-cmark 0.13，标题/列表/表格/链接/任务列表/围栏代码）、`syntect` 语法高亮 + LRU、diff 语义着色、流式草稿、`stream_reset`、工具卡片（状态/参数/结果）、reasoning 透传（事件支持）。
- 差距：Codex 的行内引用/折叠、OpenCode 的 patch-diff 组件、Claude Code 的图片缩略图与全屏 dim。本轮：在 `/diff` 查看器复用 diff 着色与滚动；dim 效果在 `ui/modal/popup.rs` 统一考虑（可选，需评估快照）。

### 6.4 diff 与工作区

- 已有：工具结果 unified diff 着色；无独立 `/diff`。
- **本轮补齐**：`workspace.git_diff` RPC（只读，禁用外部 diff driver、禁交互、可超时、输出上限、返回 untracked 列表）+ `/diff [path]` 查看器（滚动/分页/空态/非 git 仓库提示）。

### 6.5 终端 / 后台 / 工具

- 已有：`/terminal`（多 tab、输入转发、resize、kill/remove、`vt100` 屏幕）、`/bg` 面板（查看输出/终止）、`/tools` 权限解释、审批四档 + 解释、Inbox 队列（编辑/steer/立即发送/重排/恢复）。
- 差距：Codex `/ps` 后台终端列表与 `/stop` 全部停止、OpenCode 的 shell-output 对话框。TUI 已有终端面板，后续可加“全部终止”；本轮不做。

### 6.6 todo / 任务 / 子 agent / team / goal / cron

- 已有：`/todo` `/tasks` `/goal` `/bg` `/cron` `/subagents` 面板；Goal 文本/pause/resume/clear；子 agent 会话列表与打开；任务板删除；Cron 暂停/恢复/立即/删除。
- 差距：Codex `/agents` 统一命令中心与查看子 agent 活动；OpenCode 的 jobs/subagents tab；Team 模式无 TUI 面板（协议 RPC 无 `team.*` 暴露，`team_list` 是模型工具而非 RPC）。本轮记录：Team 面板需新增协议方法，列入后续。

### 6.7 MCP / skill / memory / prompts / triggers / hooks

- 已有：`/mcp`（elicitation 接受/拒绝/取消）、`/skills`（正文/资源）、`/memory`（列表/删除）、`/prompts`（模板/预览）、`/triggers`（列表/删除）、`/rules`。
- 差距：Codex `/mcp` 服务器管理、`/hooks` 查看；Claude Code 的 `/hooks`、`/mcp` 管理。本轮：记录；`/hooks` 只读面板下一批。

### 6.8 模型 / provider / 模式

- 已有：`/model` 选择器（会话级 `config.set`）、`/mode`、`/agent`、`/permissions`、状态栏模型/模式/Agent；`model.list` 支持刷新。
- 差距：Codex `/model` 含 reasoning effort/preset、OpenCode `/variants`；本协议 `ModelDescriptorDto` 无推理强度字段 → 记录为协议前置，不伪造。

### 6.9 会话生命周期（resume / fork / rewind / backtrack / compact / export / copy）

- 已有：`/resume`、`/sessions`（过滤/标记当前/子代理/分叉）、`/fork`、`/rewind` 检查点、`/backtrack` 消息级分叉、`/compact`、`/export [path]`、`/copy`、`/copy all`、`/copy code`、`/rename`、`/checkpoint`、`/inbox`。
- 差距：Claude Code `/status` 的上下文/用量信息、`/diff`；`/undo` 语义已由 `/rewind` 覆盖。

### 6.10 布局 / 主题 / 配色 / 可访问性

- 已有：侧栏可折叠、5 行主布局（转录/提示/输入/footer/状态栏）、可配置状态栏 21 项、dark/light/high-contrast 主题、`screen_reader` 线性模式、减少动画、OSC 标题/通知/剪贴板、中英双语。
- 差距：Claude Code 的对话框 dim 背景、图片缩略图；Codex 的 `custom_terminal`/内联历史（终端兼容成本高，不采用）。本轮新增浮层沿用 `popup.rs` 原语与 `Palette` 语义色，保证三套主题一致。

### 6.11 协议 / Core / Client 的隐藏缺口

| 缺口 | 影响 | 本轮 |
|---|---|---|
| 无工作区 git diff 查询 | `/diff` 无法实现 | **新增 `workspace.git_diff`** |
| 无上下文 token 实时用量 | `/context` 只能显示摘要与配置窗口 | `/context` 显示 `session.summary` + 配置窗口；精确 token 用量需事件 usage 字段，记录 |
| 无 `session.delete`/`session.archive` | `/delete` `/archive` 无法实现 | 记录，后续协议 |
| 无 `session.update` 改 cwd / worktree 管理 RPC | `/cd`、`/worktree` 无法实现 | 记录，后续协议 |
| 无 `team.*` / `hooks.*` RPC | Team/Hooks 面板无法实现 | 记录，后续协议 |
| 无推理强度/变体字段 | `/model` 无法选 reasoning effort | 记录，后续协议 |

## 7. 自我否定批评

1. **“直接堆命令就会像 Codex 一样完整”**：否。命令只是入口，真正差距在数据来源（diff/context/usage）与一致性。修复：先补协议/客户端数据面，再补 UI；不实现无数据支撑的命令。
2. **“把 `/diff` 做在 TUI 里直接调用 git”**：违反 TUI 只依赖 `oc-protocol`/`oc-client` 与 Core 唯一 IO 边界，且 Windows/远程场景不一致。修复：Core 新增 `workspace.git_diff`，TUI 只消费 DTO。
3. **“执行 `git diff` 很安全”**：git 可执行外部 diff driver/textconv 与 hooks。修复：固定安全参数与禁用环境变量（对齐 Codex），设置超时与输出上限，失败映射为可读错误（非 git 仓库/无改动/超时）。
4. **“`/usage` 只显示总成本就够”**：Claude Code 分模型/分 token 类型。修复：展示 requests/input/output/cache read/write/cost + by-model 明细。
5. **“`/init` `/review` 直接写本地文件更快”**：会绕过 Agent、权限与审计。修复：作为普通用户消息提交给 Agent Loop（可被入队/取消/审计），由 Agent 用既有文件工具写 `AGENTS.md`。
6. **“`/plan` 可以新增一套 plan 状态机”**：过度设计。修复：复用现有 `permission.mode=plan`（Core 已定义），只做命令入口与提示。
7. **“`/context` 可以估算 token 伪装成精确值”**：违反不伪造。修复：只显示真实可得的 `session.summary` 与配置的上下文窗口；标注为统计信息，不显示伪造的百分比。
8. **“一次把 30 个命令全做完”**：不可验收、无法独立提交。修复：拆成独立单元（协议+Core+Client `/diff`；TUI 命令批；后续再按域推进），每个单元完整测试与门禁。
9. **“新增依赖实现 diff 解析/着色”**：现有 `ui/diff.rs` 已覆盖 unified diff 语义着色；无需新依赖。
10. **“在 TUI 内直接读配置库或调用 `std::process`”**：违反边界。修复：全部经 `oc-client` RPC；仅导出文件等纯本地副作用走 `spawn_blocking`。

## 8. 方案选项与推荐

| 方案 | 内容 | 代价/风险 | 结论 |
|---|---|---|---|
| **A（推荐，已选）** | 全栈分批：先补协议/Core/Client 的必要数据面（`workspace.git_diff`），再补 TUI 命令与浮层（`/diff` `/doctor` `/usage` `/cost` `/context` `/plan` `/init` `/review`），每单元独立提交并跑门禁；其余缺口记录为后续可执行清单 | 需要改协议（+schema）与 Core handler；需新增集成测试 | **采用**（用户 `/goal` 授权） |
| B | 只做 TUI 层命令，用本地估算/静态文本凑齐命令面 | 快，但会产生假功能或绕过 Core 边界 | 拒绝 |
| C | 先做全部协议缺口（delete/archive/cwd/team/hooks/usage），再做 UI | 范围过大，一次难验收 | 拆为后续批次，不阻塞本轮 A |

## 9. 本轮实施清单（P0，全部接入真实调用链）

1. **`workspace.git_diff` 协议与 Core（协议 + 仓储无关的只读查询）**
   - `oc-protocol`：`WORKSPACE_GIT_DIFF` 方法常量、`capabilities::WORKSPACE_GIT_DIFF`、`WorkspaceGitDiffParams/Result`。
   - `oc-core`：`harness/workspace_diff/`（port + Git CLI 适配器 + 错误类型），RPC `handle_workspace_git_diff` 路由到 `dispatch_workspace_search`。
   - `oc-client`：`CoreClient::git_diff(session_id, path)`。
   - 安全：`git diff --no-color --no-ext-diff --no-textconv --submodule=short --ignore-submodules=dirty`，`GIT_TERMINAL_PROMPT=0`、`GIT_ASKPASS=""`、`GIT_ALLOW_PROTOCOL=""`，超时取 `tools.command_timeout_ms`，输出上限截断并标记 `truncated`；untracked 用 `git ls-files --others --exclude-standard -- .`；无 HEAD 时以空树比较（`git diff --no-index` 不可用，使用 `git diff $(git hash-object -t tree /dev/null)`? 简化：先探测 `git rev-parse --verify HEAD`，无 HEAD 时使用 `git diff --cached` + `git diff` 组合或返回空 diff + untracked 列表，避免复杂）。
   - TUI：`/diff [path]` → `EffectExt::LoadGitDiff` → `AppEvent::GitDiffLoaded` → `Overlay::Diff`（新 `ui/modal/diff.rs`，复用 unified diff 着色），支持滚动与 Esc 关闭；非 git 仓库给出可读提示。
2. **诊断 / 用量 / 上下文 / 计划 / 初始化 / 审查命令**
   - `/doctor`：`runtime.health` → `Overlay::Health`（连接状态、Core 状态、DB、沙箱、执行环境、会话数）。
   - `/usage` `/cost`：`runtime.cost(session)` → `Overlay::Usage`（会话账单 + 分模型明细）。
   - `/context`：`session.summary` + `harness.context_window_tokens` → `Overlay::Context`（turn/工具/压缩/子代理计数、上下文窗口配置、最近事件序号）。
   - `/plan [off]`：切换权限模式到 `plan`/`default`（复用 `/permissions` 的配置写入路径与提示）。
   - `/init`、`/review [补充指令]`：构造内置中文/英文指令作为用户消息提交（忙碌时入队），由 Agent Loop 执行。
3. **同步项**：命令清单/补全/帮助、i18n 三表、TUI README、设计 48 §12、ADR-0059、组件实证第 23 节、schema 重新生成（仅 `workspace.git_diff`）、测试（Core RPC 集成、TUI reducer/命令/面板）。

## 10. 验收标准

- `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --offline -- -D warnings`、`cargo test --workspace --offline`、`cargo xtask schema --check`、`cargo xtask check` 全通过。
- `/diff` 在真实 git 仓库/非 git 仓库/无改动三种场景返回可读结果，TUI 查看器可滚动关闭；无 `git` 可用时给出可读错误而非 panic。
- `/doctor`、`/usage`、`/context` 读取真实 RPC 数据；无活动会话时给出提示；加载失败显示错误提示而不是空面板。
- `/plan` 改变会话 `permission.mode` 并持久化（通过 `config.set` session 作用域），`/plan off` 恢复 `default`。
- `/init`、`/review` 走标准提交路径（空闲 `SubmitTurn`、忙碌 `EnqueueInbox`），不直接写文件或绕过审批。
- 不新增协议兼容分支；`PROTOCOL_VERSION` 保持 `0.1.0`；所有用户可见文案走 i18n 三表。
- 未实现项（`session.delete`/`archive`、`/cd`、Team/Hooks 面板、reasoning effort）在本文件 §6.11 与 ADR 中登记为后续批次，不伪装实现。

## 11. 实施结果与偏差（2027-01-02）

- 已按方案 A 落地第一批（P0）：
  - 协议/Core/Client：`workspace.git_diff`（`oc-protocol` DTO/方法/能力 + `oc-core/src/harness/workspace_diff/` Git CLI 适配器 + RPC handler + `oc-client::git_diff` + Schema 重生成，并补齐 `ProtocolSchema` 对工作区查询 DTO 的收录、`SUPPORTED_CAPABILITIES` 补齐遗漏能力）。决策见 ADR-0059。
  - TUI 命令：`/diff [path]`、`/doctor`、`/usage`、`/cost`、`/context`、`/plan [off|default]`、`/init`、`/review [补充指令]`、`/hooks`；浮层 `Overlay::Diff/Health/Usage/Context/Hooks` 与渲染 `ui/modal/{diff,health,usage,context,hooks}.rs`。
- 与 §9 清单的偏差：
  - `/hooks` 从 P1 提前到本轮：配置中心已种子化 `hooks.*`，通过 `config.list(category="hooks")` + `config.get` 可真实读取，不需要新协议。
  - `/timeline` 与命令别名也在本轮补齐：时间线复用既有 `Reader*` 角色标签与 `transcript_jump` 机制（零新增 i18n 键）；别名表覆盖 `continue/checkpoints/exit/themes/models/mcps/stats/agents`。
  - `/context` 未展示“当前 token 占用/百分比”：`oc-protocol` 尚无实时 usage 字段；按“不伪造”只展示 `session.summary` 计数、模型声明窗口与配置窗口，精确占用需后续在事件中增加 usage 字段。
  - `/diff` 不支持多仓库 tab（Claude Code 特性）与已暂存/未暂存拆分；只返回相对 `HEAD` 的统一 diff + untracked 列表，后续如需拆分需扩展 DTO。
  - 继续未实现并登记：`/undo`（`/rewind` 已覆盖语义）、`/editor`、草稿 stash、`session.delete`/`session.archive`、`/cd`、Team 面板、reasoning effort/变体、`/hooks` 写管理、图片缩略图与内联历史渲染。
- 测试：`crates/oc-core/tests/workspace_git_diff.rs`（2 个非忽略 + 1 个 `#[ignore]` 真实 git 用例，已本地跑通）、`apps/tui/tests/t5_parity.rs`（10 项）。

## 12. 第二批补齐结果（2027-01-02，T6）

按“完成全部前置条件 → 完成缺项”的要求，本轮补齐了 §6.11 与 §11 登记的全部可落地缺口，决策见 ADR-0060：

- 会话生命周期：`session.archive` / `session.delete`（软删除保留审计）/ `session.list.archived_session_ids` / `session.update.cwd`；TUI `/cd` `/pwd` `/archive` `/delete`（确认浮层）与会话选择器归档标记。
- 团队：`team.roster` 只读 RPC + `/team` 面板 + 状态栏 `team` 条目。
- 推理强度：`harness.reasoning_effort` 配置链到 `ChatRequest.reasoning_effort`，OpenAI Chat/Responses wire 映射；TUI `/effort`。
- 外部编辑器：`/editor` 与 `Alt+E`（`$VISUAL`/`$EDITOR`，主循环挂起/恢复终端）。
- 草稿暂存：`Alt+S` 保存/恢复 + `/stash [pop|name]`。
- Hooks 写管理：`/hooks` 选择与编辑，`ConfigApplied` 自动刷新。
- i18n：翻译表按 `shell`/`features` 拆分（`zh_cn/`、`en_us/`），`Text::ALL` 覆盖测试，删除未引用键。
- 经评估后明确不做（需单独架构设计，不在本轮强行落地）：`--add-dir` 多根工作区（策略与路径解析改造）、终端图片缩略图（图形协议与解码依赖）、内联历史渲染（放弃 alt-screen 架构）、Anthropic thinking 预算映射、`/undo`（`/rewind` 已覆盖）。
- 测试：`crates/oc-core/tests/session_lifecycle.rs`、`crates/oc-core/tests/provider_reasoning_effort.rs`、`apps/tui/tests/t5_parity.rs`（11 项）、`apps/tui/tests/t6_lifecycle.rs`（6 项）。
