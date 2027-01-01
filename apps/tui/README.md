# Terminal UI（`oc-tui` / `opencreative-tui`）

状态：C0 + T1 + T2 + T3 + T4 已实现（2027-01-01）；设计见 `docs/design/48-TUI客户端架构与实施计划.md`，决策见 ADR-0056 / ADR-0057 / ADR-0058。

- 技术栈：Rust + `ratatui 0.30.2` + `crossterm 0.29.0` + `unicode-width`/`unicode-segmentation`；Markdown 用 `pulldown-cmark`，代码高亮用 `syntect` + `lru`，终端面板用 `vt100` + `base64`；开发测试使用 `insta` 快照 + ratatui `TestBackend`。
- 依赖方向：`apps/tui -> oc-client -> oc-protocol`，不依赖 `oc-core`，不包含 Agent 内核。
- 运行：`opencreative-tui [--lang zh-CN|en-US] [--theme dark|light|high-contrast] [--database PATH] [--endpoint ...]`；默认通过 `oc-client` 连接既有 Core 或自动拉起同目录 `opencreative-core serve`（随机 Token 经环境变量传递）。
- T1 能力：项目/会话加载与新建、会话切换、流式对话（文本/reasoning/工具卡片）、`stream_reset` 草稿复位、审批弹窗、提问表单（单选/多选/自定义/补充）、模型/模式/Agent 切换、权限模式循环、上下文压缩、`/` 命令、`@` 文件补全（`workspace.search_files`）、`$` 技能补全、中英文与 dark/light 主题、状态栏与转录 pager。
- T2 能力：
  - Inbox 面板（`/inbox`、`Ctrl+G`）：`↑↓` 选择、`e` 载入输入框编辑（提交走 `inbox.edit`）、`x` 取消、`s` steer、`Enter`/`!` 立即发送、`J/K` 重排、`r` 恢复；`Inbox*` 事件触发自动刷新。
  - 检查点与分叉：`/rewind`（list → preview → restore，可选全部/仅对话/取消）、`/checkpoint [label]`、`/fork [title]`、`/resume`。
  - 转录搜索/复制：`/search <q>`、`Ctrl+F`、`/copy`、`/copy code`（OSC 52）。
  - 会话面板：`/todo` `/tasks` `/goal [text|pause|resume|clear]` `/bg` `/cron` `/subagents`，侧栏底部徽标显示 Inbox/待办/目标/后台/子代理计数。
  - Markdown 助手消息、syntect 代码高亮（LRU 缓存）、工具结果 unified diff 着色。
  - 主题选择器 `/theme [dark|light|high-contrast]`；键位覆盖（设置页 Keymap 标签或 settings.json）；vim 输入模式（`/vim` 或设置，支持 Normal/Insert 与 `i/a/I/A/o/h/l/0/$/w/b/x/dd/D`）；权限规则页 `/rules`（`d` 删除选中规则并写回会话配置）。
- T3 能力：
  - 终端面板 `/terminal [cmd]`：多 tab（`Tab`/`↑` 切换、`n` 新建、`i`/`Enter` 进入输入模式、`Esc` 退出输入/关闭、`x` 终止、`r` 移除），tick 游标增量读取，`vt100` 解析屏幕；关闭面板不杀进程。
  - 设置页 `/settings`：Local（主题/语言/vim/减少动画/屏幕阅读器/通知/自动跟随/tick）、Core（`config.list` + 读取/编辑 JSON 值，用户作用域写入）、Keymap（编辑动作绑定）。
  - 终端集成：窗口标题（OSC 0，运行态 `●`）、桌面通知（完成时 OSC 777 / OSC 9 / BEL 按能力降级）、剪贴板（OSC 52）。
  - 无障碍：高对比主题、减少动画（冻结动画帧）、屏幕阅读器线性模式（无边框纯文本 `[prefix]` 逐行输出）。
  - 多模态：`/attach <path>` 读取本地文件（≤8 MiB）为 `MessageAttachment` 随消息/排队提交；内联图片按终端能力探测并降级为文本占位。
- T4 能力：
  - 输入编辑：撤销栈（`Ctrl+Z`/`Ctrl+/`，连续输入合并）、kill-ring（`Ctrl+K/U/W/Y` + `Alt+D/Backspace`）、行首尾（`Ctrl+A/E`）、按词移动（`Alt+B/F`）、模糊补全排序（命令/技能/文件）；底栏按上下文显示可用快捷键。
  - 可配置状态栏：`/statusline` 选择器（空格启用/停用、`J/K` 排序、`d` 恢复默认、Enter 保存），条目覆盖连接/会话/模式/Agent/模型/权限/控制权/用量/成本/队列/待办/目标/后台/子代理/Cron/触发/记忆/技能/通知/vim。
  - 消息级回溯：`/backtrack` 列出历史用户消息，Enter 以该消息为边界 `session.fork` 并把原文回填输入框；`f` 分叉后打开检查点面板回退文件。
  - 会话管理：`/rename`、`/sessions` 关键字过滤、选择器标记当前/子代理/分叉会话。
  - 导出：`/export [path]` 写 Markdown 文件（`spawn_blocking`、自动建父目录），无路径时走 OSC 52 复制；`/copy all` 复制整段转录；`/diff` 明确提示协议尚未提供，不伪造输出。
  - 目录面板：`/prompts`（预览装配）、`/skills`（正文/资源）、`/memory`（删除）、`/triggers`（删除）、`/mcp`（接受/拒绝/取消 elicitation）、`/tools`（权限解释）；`r` 刷新。
  - 审批增强：第 4 档「始终允许」、剩余时间倒计时、`e` 查看规则解释。
- 本地偏好：`~/.opencreative/tui/settings.json`（`theme`、`locale`、`vim_mode`、`reduced_motion`、`screen_reader`、`notifications`、`auto_follow`、`tick_ms`、`status_line`、`keymap` 覆盖表）；不写凭据。
- 默认键位：`palette=ctrl+p`、`transcript=ctrl+o`、`sidebar=ctrl+b`、`clear_notice=ctrl+l`、`search=ctrl+f`、`inbox=ctrl+g`、`settings=f2`、`theme=ctrl+t`、`checkpoints=ctrl+r`（可被 settings.json 的 `keymap` 覆盖）。
- 国际化：`src/i18n/` 为唯一文案来源——`text_table.rs` 由宏只生成 `Text` 枚举，`zh_cn.rs`/`en_us.rs` 是穷尽翻译表（漏翻无法编译）；`LocalizedText` 保存键与参数并在绘制时按当前 locale 渲染，副作用层无需持有语言。权限模式集中在 `PermissionMode` 枚举。
- 模块结构：浮层渲染集中在 `src/ui/modal/`（`dispatch.rs` 分发、`popup.rs` 几何与样式原语，`dialog/` `picker/` `panel/` `setting/` 一文件一浮层，另有 `question`/`terminal`/`statusline`/`backtrack`/`catalog`）；状态集中在 `src/app/modal/`（`Overlay`、`QuestionForm`、`PromptState`、面板类别、搜索结果）。`mod.rs` 只做装配与 re-export，禁止 `overlay_` 等泛前缀文件名。
- 测试：`tests/update.rs`（reducer/键位/审批/提问/冲突/补全）、`tests/snapshot.rs`（TestBackend + insta）、`tests/i18n.rs`（双语/占位符/权限模式）、`tests/t2_features.rs`（10 项）、`tests/t3_features.rs`（8 项）、`tests/t4_features.rs`（10 项）、`tests/t4_panels.rs`（10 项）。
