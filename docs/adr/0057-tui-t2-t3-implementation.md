# ADR-0057：TUI T2/T3 落地（设置/键位/vim、Markdown、终端、无障碍与附件）

- 状态：已接受（2027-01-01，T2 + T3 已实施）
- 关联设计：`docs/design/48-TUI客户端架构与实施计划.md`
- 关联 ADR：ADR-0056（C0 协议扩展与 `oc-client`）

## 背景

T1（主流程）完成后，T2 需要补齐 Inbox 队列、检查点/回退、转录搜索与复制、会话面板（Todo/Task/Goal/Cron/Background/Subagents）、Markdown/代码高亮/diff、主题与键位覆盖、vim 模式与权限规则页；T3 需要持久终端面板、设置页、终端标题/通知、减少动画、高对比/屏幕阅读器线性模式与多模态附件。上述能力必须全部接到既有 `oc-client` 类型化 RPC 与事件流，不出现“只有 UI 没有后端”的假功能。

## 决策

1. **本地偏好独立于配置中心**：`~/.opencreative/tui/settings.json` 保存纯客户端偏好（主题、语言、vim 模式、减少动画、屏幕阅读器线性模式、桌面通知、自动跟随、tick 间隔、键位覆盖），不写凭据；Core 可调参数仍走配置中心（`config.list/get/set`）。
2. **键位覆盖**：`app/keymap.rs` 以 `KeyAction` 枚举 + 默认绑定表统一定义；设置文件 `keymap` 覆盖项按动作名替换（非法键串回落默认）。默认表：`palette=ctrl+p`、`transcript=ctrl+o`、`sidebar=ctrl+b`、`clear_notice=ctrl+l`、`search=ctrl+f`、`inbox=ctrl+g`、`settings=f2`、`theme=ctrl+t`、`checkpoints=ctrl+r`。
3. **vim 模式**：`app/vim.rs` 实现 Normal/Insert 两态与 `i/a/I/A/o/h/l/0/$/w/b/x/dd/D` 子集，仅在 `vim_mode=true` 时接管输入框；Ctrl 组合键与浮层键位不拦截。
4. **浮层扩展**：新增 `Overlay::{Inbox, Checkpoints, CheckpointPreview, Search, Panel, ThemePicker, Rules, Settings, Terminal, TextOutput, Prompt}`；键位与渲染拆分为 `keys_extra/keys_panels/keys_settings` 与 `overlay_extra/overlay_settings/overlay_terminal`，避免单文件超限。
5. **Inbox**：面板支持编辑（载入输入框后走 `inbox.edit`）、取消、steer、立即发送、`J/K` 重排（`inbox.reorder`）与恢复（`inbox.resume`）；`dirty.inbox` 事件触发自动刷新。
6. **检查点与分叉**：`/rewind` 依次调用 `session.checkpoint.list → preview → restore`，确认页提供“全部恢复 / 仅对话 / 取消”；`/checkpoint [label]` 创建；`/fork [title]` 调用 `session.fork` 并打开新会话；`/resume` 复用会话选择器。
7. **转录搜索与复制**：`/search`/Ctrl+F 在转录条目上做大小写不敏感匹配，Enter 跳转到命中的条目行（`transcript_jump`）；`/copy` 通过 OSC 52 复制最近助手消息，`/copy code` 仅复制最后一个围栏代码块。
8. **面板与徽标**：`/todo` `/tasks` `/goal` `/bg` `/cron` `/subagents` 打开统一 `Panel` 浮层；`Subagents` 由 `session.list` 中 `parent_session_id` 过滤得到；侧栏底部显示 Inbox/待办/目标/后台/子代理徽标计数。
9. **Markdown 与高亮**：复用 `pulldown-cmark 0.13` 解析事件流输出 `ratatui::Line`；代码块用 `syntect 5`（`default-fancy`，无 C 依赖）高亮，结果进入容量 64 的 LRU 缓存；未知语言降级纯文本；工具结果若呈 unified diff 则按 `+/-/@@` 着色为 diff 卡片。
10. **权限规则页**：`/rules` 通过 `config.get(permission.rules, session)` 读取规则数组，`d` 删除选中规则并以会话作用域 `config.set` 写回；写入成功后由 `ConfigApplied` 事件触发重新加载。
11. **终端面板**：`/terminal [cmd]` 打开持久终端面板（Core 持有 PTY，关闭面板不杀进程，`x` 才调用 `terminal.kill`）；`vt100` 解析增量输出（base64 解码后喂入解析器），tick 时以游标 `terminal.read` 拉取，输入模式把按键编码（字符、Ctrl 组合、方向/功能键）通过 `terminal.write` 转发，Esc 退出输入模式；面板尺寸同步 `terminal.resize`。
12. **设置页**：Local/Core/Keymap 三个标签；Local 切换主题/语言/vim/减少动画/屏幕阅读器/通知/自动跟随/tick 并持久化；Core 列出 `config.list` 定义，Enter 读取有效值并在 `Prompt` 编辑（JSON 解析失败按字符串处理），以用户作用域 `config.set` 写入；`is_secret_ref` 定义仅显示引用键并标注锁定。
13. **终端集成与无障碍**：`app/osc.rs` 生成 OSC 0 标题（含运行态 `●`）、OSC 52 剪贴板、OSC 777/OSC 9/BEL 降级通知（按 `WT_SESSION`/`TERM_PROGRAM`/`TERM` 探测）；`ReducedMotion` 冻结动画帧；`HighContrast` 主题色板；`screen_reader=true` 切换为无边框线性纯文本渲染（`ui/screen_reader.rs`）。
14. **附件**：`/attach <path>` 由 `runtime_terminal` 在 `spawn_blocking` 中读取文件（8 MiB 上限）、按扩展名推断 MIME 并 base64 编码为 `MessageAttachment`；`submit_turn`/`enqueue_inbox`/`inbox.edit` 透传附件；输入框标题显示附件数量。
15. **文案表拆分**：`Text` 枚举由 `text_keys!` 生成，`zh_cn.rs`/`en_us.rs` 为穷尽 match，新增键漏翻会编译失败；文件拆分后单文件均在 400 行内。

## 备选方案

- 把本地偏好写入配置中心：会把纯客户端 UI 设置与服务端配置混在一起，且每次切换都要 RPC；保留本地 JSON 文件。
- 自写 Markdown 解析 / 语法高亮：重复造轮子；直接复用成熟的 `pulldown-cmark` + `syntect`。
- 自写终端模拟：`vt100` 已被 Core 验证用于 PTY 查询应答；TUI 复用同一 crate 解析屏幕。
- 以 BEL 作为唯一通知：Windows Terminal / iTerm2 / WezTerm 支持更丰富的 OSC；按能力探测降级更完整。
- 在 `Effect` 枚举内继续追加 T2/T3 变体：会使单文件超限且膨胀核心枚举；新增 `EffectExt` 子枚举并由 `runtime_extra`/`runtime_terminal` 分派。

## 后果

- 正面：T2/T3 清单全部接入真实 RPC；新增 18 个 reducer/渲染/键位测试覆盖队列、检查点、搜索复制、面板、设置、终端、OSC、线性模式、附件与 Markdown。
- 约束：终端输出按 `vt100` 纯文本渲染（不保留全部颜色）；内联图片仅做能力探测与文本占位降级；`/diff` 仍待 `workspace.git_diff` 设计。
