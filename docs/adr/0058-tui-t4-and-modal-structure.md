# ADR-0058：TUI T4 能力（回溯/目录/状态栏/审批增强）与模态模块结构整改

- 状态：已接受（2027-01-01，T4 已实施）
- 关联设计：`docs/design/48-TUI客户端架构与实施计划.md`
- 关联 ADR：ADR-0056（C0 协议与 `oc-client`）、ADR-0057（T2/T3）
- 关联调研：`docs/research/20270102-tui-t4-parity-research.md`

## 背景

T3 完成后，TUI 与 Claude Code / Codex / OpenCode 仍有四类可感知差距：

1. 输入框只有基础光标移动，缺少撤销栈、kill-ring/yank、词级移动与模糊补全排序。
2. 状态栏内容写死，无法按用户偏好增删与排序。
3. 消息级回溯只能通过检查点整体回退，缺少「选一条用户消息 → 从该消息前分叉」的能力；转录也无法导出为文件。
4. 提示词模板、技能、长期记忆、事件触发、MCP elicitation、工具与权限解释在服务端已具备，但 TUI 没有入口，用户必须离开终端查配置或调 RPC。

同时，T2/T3 阶段为规避单文件超限，产生了 `ui/overlay_extra.rs`、`ui/overlay_settings.rs`、`app/overlay_state.rs` 这类按「补丁批次」而非业务职责命名的文件：它们把五个以上不相关浮层塞进一个文件，且前缀 `overlay_` 只描述历史批次，无法从文件名判断职责，违反 `AGENTS.md` §2「一文件一组件、按职责/业务命名」。

## 决策

1. **不新增协议方法**：T4 全部能力复用既有 RPC（`prompt.list/preview`、`memory.list/delete`、`skill.load`、`event_trigger.list/delete`、`mcp.elicitation.list/respond`、`permission.explain`、`session.fork`），`oc-client` 只补类型化封装（`crates/oc-client/src/api/catalog_extra.rs`）；`PROTOCOL_VERSION` 保持 `0.1.0`，schema 不变。
2. **输入编辑模型**：`app/undo.rs` 保存 clone-on-push 撤销栈（连续输入合并为一步）；`app/kill_ring.rs` 实现 Emacs kill-ring（容量 32、`yank`/`yank-pop`）；`app/composer_edit.rs` 提供 `undo`/`kill_to_line_end`/`kill_to_line_start`/`kill_word_backward`/`delete_word_forward`/`yank`/`yank_pop`。键位：`Ctrl+K/U/W/Y`、`Ctrl+Z`/`Ctrl+/` 撤销、`Ctrl+A/E`、`Alt+B/F/D/Y`、`Alt+Backspace`。字符下标与字节下标换算集中在 `app/fuzzy.rs` 与 composer 内，CJK/Emoji 编辑必须有测试。
3. **补全排序**：`app/fuzzy.rs` 为连续命中加权、间隙惩罚、词边界奖励；命令/技能/文件补全统一走 `fuzzy_filter`，替换原先 `starts_with`/`contains` 判定。
4. **状态栏可配置**：`app/status_line.rs` 定义 `StatusItem` 21 项、默认顺序（12 项）、别名表与解析/归一化；`status_line: Vec<String>` 写入本地 `settings.json`；`/statusline` 打开选择器（空格启用/停用、`J/K` 排序、`d` 恢复默认、Enter 保存）。`ui/status_bar.rs` 按显示宽度裁剪，`ui/status_items.rs` 每项仅在有数据时渲染。
5. **消息级回溯用 fork 而非破坏性回退**：`/backtrack` 列出用户消息；Enter 调用 `session.fork`（`SessionForkBoundary::BeforeMessage`）生成新会话并把原文回填输入框；带 `files` 目标时同时打开检查点面板提示回退文件。理由：fork 可保留原会话与全部历史，与 Claude Code/Codex 的「回到某条消息」体验一致且可撤销。
6. **转录导出**：`/export [path]` 生成 Markdown；未给路径时复制到剪贴板（OSC 52）。所有文件写入走 `spawn_blocking`，自动创建父目录，导出内容不包含凭据（只来自转录投影）。
7. **目录面板只读 + 显式操作**：`/prompts` `/skills` `/memory` `/triggers` `/mcp` `/tools` 使用统一 `Overlay::Catalog`，Enter 查看详情（模板预览、技能正文、权限解释），`d` 删除记忆/触发规则，`a/x/c` 响应 MCP elicitation，`r` 刷新；不提供未经验证的批量写入。`/rename` 复用 `session.update`。
8. **审批增强**：审批浮层增加第 4 档「始终允许」（`AllowAlways`）、剩余有效时间倒计时与 `e` 触发的规则解释（`permission.explain` 结果回填 `Overlay::Approval.explain`）；只读态拒绝审批动作。
9. **明确不做假功能**：`/diff` 在协议缺少 `workspace.git_diff` 前只提示未实现（i18n `NoticeDiffUnsupported`），不伪造 diff 输出；`/delete` 因协议无 `session.delete` 不提供。
10. **模态目录整改（结构）**：
    - UI 侧收敛为 `apps/tui/src/ui/modal/`：`dispatch.rs`（唯一分发入口）、`popup.rs`（几何/边框/选中样式原语）、`dialog/`（`help`/`transcript`/`approval`/`conflict`）、`picker/`（`command`/`session`/`model`/`mode`+`shared`）、`panel/`（`inbox`/`checkpoints`/`search`/`panels`）、`setting/`（`theme`/`rules`/`settings`/`form`/`text_output`）、`question`/`terminal`/`statusline`/`backtrack`/`catalog` 单文件。
    - 状态侧收敛为 `apps/tui/src/app/modal/`：`state.rs`（`Overlay` 枚举）、`question.rs`、`prompt.rs`、`panel.rs`（`PanelKind`/`CatalogKind`/`SettingsTab`）、`search.rs`；`app/state.rs` 继续重导出，调用方只需改路径。
    - 移除 `ui/overlay*.rs` 与 `app/overlay_state.rs`，不留兼容别名；`mod.rs` 只做 `mod` 声明与 re-export。
11. **命名规范固化**：`AGENTS.md` §2 第 12 条与 `.claude/rules/00-structure.md` 明确：拆分文件/目录按职责或业务命名，禁止 `overlay_`、`common_`、`extra`、`misc`、`utils`、`helper` 等泛前缀；同类组件收入领域目录。
12. **i18n 补齐**：新增 `CheckpointActionRestoreAll/ConversationOnly/Cancel`、`CheckpointTodosChanged`、`RulesModeLine` 等键，全部进三表（`text_table.rs` + `zh_cn.rs` + `en_us.rs`），不再在渲染层写英文字面量。

## 备选方案

- **引入独立协议方法做「回溯」**：需要 Core 支持截断历史，破坏事件溯源只追加不变量；fork 已满足需求，放弃。
- **用 `std::fs` 直接在 async 任务写导出文件**：会阻塞 Tokio 工作线程；改 `spawn_blocking`。
- **把状态类型继续留在单文件 `modal_state.rs`**：318 行虽在限值内，但与 UI 侧拆分不同构，且 `QuestionForm`/`PromptState` 带编辑逻辑，后续必然再拆；一次到位为目录。
- **保留 `overlay_state` re-export 兼容**：违反开发期零兼容规则，删除。
- **让 `/diff` 调用 `git diff` 子进程**：绕过统一执行环境与策略审批，且协议未定义；不实现。

## 后果

- 正面：T4 能力全部接真实 RPC；UI 与状态两侧按同一领域结构对齐，任一浮层可在文件名定位；`/statusline` 可配置状态栏；回溯分叉与导出可用；`AGENTS.md` 命名条款可阻止泛前缀再次出现。
- 约束：`/diff` 仍待 `workspace.git_diff`；目录面板只做查看与显式删除/响应，没有批量编辑；模态目录重构后测试与文档中的旧路径引用需一次性更新（已完成）。
- 测试：`apps/tui/tests/t4_features.rs`（10 项）与 `apps/tui/tests/t4_panels.rs`（10 项）；既有 `update`/`snapshot`/`i18n`/`t2_features`/`t3_features` 全绿，快照已更新底栏/状态栏布局。
