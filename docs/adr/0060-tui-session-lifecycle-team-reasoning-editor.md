# ADR-0060：TUI 会话生命周期、团队花名册、推理强度、外部编辑器与草稿暂存

- 状态：已接受（2027-01-02，已实施）
- 关联设计：`docs/design/48-TUI客户端架构与实施计划.md`
- 关联 ADR：ADR-0056、ADR-0058、ADR-0059
- 关联调研：`docs/research/20270102-tui-full-parity-research.md`

## 背景

全量对标调研（§6.11）登记了一批需要协议/仓储前置的缺口：`session.delete`/`session.archive`、`/cd`、Team 面板、Hooks 写管理、模型 reasoning effort/变体、`/editor`、草稿 stash。本轮按“完成全部前置条件 → 完成缺项”的要求一次性补齐可行部分。

## 决策

1. **会话生命周期（协议 + 仓储 + TUI）**
   - 协议：新增 `session.archive { session_id, client_id, lease_epoch, archived }` 与 `session.delete { session_id, client_id, lease_epoch }`，均要求 controller 有效租约；`session.list` 返回未删除会话并附带 `archived_session_ids`（`SessionListResult` 新字段，`#[serde(default)]`）。
   - 数据库：`sessions` 基线新增 `archived`/`deleted` 布尔列（默认 false）；仓储新增 `archive_session`、`delete_session`、`archived_session_ids`，`get_session`/`list_sessions`/`session_count` 过滤已删除会话；软删除保留全部审计事件。
   - 事件：新增 `EventKind::SessionArchived`/`SessionDeleted`（映射器与摘要投影同步），`session.archive`/`session.delete` 同事务追加事件。
   - 工作目录：`session.update` 新增 `cwd`，处理器校验存在且为目录并用 `spawn_blocking` 规范化后写入，同时写入 `SessionUpdated` 事件。
   - TUI：`/cd [path]`（无参打开输入浮层）、`/pwd`、`/archive`（按当前归档状态切换）、`/delete`（`Overlay::DeleteConfirm`，仅 `y/Y` 触发）、会话选择器显示 `[已归档]` 标记；`AppEvent::SessionsLoaded` 携带归档集合。
2. **团队花名册（协议 + Core + TUI）**
   - 新增只读 `team.roster { session_id }` → `{ name, lead_session_id, members: TeamMemberDto[] }` 与 `capabilities::TEAM_ROSTER`；Core 直接复用 `Harness.team.roster`，无团队时返回可读错误。
   - TUI `/team` 打开既有 `Panel`（新增 `PanelKind::Team`），Enter 打开成员会话；侧栏/状态栏新增 `Team` 条目（21→22 项），无数据静默。
3. **推理强度**
   - 配置：`harness.reasoning_effort`（空/minimal/low/medium/high/xhigh），种子化与校验；解析进 `HarnessSettings.reasoning_effort`，随 `ChatRequest.reasoning_effort` 下发。
   - Provider：OpenAI Chat 发送顶层 `reasoning_effort`；OpenAI Responses 发送 `reasoning: { effort }`；为空不发送字段；Anthropic 暂不映射（thinking 预算语义不同，保留后续）。
   - TUI：`/effort [档位|clear]` 写会话作用域 `config.set`，`clear` 走 `config.unset` 并持久化本地设置；无参时显示当前档位。
4. **外部编辑器（`/editor` 与 `Alt+E`）**
   - `EffectExt::OpenEditor { initial }` 由主循环特判：恢复终端（退出 alt-screen/raw）→ `spawn_blocking` 运行 `$VISUAL`/`$EDITOR`（平台回退 `notepad`/`vi`）编辑临时 Markdown 草稿 → 恢复 alt-screen/raw 并把内容写回输入框。
   - 命令解析支持单引号/双引号包裹参数；`/editor` 用于空白起稿（输入框内容已被命令占用），`Alt+E` 编辑当前草稿（`KeyAction::Editor`）。
5. **草稿暂存**：slash 命令会消耗输入框内容，因此保存通过快捷动作 `Alt+S`（`KeyAction::Stash`）完成：输入框非空时以自动名 `stash-N` 写入本地 `settings.json` 的 `stashes` 并清空输入框，输入为空时恢复最近草稿；`/stash`（或 `/stash pop`）恢复最近草稿，`/stash <name>` 恢复指定名称草稿。不保存附件与凭据。
6. **Hooks 写管理**：`/hooks` 浮层支持 `↑↓/j k` 选择与 Enter/e 编辑（复用 `PromptPurpose::EditConfigValue` 写用户作用域配置），`ConfigApplied` 检测 `hooks.*` 前缀后重新拉取；读到失败回落定义默认值。
7. **命令别名与命令面**：新增 `teammates→team` 等别名；`/pwd` 为独立命令（不再映射到 `/status`）。
8. **i18n**：翻译表按 `shell`/`features` 领域拆分为 `zh_cn/` 与 `en_us/` 目录，`Text::ALL` 覆盖测试保证每个键双语非空；删除 28 个全仓未引用的文案键，新增键控制在 400 行上限内。

## 备选方案

- 硬删除会话（物理删除事件）：违反“事件与审计只追加”不变量；采用软删除 + 查询过滤。
- archive/delete 不要求 controller：任意客户端可删除他人正在使用的会话，风险过高；保留租约校验。
- 推理强度走 `provider.*` 全局键：与 `/effort` 的会话级覆盖冲突，且 TUI 设置会话作用域不生效；统一为 `harness.reasoning_effort` 一条链路。
- 把 `/editor` 做成 `$EDITOR` 常驻子进程：跨平台终端控制复杂；采用“挂起 → 运行 → 恢复”的一次性调用。
- 为 `/stash` 持久化单独建表：属于纯客户端输入草稿，写入 `settings.json` 足够且不污染 Core 数据库。
- 让 `Alt+E` 复用 `Ctrl+E`（行尾）：已占用；选 `alt+e` 并纳入可覆盖 keymap。

## 后果

- 正面：会话可归档/软删除/切换工作目录；Team 面板与状态栏可见；`/effort` 打通到 Provider wire；`/editor`、`/stash`、`/hooks` 编辑可用；i18n 拆分后仍有新增文案空间。
- 约束：`/cd` 只改会话工作区根目录，不提供 `--add-dir` 多根目录（需策略与路径解析改造，另行设计）；归档会话仍可被 `session.get` 读取，仅列表标记且界面以 `[已归档]` 展示；`/delete` 为软删除，数据仍保留在 SQLite（仅隐藏并保留审计）；Anthropic 推理强度未映射。
- 测试：`crates/oc-core/tests/session_lifecycle.rs`、`crates/oc-core/tests/provider_reasoning_effort.rs`、`apps/tui/tests/t5_parity.rs`（11 项）、`apps/tui/tests/t6_lifecycle.rs`（6 项）；`cargo xtask check` 全绿。
