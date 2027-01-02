# 调研与决策：TUI T7 全量差距对齐（Claude Code / OpenCode / Codex）

- 日期：2027-01-02
- 关联需求/ADR/RFC/设计：`docs/design/48-TUI客户端架构与实施计划.md`、ADR-0056～ADR-0060、本次 ADR-0061
- 关联规则：`AGENTS.md` 第 9、10、16 节、`docs/rules/reference-research.md`
- 前置调研：`docs/research/20270101-tui-deep-research.md`、`docs/research/20270102-tui-t4-parity-research.md`、`docs/research/20270102-tui-full-parity-research.md`
- 调研结论：T1–T6 已完成基础 TUI 与主要命令面；本轮识别出仍影响“像成熟 Agent 一样整体工作”的 10 组差距，按方案 A 分四批落地：**真实上下文用量与 Provider 推理映射、Diff 2.0 与 Worktree 浏览器、多根工作区 `--add-dir`、TUI 会话标签/草稿恢复/历史搜索/命令面板与 frecency**。图像缩略图因终端协议与截图测试范围另行评估，不阻塞本轮核心对齐。

> 选项确认说明：当前会话未提供 `request_user_input` / ask-user-question 工具；用户已以 `/goal` 明确要求“全面 research … 落地实现 … 持续迭代直至对齐并通过全量验证”。按 `AGENTS.md` §9.8 记录无法询问原因，采用推荐方案 A 并拆分为独立可验收批次。

## 1. 问题与约束

1. 目标不是继续堆 slash 命令，而是把 TUI、协议、Core、Harness 组织成一个闭环：
   - 用户能看到真实的上下文占用、Diff 分阶段、Worktree、多根工作区、会话标签与持久草稿；
   - 每个能力都必须有真实数据源、失败路径、恢复语义与测试，不在客户端伪造。
2. 约束：
   - 依赖方向保持 `apps/tui -> oc-client -> oc-protocol`、`oc-protocol <- oc-agent <- oc-core`；
   - `PROTOCOL_VERSION` 固定 `0.1.0`，开发期允许破坏性更新并同步全部调用方与 Schema；
   - 配置项必须有默认值、校验、作用域与配置中心种子；常量/事件名/状态字符串不得散落；
   - TUI 只通过 Core RPC 访问业务数据；本地 UI 偏好放 `~/.opencreative/tui/`；
   - 不复制第三方 Agent 源码，只吸收设计模式并用本项目类型重新实现。
3. 不可违反的不变量：
   - 会话事件只追加、可恢复；软删除保留审计；
   - 文件与命令工具只允许会话工作区（含显式追加目录）内的路径，并持续拒绝 `..`、工作区外绝对路径与符号链接逃逸；
   - Diff/Worktree/Git 查询只读、禁交互、禁外部 diff driver、禁网络协议、可超时、可截断；
   - TUI 控制器切换、多标签切换时不得产生无主或重复 controller 租约。

## 2. 本地参考 Agent 全量调研

快照日期：2027-01-02。全部 17 个本地参考项目均已检查并记录提交号；无对应 TUI 实现的项目写入排除原因。

| 项目（commit） | 相关性 | 证据路径 | 本轮提取要点 | 采用 / 不采用 |
|---|---|---|---|---|
| **codex** `c38deaa` | TUI 主对标 | `codex-rs/tui/src/slash_command.rs`、`app.rs`、`app_backtrack.rs`、`insert_history.rs`、`transcript_image.rs`、`image_decode.rs`、`keymap_setup.rs`、`statusline_provider/`、`session_queue_commands.rs`、`worktree_browser.rs` | 命令元数据（inline args、busy 时 Run/Queue/Disable、离线可用）；多会话/多 agent 快速切换；`/raw` copy-friendly；`/worktree` 浏览器；`/keymap` 引导式重映射；`/ps` `/stop`；`/add-dir`；图片预览；`/model` 同时管 model + reasoning effort | 采用会话标签、Worktree 浏览器、`/add-dir`、`/keymap`、`/raw`、上下文状态；图片预览列为后续终端图形专项；不采用云账号/语音/Pets/Remote Control |
| **opencode** `b12e47f1` | TUI 主对标 | `packages/tui/src/app.tsx`、`component/session-tabs*.tsx`、`component/dialog-stash.tsx`、`component/prompt/{frecency,local-attachment,history}.tsx`、`component/{dialog-variant,dialog-worktree-name,dialog-workspace-file-changes,patch-diff}.tsx`、`feature-plugins/system/diff-viewer*.tsx`、`prompt/frecency.tsx` | session tab next/prev/quick switch/close/reopen；草稿 stash；frecency 文件补全；多标签 prompt（jobs/shell/subagents/terminals）；Diff 文件树与 patch 视图；模型/agent 快速循环；`!` shell 模式；`/btw` 侧问 | 采用会话标签、草稿自动恢复、frecency、diff 分阶段与文件跳转、模型/agent 快循环键位；不采用 OpenTUI/Solid/Bun 运行时；`!` shell 与 `/btw` 需 Core 会话工作区/侧线程协议，列入后续设计 |
| **claude-code** `ff48a07` | UX/命令对标 | `CHANGELOG.md` 2.1.x 全量条目、`CLAUDE.md`、`README.md`；官方 `commands.md`（见 §3） | `/add-dir` 追加多根目录并触发目录事件；`/diff` 按会话仓库 tab；`/raw` 全屏/经典；`/btw` 侧问；`/keymap`、`/statusline`、`/terminalSetup`、`/add-dir` 路径补全；图片缩略图（iTerm2 3.7.9+/Ghostty/kitty）；Ctrl+R prompt history search；草稿在 dialog/切换/崩溃后不丢；`/doctor` `/diff` `/context` `/usage` `/rewind` | 采用多根工作区、`/diff` 仓库/staged 分面、Ctrl+R 历史搜索、草稿恢复、上下文真实占用、图像问题保留后续；闭源部分只参考公开文档/CHANGELOG，不复制实现 |
| **grok-build** `2bdd1d6` | TUI 架构参考 | `crates/codegen/xai-grok-pager/src/{app/{dispatch,effects,status_line},views/*,slash/*}` | slash registry/MRU、面板视图、minimal/headless 前端 | 采用命令 MRU/分类展示；不复制自研渲染器 |
| **crush** `815e019` | TUI 参考 | `go.mod`（Bubble Tea v2/lipgloss v2）、`internal/*` | 模块化气泡茶 TUI、终端/权限/问题拆分 | 不采用 Go 运行时；模块边界作参考 |
| **gemini-cli** `6506765` | TUI/命令参考 | `packages/cli/src/ui/commands/*`、`ui/hooks/*` | `/rewind`、`/restore`、`/exportSession`、`/memory`、`/stats`、`/tasks`、`/hooks`、`/mcp`、`/skills`、`/tools`、`/shortcuts`、`/footer`、补全来源区分 | 采用快捷键帮助与命令覆盖面；不采用 Ink/React |
| **qwen-code** `b41dd701` | TUI/命令参考 | `packages/cli/src/ui/commands/{diff,context,doctor,cd,branch,delete}.ts` | `/diff`、`/context`、`/doctor`、`/cd`、`/delete` | 已覆盖项核对；不采用 Ink |
| **cline** `9989d14` | 桌面/终端参考 | `package.json`、`apps/examples/desktop-app` | OpenTUI/React、Tauri sidecar | TUI 不采用；桌面端后续参考 |
| **deepseek-harness** `e018ed8b` | 桌面参考 | `apps/desktop`（Electron/React/Vite） | Electron 宿主管理 bundled runtime | 不适用 TUI |
| **openhands** `d013c64` | 桌面参考 | `electron/package.json` | Electron + Monaco diff | 不适用 TUI |
| **openclaude** `02223d9` | Claude Code 行为参考 | `package.json`、`src/commands/terminalSetup.ts`、`src/utils/tmuxSocket.ts` | 终端安装引导、tmux 复用、Claude 行为兼容 | 参考行为；不复制代码 |
| **pi** `a6f957f` | 应用参考 | `apps/p2/src/tui`、`plugins/terminals` | React TUI、终端插件 | 不采用技术栈 |
| **minimax-code** `83d6ef8` | TUI 体验参考 | `packages/tui/src`、`packages/agent-tools/src/desktop` | 会话历史浏览器、队列面板、状态栏条目、fuzzy/kill-ring/undo、草稿恢复、容量条 | 采用草稿恢复/frecency 思路；不采用自研 engine |
| **goose** `bdaead1` | 终端 elicit 参考 | `crates/goose-cli/src/session/elicitation/*` | 终端表单/选择交互与 Windows 分支 | 仅交互参考；用户已判定不作为主对标 |
| **aider** `5dc9490` | CLI 参考 | `requirements.txt`（rich） | 流式 diff/回复渲染 | 非 TUI 框架，不采用 |
| **rig** `96958b7` | 架构参考 | `plugins/rig-acp`、`rig-core` 抽象 | ACP、端口/适配器、Agent 抽象 | 不适用 TUI；继续参照端口抽象 |
| **system-prompts-leaks** `b805324` | 提示词素材 | 提示词快照 | `/init`、`/review` 类提示词 | 仅素材参考 |

## 3. 网络检索记录

日期均为 2027-01-02；`web_search` 当前供应商不可用，按规范使用 `curl.exe` / `gh api` / `cargo info` 直接访问官方来源并记录结果。

| 日期 | 查询词/目的 | 来源 URL / 文献 | 版本/提交/年份 | 关键结论 | 用于决策 |
|---|---|---|---|---|---|
| 2027-01-02 | Claude Code 官方命令索引 | `https://code.claude.com/docs/en/commands.md`（200） | 页面抓取 2027-01-02；命令文档含 v2.1.334+ 说明 | 官方列出 `/add-dir`、`/diff`（会话仓库 tabs）、`/context`、`/usage`、`/doctor`、`/rewind`、`/fork`、`/resume`、`/keymap`、`/statusline`、`/btw`、`/background`；`/add-dir` 追加目录仅授权文件访问并触发 DirectoryAdded hooks | T7 多根工作区、diff 分面、命令面核对 |
| 2027-01-02 | OpenCode TUI 官方文档 | `https://opencode.ai/docs/cli/tui.md`（200） | Latest，页面抓取 2027-01-02 | `@file#20-45` 行范围提及；`!` shell mode；`/btw` 不计入会话；Ctrl+X M / F2 模型切换；Ctrl+X A / Shift+Tab agent 切换；Ctrl+O 会话/项目/worktree 列表；运行中 Enter steer、Ctrl+X 再 Enter queue | T7 标签、模型/agent 快速切换、草稿/历史、diff/提及兼容 |
| 2027-01-02 | Codex TUI slash/命令与源码核对 | `https://developers.openai.com/codex/cli/slash-commands/` 返回 403；改用本地 `references/codex` `c38deaa` 的 `slash_command.rs`、`app.rs`、`keymap_setup.rs`、`worktree_browser.rs`、`insert_history.rs` | `c38deaa` | 本地源码确认 `/add-dir`、`/worktree`、`/raw`、`/keymap`、`/ps`、`/stop`、`/statusline`、`/title`、`/model`（含 reasoning effort）、多会话快速切换与排队策略 | T7 功能矩阵与排除项 |
| 2027-01-02 | Anthropic 官方 Python SDK extended thinking 参数与示例 | `gh api repos/anthropics/anthropic-sdk-python`：`examples/thinking.py`、`src/anthropic/types/thinking_config_{enabled,adaptive}_param.py`、`output_config_param.py` | SDK HEAD `d95e7cfb36b3e0096bb969283ec6e069e849c8b1`，2026-12-22 | 官方示例使用 `thinking={"type":"adaptive","display":"summarized"}` + `output_config={"effort":"high"}`；手动 enabled 需要 `budget_tokens >= 1024` 且小于 `max_tokens`；`output_config.effort` 支持 `low/medium/high/xhigh/max` | T7 将 `harness.reasoning_effort` 映射到 Anthropic adaptive thinking + output_config effort，而不是硬编码预算 |
| 2027-01-02 | `ratatui-image` 终端图像协议能力 | `https://docs.rs/ratatui-image/12.0.0/ratatui_image/`（200）+ `cargo info ratatui-image@12.0.0` | 12.0.0，MIT，rust-version 1.86 | 支持 Sixel/Kitty/iTerm2/Unicode halfblock，自动探测终端协议，是 Rust TUI 图像预览的成熟候选 | 评估为图像缩略图候选；本轮先不引入，另立图像/终端兼容专项避免把终端转义与截图测试混入核心批次 |
| 2027-01-02 | `nucleo-matcher` 模糊匹配候选 | `cargo info nucleo-matcher` | 0.3.1，MPL-2.0 | 高 star fuzzy matcher，但许可证为 MPL-2.0，现有 `fuzzy.rs` 已覆盖命令/文件/技能排序并已测试 | 不新增依赖，保留现有自研小算法 |
| 2027-01-02 | 终端宽度与字素分段 | Unicode UAX #11 / UAX #29 | — | CJK/Emoji/组合字符宽度与分段的国际标准；TUI 既有 `unicode-width`/`unicode-segmentation` 遵循 | 新增 diff/usage/context 浮层继续复用 `truncate`/`width` |
| 2027-01-02 | xterm 控制序列与同步更新 | `https://invisible-island.net/xterm/ctlseqs/ctlseqs.html` | — | alt-screen、bracketed paste、OSC 0/52/777、DEC 2026 依据；TUI 现有终端能力已遵循 | 不新增平台控制序列 |
| 2027-01-02 | Elm Architecture / Event Sourcing 约束 | Elm guide、Fowler Event Sourcing / CQRS | — | 所有新状态仍走 `AppEvent -> update -> Effect`；只读查询不改事件日志 | T7 reducer 设计与测试边界 |

## 4. 外部 Agent 框架对比（全部候选，权重相同）

| 框架/项目 | 版本/提交 | 架构与机制 | 依赖/组件 | 优势 | 代价/风险 | 对 OpenCreative 的适配性 |
|---|---|---|---|---|---|---|
| rig-core | 本地 `references/rig` `96958b7` + 外部核对 | Agent trait、provider/ports/adapters、ACP 插件 | Rust | 与本项目 Rust 端口/适配器理念一致；无 TUI 组件 | 不提供终端 UI | 继续吸收 Agent/Provider 抽象；不用于 TUI 组件 |
| AgentScope | 外部文档 `doc.agentscope.io`（200） | Agent/消息总线 + Studio（Web）+ console/TUI（Python Textual） | Python | 工具折叠、HITL 交互组织成熟 | 非 Rust，无法直接复用组件 | 参考交互组织；不引入 Python 运行时 |
| LangGraph | 外部文档（200） | 图状态机、checkpoint、Studio | Python/TS | 检查点、回放模型成熟 | 非 TUI | 状态机/检查点语义已在 Core 对齐 |
| AutoGen / Microsoft Agent Framework | 外部文档（200） | 多 Agent 对话、工具编排、Studio | Python/.NET | 多 Agent 编排 | 非 TUI | 仅作多 Agent 对照 |
| Semantic Kernel | 外部文档（200） | 插件/函数编排、记忆 | .NET/Python/Java | 插件模型成熟 | 非 TUI | 仅作技能/插件边界对照 |
| OpenAI Agents SDK | 外部文档（200） | Runner、handoff、tracing | Python/TS | tracing/回调模型清晰 | 非 TUI | 事件流/投影分层参照 |
| PydanticAI | 外部文档（200） | 类型化 Agent/工具、依赖注入 | Python | 类型严格 | 非 TUI | DTO/端口约束参照 |
| Mastra | 外部文档（200） | Workflow/Memory/Playground | TS | 记忆/工作流 | 非 TUI | 仅记忆面板参照 |
| CrewAI | 外部文档（200） | Crew/Flow/Studio | Python | 团队编排 | 非 TUI | 已由 Team/AgentScope 覆盖 |
| LlamaIndex | 外部文档（200） | RAG/Agent Workflow | Python | 检索/索引 | 非 TUI | 仅检索思路 |
| Haystack | 外部文档（200） | Pipeline/组件 | Python | Pipeline 可视化 | 非 TUI | 仅管线对照 |

结论：外部 Agent 框架均不提供可直接复用的 Rust TUI 组件；本轮 TUI 功能仍以本地 Codex/OpenCode + Claude Code 官方文档为主要证据，外部框架用于确认状态机、端口与事件流边界。

## 5. 理论基础、论文与标准映射

| 论文/标准/报告 | 作者/机构/年份 | 核心结论 | 落地映射 | 不适用边界 |
|---|---|---|---|---|
| The Elm Architecture | Evan Czaplicki / Elm, 2012 | Model-Update-View 单向数据流 | 会话标签、草稿、历史搜索、diff 视图全部经 `AppEvent -> update -> Effect` | UI 仍为终端异步事件循环，不采用浏览器 VDOM |
| Unicode UAX #11 / UAX #29 | Unicode Consortium | East Asian Width 与字素分段 | diff/context/status 截断继续走统一 `unicode-width`/`unicode-segmentation` | 不解决终端图形协议 |
| xterm ctlseqs | Invisible Island | 终端屏幕/输入/OSC 能力依据 | 保持现有 OSC 0/52/777、alt-screen 与同步输出 | 不新增不兼容终端转义 |
| Nielsen response-time limits | Jakob Nielsen, 1993 | 0.1s/1s/10s 反馈阈值 | `/context`/`/diff`/`/worktrees` 异步加载并显示等待/错误，不阻塞主循环 | 终端自身网络延迟不在控制内 |
| Event Sourcing / CQRS | Martin Fowler, 2005 | 追加事件 + 读取投影 | `SessionSummary` 新增 token 统计仍由 `StepStarted/StepEnded` 事件折叠，可重建；会话标签/草稿为本地 UI 偏好不污染事件流 | 不适合把纯客户端草稿写进 Core 事件日志 |
| Anthropic Extended Thinking / Adaptive Thinking | Anthropic, SDK `d95e7cf`, 2026 | adaptive thinking + `output_config.effort` 是当前推荐控制方式；手动 `budget_tokens` 必须满足 `>=1024 < max_tokens` | `reasoning_effort` 映射到 Anthropic adaptive thinking + output_config.effort；不改 `max_tokens` 硬约束 | 仅当用户显式配置 effort 时下发，避免默认改变模型行为 |
| Git diff security baseline | Codex `get_git_diff.rs` + Git 官方文档 | 外部 diff driver/textconv/hook 可能执行代码；固定安全参数、禁交互与网络 | `workspace.git_diff` 继续使用安全参数；新增 staged/unstaged 查询不引入 shell | 不试图解析任意 diff driver 输出 |

## 6. 候选开源组件成熟度矩阵

| 候选 | 版本 | 许可证 | 生产采用/stars | 最近发布/维护 | 功能覆盖 | 适配性 | 结论 |
|---|---|---|---|---|---|---|---|
| ratatui | `=0.30.2`（workspace 固定） | MIT | Codex/Grok 使用；高 star | 活跃 | 全屏 TUI、`TestBackend` | 已采用 | 保持 |
| crossterm | `=0.29.0` | MIT | Codex 使用；高 star | 活跃 | 事件流、bracketed paste、终端控制 | 已采用 | 保持 |
| pulldown-cmark | `=0.13.6` | MIT | 高 | 活跃 | Markdown 解析 | 已采用 | 保持 |
| syntect | `=5.3.0` | MIT | 高 | 活跃 | 代码高亮 | 已采用 | 保持 |
| vt100 | `=0.18.1` | MIT | 中高 | 稳定 | 终端屏幕解析 | 已采用 | 保持 |
| unicode-width / segmentation | `=0.2.3` / `=1.14.0` | MIT/Apache-2.0 | 高 | 活跃 | CJK/Emoji 宽度/分段 | 已采用 | 保持 |
| ratatui-image | `12.0.0` | MIT | ratatui 官方生态 | 活跃 | Sixel/Kitty/iTerm2/Unicode 半块 | 需要终端探测与截图测试 | 候选，另立图像专项 |
| nucleo-matcher | `0.3.1` | MPL-2.0 | helix 等使用 | 活跃 | 高性能 fuzzy | 许可证与范围不匹配；已有小 `fuzzy.rs` | 不新增 |
| frecency 专用 crate | crates.io 未找到 | — | — | — | — | 无成熟 crate；仅需计数+时间衰减 | 自研小算法（≤60 行）并测试 |

## 7. 当前实现差距矩阵（T6 后仍存在）

| 能力 | Codex/OpenCode/Claude 行为 | 当前 OpenCreative | 影响 | T7 决策 |
|---|---|---|---|---|
| 上下文真实占用 | `/status`、`/context` 显示 token 用量与窗口占比 | `SessionSummary` 只有事件计数；`StepEnded` 已带 token 但不折叠；`/context` 只显示窗口 | 用户无法判断何时压缩 | **P0**：`StepEnded` 增加 cache token；`SessionSummary`/Client projection 折叠用量；`/context` 显示 last/total；状态栏新增 `context` |
| Anthropic 推理强度 | Claude Code `/effort` 映射到模型推理控制 | 仅 OpenAI Chat/Responses 映射，Anthropic 未映射 | `/effort` 对 Anthropic 无效 | **P0**：映射 `adaptive` thinking + `output_config.effort` |
| Diff | Codex `/diff`+untracked；OpenCode 文件树/patch；Claude 多仓库 tabs | 单块 `diff`、未跟踪列表；无 staged/unstaged 拆分与文件跳转 | 审查大改动效率低 | **P0**：`workspace.git_diff` 返回 staged/unstaged/untracked；TUI 增加 tab 切换与文件跳转 |
| Worktree | Codex `/worktree` 浏览器；OpenCode 项目右箭头 worktree 列表 | Core 有 WorktreeManager 和工具，但无 RPC/TUI 面板 | 用户只能让模型调工具 | **P0**：新增 `worktree.list` RPC + `/worktrees` 面板 |
| 多根工作区 | Claude `/add-dir` + `--add-dir`；Codex additional_dirs | 仅单 cwd；工具严格限制在 cwd | 跨目录仓库/文档无法安全访问 | **P0**：会话 `additional_dirs` 协议/DB/事件/path resolver/prompt/TUI CLI+命令 |
| 会话标签 | OpenCode session tabs（next/prev/quick switch/close/reopen） | 单 active session + picker | 并行任务切换成本高 | **P0**：TUI 打开标签持久化、快速切换/关闭、标签栏；切换走真实 OpenSession |
| 草稿恢复 | Claude/OpenCode 崩溃/切换/弹窗后保留 draft | 仅手动 `/stash`，当前输入丢失 | 长提示易丢失 | **P0**：按 session 持久化草稿，提交清空，恢复会话回填 |
| 输入历史搜索 | Claude Ctrl+R prompt history search | 仅上下键浏览 | 历史长时不可用 | **P0**：`Ctrl+R` 历史搜索浮层；检查点改绑 `Alt+R`（0.x 破坏性） |
| 命令面板/frecency | OpenCode palette MRU + frecency 文件补全 | 固定顺序模糊过滤；文件仅 fuzzy | 高频命令/文件效率低 | **P1**：命令分类/MRU；文件 frecency 持久化排序 |
| 快捷命令 | Codex `/keymap` `/raw` `/ps` `/stop`；OpenCode `/undo` `/redo` | 缺 `/keymap` `/raw` `/ps` `/stop` | 仍需进设置/面板 | **P1**：`/keymap` 打开设置键位页；`/raw` 打开纯文本 pager；`/ps` 复用后台/终端清单；`/stop` 明确确认后终止本会话后台/终端任务 |
| 终端图像缩略图 | Claude iTerm2/kitty；Codex image_decode/transcript_image；OpenCode 图片预览 | 仅附件文件名/文本 | 图片附件不可视 | **P2**：候选 `ratatui-image 12.0`，另立终端协议/截图专项；不阻塞 T7 核心 |
| `!` shell 模式与 `/btw` 侧问 | OpenCode/Claude 均有 | 无协议级 side thread；shell 需走权限/审批 | 伪实现会破坏审计或会话历史 | **记录为后续架构项**：需新增 Core 协议与权限审计，不在 TUI 伪造 |
| 内联 scrollback / 多仓库 `/diff` tabs | Claude fullscreen/classic 与多仓库 tabs；Codex inline history | 现有 alt-screen + `/raw` pager；diff 只当前仓库 | 终端兼容与架构成本高 | `/raw` 先提供 copy-friendly；多仓库 diff 后续基于 additional_dirs 扩展 |

## 8. 自我否定批评

1. **“把所有命令都做成 alias 就算追平”**：否。alias 不提供数据面与状态迁移；本轮先补协议/Core 数据，再补 TUI 交互。
2. **“在 TUI 里直接读文件/调 git 实现 add-dir/diff”**：违反架构边界与 Windows/远程一致性；所有查询仍由 Core 执行。
3. **“上下文用量直接拿 StepStarted 的 estimated_tokens 显示百分比”**：估算值可用于 preflight，但真实占用应以 Provider 返回的输入/缓存 token 为准；两者分开记录，`/context` 标注来源。
4. **“Anthropic 硬编码 budget_tokens 0/1024/2048/...”**：会与 `max_tokens` 约束和不同模型支持冲突；按当前官方 SDK 改用 adaptive thinking + output_config.effort，只有用户显式设置 effort 才下发。
5. **“多根目录直接允许任意绝对路径”**：会破坏路径安全；实现为显式声明、规范化、去重、非主目录，并在解析时逐根验证前缀与符号链接。
6. **“会话标签保存整个 ActiveSession 并共享订阅”**：复杂且容易与 controller 租约冲突；采用标签 ID + 切换时重新 `OpenSession`（重新拉快照/订阅），每次只有一个 active 订阅，行为确定且可恢复。
7. **“草稿每个按键都写 settings.json”**：会造成频繁 IO；按 tick 做脏检查和节流写入，限制数量/字节数并跳过超限内容。
8. **“Diff 直接拆字符串做 patch 应用”**：不实现应用补丁；只解析 hunk 头做文件跳转与着色，降低破坏风险。
9. **“新依赖越多越好”**：`nucleo-matcher`/frecency crate 不满足许可证或不存在；图像缩略图单独评估，不在核心批次引入大依赖。
10. **“一次提交全部 T7”**：不可验收；拆成 4 个独立提交/测试单元，每批完成后跑针对性测试，最后统一全量门禁。

## 9. 方案对比与推荐

| 方案 | 内容 | 代价/风险 | 结论 |
|---|---|---|---|
| **A（推荐，已选）** | 分批全栈：上下文/Anthropic → Diff/Worktree → 多根工作区 → TUI 标签/草稿/历史/命令面板；每批独立测试提交；图像/侧问记录后续 | 需要协议/DB 基线变更与多轮测试；但每批可独立回滚/验收 | **采用** |
| B | 只做 TUI 本地缓存/估算，不动协议与 Core | 快，但产生假数据、无法多客户端一致、破坏边界 | 拒绝 |
| C | 先完成所有云/账号/语音/图像/侧线程 | 范围爆炸，且部分与本地优先产品定位不符 | 拒绝/拆分 |

### 推荐实施顺序

1. **T7.1 上下文用量 + Anthropic adaptive effort**：协议 `SessionSummary` 扩展、StepEnded cache tokens、投影/持久化、TUI `/context` 与状态栏、Anthropic 请求映射。
2. **T7.2 Diff 2.0 + Worktree 浏览器**：`workspace.git_diff` staged/unstaged、TUI diff tabs/file jump、`worktree.list` RPC/面板。
3. **T7.3 多根工作区**：`Session.additional_dirs` 全链路、`--add-dir`/`/add-dir`、ToolContext/path resolver/prompt，严格安全边界。
4. **T7.4 TUI 效率体验**：会话标签、草稿自动恢复、Ctrl+R 历史搜索、命令分类/MRU、frecency、`/keymap`/`/raw`。

## 10. 用户确认与门禁记录

- 确认方式：当前环境无 ask-user-question/`request_user_input` 工具；用户已用 `/goal` 明确授权“全面 research … 落地实现 … 持续迭代直至对齐并通过全量验证”，并沿用此前“全部按推荐方案执行、中途不再询问”的授权。
- 确认结果：按方案 A 执行；如实现中发现协议缺陷，先修订本报告/ADR-0061 再实施。
- 关联 ADR：`docs/adr/0061-tui-t7-context-diff-worktree-multi-root-and-productivity.md`。

## 11. 验收与回归计划

- 协议/DB：
  - `SessionSummary` 新字段序列化往返、投影重建与旧库拒绝保持；
  - `workspace.git_diff` staged/unstaged/untracked 在 Git 仓库/非 Git/无 HEAD/路径过滤/截断场景测试；
  - `worktree.list` 有/无 worktree、非 Git 仓库错误映射测试；
  - `Session.additional_dirs` 创建/更新/分叉/重启持久化与路径越界拒绝测试。
- Harness/Provider：
  - StepEnded 汇总 token/cache token；摘要重建一致；
  - Anthropic 请求在有/无 effort 时的 `thinking`/`output_config` 字段与 count_tokens 剥离测试。
- TUI：
  - `/context`、状态栏 `context`、`/diff` tabs/文件跳转、`/worktrees`、`/add-dir`、`/tab`、草稿恢复、Ctrl+R 历史搜索、命令 MRU 与 frecency 的 reducer/渲染测试；
  - 不依赖真实网络/模型；Git/Worktree 测试使用本地临时仓库，失败路径可重复。
- 门禁：
  - `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --offline -- -D warnings`、`cargo test --workspace`、`cargo xtask schema --check`、`cargo xtask check` 全通过；
  - 文档同步：`docs/design/48-...`、ADR-0061、`docs/standards/agent-verified-components.md`（如新增依赖）、相关 i18n 与 README。

## 12. 不采纳项与后续记录

- 云账号/登录/语音/Pets/Remote Control/插件市场/自动更新：非本地优先 TUI 核心范围。
- 终端图像缩略图：保留 `ratatui-image 12.0.0` 候选，另行设计终端能力探测、tmux/第三方 Provider 降级与截图测试。
- `!` shell 模式、`/btw` 侧线程：需 Core 会话级 shell 审批链与 side-thread 协议；当前不伪造，记录为后续 ADR。
- 内联 history 渲染（放弃 alt-screen）：与现有终端恢复/跨平台策略冲突，先以 `/raw` copy-friendly pager 提供可用替代。
