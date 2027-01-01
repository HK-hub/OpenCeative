# 调研与决策：TUI 客户端 T4（对标 Codex / MiniMax Code / OpenCode / Gemini CLI 的体验补齐）

- 日期：2027-01-02
- 关联需求/ADR/RFC/设计：`docs/design/48-TUI客户端架构与实施计划.md`、ADR-0056、ADR-0057、T4 ADR-0058
- 关联规则：`AGENTS.md` 第 9、10 节
- 调研结论：完成 Codex / MiniMax Code（mcode）/ OpenCode / Gemini CLI / Qwen Code / Crush / Grok Build / Claude Code / DeepSeek Harness / Aider / Cline / OpenHands / Pi / Goose / OpenClaude / rig 全量扫描与网络检索；确定 8 组高价值差距，全部可基于既有 `oc-client` RPC 与本地状态实现，无需新增协议方法（唯一协议补充为 `permission.rules` 配置键常量之外的**无**新增）。

## 1. 问题与约束

- 目标：在 T1–T3 之上补齐与主流 Agent TUI 对齐的**交互体验**能力（消息级回溯编辑、会话重命名/删除、状态栏可配置、导出、提示词/技能浏览、记忆浏览、事件触发浏览、审批规则解释、MCP elicitation、输入框 undo/kill-ring、模糊补全、后台任务与子代理在状态栏/侧栏可见性、footer 快捷键提示）。
- 约束：
  - 禁止新增协议方法与数据库表（已有 RPC 覆盖全部需求）；仅客户端 + `oc-client` 类型化 API 扩展。
  - 保持 `apps/tui -> oc-client -> oc-protocol` 依赖方向；不引入 `oc-core`。
  - 单文件 ≤400 行、函数 ≤50 行、测试集中、无魔法字符串、中文注释、双语文案表穷尽。
  - 不复制第三方源码；仅吸收设计模式并以本项目类型重新实现。
  - 会话删除/重命名属破坏性操作，必须显式确认（`AlertDialog` 语义在 TUI 中为二次确认浮层）。

## 2. 本地参考 Agent 全量调研

快照日期：2027-01-02（`references/` 只读）

| 项目 | 提交号 | 相关性 | 证据路径 | 设计模式/算法/数据结构 | 依赖/SDK/测试 | 可借鉴与不适用项 |
|---|---|---|---|---|---|---|
| codex | 见 `references/codex` 工作树 | 高 | `codex-rs/tui/src/app_backtrack.rs`、`slash_command.rs`、`keymap.rs`、`shortcut_help.rs`、`footer_hint.rs`、`text_selection.rs`、`diff_render.rs`、`statusline_provider/`、`markdown_copy/`、`terminal_hyperlinks.rs`、`session_logs.rs` | backtrack 状态机（Esc 预热 → 浏览 → Enter 回退并把 prompt 放回输入框）；`SlashCommand` 枚举带 `supports_inline_args`/`available_when_disconnected`/`switches_session`；`RuntimeKeymap` 解析 context→global→default 并做冲突检测；`shortcut_help` 分组三列布局；`text_selection` 以 click count 判定字符/词/行选择；`diff_render` 按 hunk 整体高亮保持解析状态；`footer_hint` 只渲染可用动作 | ratatui、crossterm、unicode-segmentation、syntect、diffy、strum | 借鉴 backtrack 语义、命令元数据（inline args/离线可用）、键位冲突检测、快捷键分组、hunk 级高亮；不采用 MCP statusline provider、云账号、语音、pets、IDE 上下文 |
| minimax-code（mcode） | 见 `references/minimax-code` | 高 | `packages/tui/src/tui/features/session-mutation/{history-explorer,rewind-preview-panel,scope-picker,history-picker}.ts`、`features/queue/{panel,paused-send-panel}.ts`、`features/history/search-panel.ts`、`shell/{status-line-items,status-line-config}.ts`、`features/settings/{status-line-picker,hotkeys-picker}.ts`、`engine/{fuzzy,autocomplete,undo-stack,kill-ring,word-navigation}.ts`、`features/composer/draft-recovery.ts`、`transcript/{export,capacity-meter}.ts`、`platform/{terminal-capabilities,terminal-notifications,terminal-title,terminal-clipboard}.ts` | 会话历史浏览器（列表→动作：fork/edit/rewind-conversation/rewind+files，按 affectedTurnCount 预览）；rewind 预览把文件分 ready/skipped 两组；scope 选择器（仅对话 / 对话+文件）；队列面板 list/edit/confirm-delete 三态 + 暂停态发送决策（先发本条再继续队列 / 清空队列 / 保留草稿）；状态栏条目目录（kebab-case 稳定 id + 别名映射 + 条件条目静默）；状态栏选择器带实时预览与搜索；模糊匹配（连续奖励、间隙惩罚、词边界奖励）；Emacs kill-ring 累积删除 + yank-pop；undo 栈 clone-on-push；草稿恢复（schemaVersion、2 MiB 上限、64 附件、debounce 250ms）；容量条 tone 分级；转录导出 Markdown 并脱敏 | Node、chalk、自研 engine | 借鉴：历史浏览器与 scope 选择、队列暂停发送决策、状态栏条目目录与别名、模糊匹配评分、kill-ring/undo、草稿恢复、导出脱敏、容量条；不采用其 engine 与终端图像渲染 |
| opencode | 见 `references/opencode` | 高 | `packages/tui/src/component/{command-palette,dialog-session-rename,dialog-session-list,dialog-status,dialog-mcp,dialog-skill,dialog-theme-list,dialog-shell-output,dialog-workspace-file-changes,patch-diff}.tsx`、`routes/{find,find-view,dialog-timeline,dialog-fork,dialog-message,message-navigation}.ts(x)`、`prompt/{stash,frecency,mention,attachment,directory-completion,history}.ts(x)`、`prompt/index.tsx`（tabs：jobs/shell/subagents/terminals） | 命令面板对 session id 做远端补查并按 category 分组；frecency（frequency/(1+days)）排序文件补全；prompt stash JSONL（50 条上限、文件锁）；多 tab prompt（jobs/shell/subagents/terminals）；find 视图 + message-navigation 跳转；timeline 对话框 | Solid、OpenTUI | 借鉴：命令面板分组与远端补查、frecency 排序、prompt 多 tab、timeline/跳转到消息；不采用 OpenTUI 运行时与 solid |
| gemini-cli | 见 `references/gemini-cli` | 中高 | `packages/cli/src/ui/commands/{rewind,resume,restore,exportSession,copy,editor,memory,stats,tasks,hooks,mcp,skills,tools,shortcuts,terminalSetup,footer}.ts(x)`、`ui/hooks/{useAlternateBuffer,useAnimatedScrollbar,useBatchedScroll,useCompletion,useCommandCompletion,useBackgroundTaskManager,useApprovalModeIndicator}.ts` | `/rewind` 用 `RewindViewer` + `RewindConfirmation` 并可回退文件；`/restore` 列出检查点；`/exportSession`；`/memory`、`/stats`、`/tasks`、`/hooks`、`/mcp`、`/skills`、`/tools`、`/shortcuts`、`/terminalSetup`、`/footer`；补全 hook 区分 @ 文件 / slash 命令 / agents；批量滚动与动画滚动条 | Ink、React | 借鉴：命令覆盖面（memory/stats/tasks/hooks/mcp/skills/tools/shortcuts/terminalSetup/footer）、rewind 二次确认、补全来源区分；不采用 Ink |
| qwen-code | 见 `references/qwen-code` | 中 | `packages/cli/src/ui/commands/{arena,advisor,artifacts,branch,btw,cd,commit,config,context,context-window,diff,doctor,copy,delete}.ts` | `/diff`、`/context`、`/context-window`、`/doctor`、`/cd`、`/branch`、`/artifacts` | Ink | 借鉴 `/diff`、`/context`、`/doctor` 思路（`/diff` 需服务端能力，本期不做）；其余不适用 |
| crush | 见 `references/crush` | 中 | `internal/{permission,plan,question,skills,shell,terminal,usage,workspace,plugins,hooks,lsp,clipboard}` | 权限/计划/问题/技能/终端/用量为独立模块；LSP 集成 | Bubble Tea | 借鉴模块划分；不采用 Bubble Tea、LSP |
| grok-build | 见 `references/grok-build` | 低 | `crates/{build,codegen,common}` | Rust workspace，TUI 细节未公开 | Rust | 无可直接借鉴的 TUI 证据（未发现 tui 目录） |
| claude-code | 见 `references/claude-code` | 中 | 仓库仅含 docs/CHANGELOG/示例（无 TS 源码） | — | — | 以 CHANGELOG 语义对齐命令与 hook 概念；无源码可抄 |
| deepseek-harness | 见 `references/deepseek-harness` | 低 | 无 TUI 目录 | — | — | 仅流程参考（见 22 号方案），不适用 TUI |
| aider | 见 `references/aider` | 低 | Python CLI（无 TUI 组件） | — | — | 不适用 |
| cline | 见 `references/cline` | 低 | VS Code 扩展（Webview UI） | — | — | 不适用 TUI |
| openhands | 见 `references/openhands` | 低 | Web/CLI 混合 | — | — | 不适用 TUI |
| pi | 见 `references/pi` | 低 | 未发现 TUI 目录 | — | — | 不适用 |
| goose | 见 `references/goose` | 低 | 非主流（用户已判定） | — | — | 排除 |
| openclaude | 见 `references/openclaude` | 中 | 事件/审批/队列语义 | — | — | 参考事件对账思路 |
| rig | 见 `references/rig` | 中 | `rig-core` 抽象 | — | — | 参考 Agent 抽象，不适用 TUI |

## 3. 网络检索记录

| 日期 | 查询词/目的 | 来源 URL/文献 | 版本/提交/年份 | 关键结论 | 用于决策 |
|---|---|---|---|---|---|
| 2027-01-02 | ratatui 0.30 Line/Span API 与 TestBackend 快照 | https://docs.rs/ratatui/0.30.2/ratatui/ | 0.30.2 | 现有 API 稳定，无需升级 | 保持现状 |
| 2027-01-02 | OSC 8 hyperlink 规范 | https://gist.github.com/egmontkob/eb114294efbcd5adb1944c9f3cb5feda | — | OSC 8 需在 buffer 写入阶段注入，避免影响布局测量 | 本期不实现超链接，仅保留 OSC 0/52/777/9 |
| 2027-01-02 | OSC 52 剪贴板写入兼容性 | https://github.com/ojroques/vim-oscyank | — | 多数终端支持 OSC 52，部分需开启权限 | 沿用现有实现 |
| 2027-01-02 | Emacs kill-ring / undo 语义 | https://www.gnu.org/software/emacs/manual/html_node/emacs/Kill-Ring.html | — | 连续删除累积为一条，yank-pop 轮换 | 实现 kill-ring 与 undo 栈 |
| 2027-01-02 | frecency 排序算法 | https://en.wikipedia.org/wiki/Frecency | — | Mozilla 提出的 frequency + recency 融合排序 | 用于文件补全排序（可选，本期以分数规则实现） |
| 2027-01-02 | fuzzy match 评分（fzf 思路） | https://github.com/junegunn/fzf | — | 连续匹配奖励、间隙惩罚、词边界奖励 | 实现 `fuzzy.rs` |
| 2027-01-02 | unified diff 语义 | https://www.gnu.org/software/diffutils/manual/html_node/Example-Unified.html | — | `@@` hunk 头、`+/-/ ` 前缀 | 已有 diff 卡片，补 hunk 内行号与背景 |

## 4. 外部 Agent 框架对比

| 框架/项目 | 版本/提交 | 架构与机制 | 依赖/组件 | 优势 | 代价/风险 | 对 OpenCreative 的适配性 |
|---|---|---|---|---|---|---|
| LangGraph | 0.2+ | 图状态机 + checkpoint | Python | 检查点与回放成熟 | 非 TUI，Python | 借鉴 checkpoint 语义（已由 Core 实现） |
| OpenAI Agents SDK | 0.1+ | Runner + tracing | Python | 事件与追踪模型清晰 | 非 TUI | 借鉴事件→投影分层（已有） |
| PydanticAI | 0.1+ | 类型化消息与工具 | Python | DTO 严格 | 非 TUI | 借鉴 DTO 严格性 |
| AgentScope | 1.0 | Agent + 消息总线 | Python | 多 Agent 编排 | 非 TUI | 仅编排参考 |
| Mastra | 0.1+ | 工作流 + 记忆 | TS | 记忆与工作流 | 非 TUI | 记忆面板参考（Core 已有 `memory.list`） |
| Semantic Kernel | 1.x | 插件 + 记忆 | C#/Py | 插件目录 | 非 TUI | 技能/插件面板参考 |

## 5. 理论基础、论文与标准映射

| 论文/标准/报告 | 作者/机构/年份 | 核心结论 | 落地映射 | 不适用边界 |
|---|---|---|---|---|
| Elm Architecture（Evan Czaplicki, 2012） | Elm 官方 | Model-View-Update 单向数据流 | 现有 `AppEvent -> update -> Effect` | 无 |
| Nielsen 10 Usability Heuristics（NN/g, 1994） | Nielsen | 可见状态、撤销确认、灵活高效加速器 | 状态栏可配置、二次确认、快捷键提示 | 视觉层级部分由终端限制 |
| CommonMark 0.31.2 | CommonMark | Markdown 规范 | 现有 pulldown-cmark 渲染 | 终端不支持图片 |
| POSIX `kill`/Emacs keybinding 约定 | FSF | Ctrl+K/U/W、Ctrl+Y、Ctrl+/ | kill-ring 与 undo 键位 | 需键位可覆盖 |
| Git `diff --unified` 格式 | git 文档 | hunk 头与上下文行 | diff 卡片 hunk 行号 | 不做语法级合并 |

## 6. 候选开源组件成熟度矩阵

| 候选 | 版本 | 许可证 | stars/生产采用 | 最近 release | 维护与安全 | 功能覆盖 | 测试/文档 | 适配性 | 结论 |
|---|---|---|---|---|---|---|---|---|---|
| pulldown-cmark | 0.13.6 | MIT | 高（大量 Rust 项目） | 活跃 | 无已知重大问题 | CommonMark + 表格/任务列表 | 完善 | 已采用 | 保持 |
| syntect | 5.3.0 | MIT | 高 | 活跃 | `default-fancy` 无 C 依赖 | 语法/主题高亮 | 完善 | 已采用 | 保持 |
| vt100 | 0.18.1 | MIT | 中高 | 稳定 | — | 终端屏幕解析 | 完善 | 已采用 | 保持 |
| lru | 0.19.2 | MIT | 高 | 活跃 | — | LRU 缓存 | 完善 | 已采用 | 保持 |
| unicode-segmentation / width | 1.14.0 / 0.2.3 | MIT/Apache-2.0 | 高 | 活跃 | — | 字素/宽度 | 完善 | 已采用 | 保持 |
| nucleo-matcher | 0.3 | MIT | 中高（helix 用） | 活跃 | — | 高性能模糊匹配 | 完善 | API 面向同步 &str | **不采用**：本项目规模小，自实现 60 行评分即可，避免新增依赖 |
| diffy | 0.4 | MIT | 中（codex 用） | 稳定 | — | diff 解析/patch | 完善 | 仅需着色渲染 | **不采用**：无需解析/应用补丁 |

## 7. 方案对比与推荐

### 7.1 备选方案

1. 方案 A（推荐）：**纯客户端体验补齐**——用既有 RPC 与本地状态实现 8 组能力，不动协议与 Core。
2. 方案 B：为消息级回溯新增 `session.messages.rewind` 协议方法。代价：需 Core/仓储/事件/迁移/契约测试全套改动。
3. 方案 C：引入 `nucleo-matcher` + `diffy` 等新依赖实现模糊匹配与 diff 解析。代价：依赖增加、收益有限。

### 7.2 推荐方案

- 推荐：方案 A。
- 理由：全部 8 组能力所需数据已由现有 RPC 提供（`session.messages`/`session.fork`/`session.update`/`session.checkpoint.*`/`goal.*`/`todo.list`/`task.*`/`cron.*`/`background.*`/`memory.*`/`prompt.*`/`skill.*`/`event_trigger.*`/`mcp.elicitation.*`/`permission.explain`/`runtime.cost`/`model.list`/`config.*`/`terminal.*`）；零协议改动即可完成。
- 默认选择：`/rewind` 仍走检查点（保留语义），新增**消息级**回溯编辑作为「从该用户消息重开分支」：`session.fork` + `SessionForkBoundary::BeforeMessage/ThroughMessage`，既满足 Codex backtrack 体验，又不新增协议。
- 放弃其他方案：方案 B 违反「不重复造轮子/不改协议」；方案 C 依赖收益不成比例。
- 自研边界：`fuzzy.rs`（评分）、`kill_ring.rs`、`undo.rs` 属终端输入编辑领域编排，无成熟 crate 直接适配 ratatui 输入框模型，故自研并配测试；其余全部复用既有组件。

### 7.3 落地清单（8 组）

1. **消息级回溯与分支**：`/backtrack`（Esc Esc 等价键位 `ctrl+[`）浏览历史用户消息 → Enter 以该消息为边界 `session.fork` 并把原文放回输入框；支持「仅对话」与「对话+文件（走检查点预览）」两种作用域选择。
2. **会话管理**：`/rename`（`session.update` 写 title）、会话选择器增强（搜索、相对时间、子代理标记、分叉来源标记，由 `parent_session_id`/`forked_from_session_id` 展示）。**不做 `/delete`**：协议无 `session.delete` 方法，按「不实现假功能」规则跳过。
3. **状态栏可配置**：`settings.json` 的 `status_line` 条目有序列表 + 别名映射 + 条件条目静默；`/statusline` 选择器带实时预览；条目目录：`connection`、`session-title`、`mode`、`agent`、`model`、`permission`、`controller`、`cwd`、`tokens`、`cost`、`inbox`、`todos`、`goal`、`background`、`subagents`、`vim`。
4. **导出与复制**：`/export [path]` 导出 Markdown（脱敏）、`/copy` 支持 `--code/--last/--all`；`/diff` 明确提示需服务端能力（不实现假功能）。
5. **目录浏览面板**：`/prompts`（`prompt.list` + `prompt.preview` 预览装配结果）、`/skills`（`skill.list` + `skill.load` 正文/资源）、`/memory`（`memory.list` 过滤 + `d` 删除）、`/triggers`（`event_trigger.list` + `d` 删除）、`/mcp`（`mcp.elicitation.list` + 接受/拒绝/取消）、`/tools`（按 `mode.list` 能力包 + `permission.explain` 解释）。
6. **审批增强**：审批浮层新增 `4/A`「始终允许」（`ApprovalDecision::AllowAlways`）与 `e` 调用 `permission.explain` 展示命中规则与原因；过期时间倒计时。
7. **输入框编辑体验**：undo 栈（`ctrl+/` 或 `ctrl+z`）、kill-ring（`ctrl+k`/`ctrl+u`/`ctrl+w` + `ctrl+y`）、按词移动（`alt+b`/`alt+f`）、模糊补全评分（命令/文件/技能）、frecency 文件排序、footer 快捷键提示行（按当前上下文渲染可用动作）。
8. **可见性**：侧栏与状态栏展示后台任务运行数、子代理数、Inbox 暂停原因；turn 结束通知已具备，补 turn 失败/审批待处理通知；`/notifications` 开关已在设置页。

## 8. 验收

- 每组能力有 reducer/键位/渲染测试；文件 ≤400 行；`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`、`cargo xtask check` 通过。
- 不新增协议方法（`packages/protocol/schema` 无变化，`cargo xtask schema --check` 通过）。

## 9. 实施结果与偏差（2027-01-01）

- 已按推荐方案 A 落地：`crates/oc-client/src/api/catalog_extra.rs` 补 10 个类型化封装（不新增协议方法，schema 不变）；`apps/tui` 新增 `catalog`/`commands_catalog`/`composer_edit`/`fuzzy`/`keys_backtrack`/`keys_catalog`/`keys_statusline`/`kill_ring`/`runtime_t4`/`status_line`/`undo` 等模块与 `ui/modal/` 浮层目录。决策记录见 ADR-0058。
- 状态栏实际条目为 21 项（原清单 16 项扩展加入 Cron/触发/记忆/技能/通知等），默认顺序 12 项；`/statusline` 选择器支持启用/停用/重排/恢复默认/保存。
- 回溯键位：提供 `/backtrack` 命令入口，未绑定 `ctrl+[`（部分终端将其识别为 Esc，冲突风险高）；`f` 分叉后联动检查点面板回退文件。
- `/notifications` 未单独作为命令提供（通知开关已在 `/settings` Local 标签中），保持单一入口。
- 会话选择器未显示相对时间（`Session` DTO 无更新时间字段，遵循不新增协议/不伪造数据）；显示当前/子代理/分叉标记与关键字过滤。
- `frecency` 文件排序未实施：仅在会话内做模糊评分，避免引入未经验证的持久化缓存格式。
- `/diff` 按“不实现假功能”提示未实现（`NoticeDiffUnsupported`）；`/delete` 因协议无 `session.delete` 不提供。
- 结构整改：`ui/overlay*.rs` 与 `app/overlay_state.rs` 全部删除，替换为 `ui/modal/` 与 `app/modal/`；命名规范写入 `AGENTS.md` §2 第 12 条与 `.claude/rules/00-structure.md`。
- 测试：`apps/tui/tests/t4_features.rs`（10 项）与 `t4_panels.rs`（10 项）；既有 `update`/`snapshot`/`i18n`/`t2_features`/`t3_features` 全绿，快照随底栏/状态栏布局更新。
