# ADR-0059：`workspace.git_diff` 协议与 TUI 诊断/用量/上下文/计划命令

- 状态：已接受（2027-01-02，已实施）
- 关联设计：`docs/design/48-TUI客户端架构与实施计划.md`
- 关联 ADR：ADR-0056（C0）、ADR-0058（T4）
- 关联调研：`docs/research/20270102-tui-full-parity-research.md`

## 背景

对照 Codex / OpenCode / Claude Code 的 TUI 命令面与 `/goal` 要求，OpenCreative TUI 仍缺：

1. `/diff`：此前只在协议缺能力时提示“未实现”，无法查看工作区未提交改动。
2. `/doctor`、`/usage`、`/cost`、`/context`：状态栏只有摘要，没有可展开的诊断、账单与上下文统计。
3. `/plan`：权限模式已有 `plan`，但缺少与 Codex/Claude Code 对齐的直接命令入口（需循环 `/permissions`）。
4. `/init`、`/review`：Codex/Claude Code 的初始化与改动审查命令缺失。
5. `/hooks`：Hook 配置已在配置中心（`hooks.*`），TUI 无法查看。

## 决策

1. **新增只读协议方法 `workspace.git_diff`**：
   - 参数：`{ session_id, path?: string }`（路径必须是会话工作目录内相对路径，拒绝绝对路径与 `..`）。
   - 结果：`{ root, diff, untracked: string[], truncated: boolean }`。
   - `diff` 为相对 `HEAD`（无提交时为空树 `4b825dc642cb6eb9a060e54bf8d69288fbee4904`）的统一 diff，同时覆盖暂存与未暂存；`untracked` 来自 `git ls-files --others --exclude-standard`；输出上限 512 KiB，截断后 `truncated=true`。
   - 能力常量 `capabilities::WORKSPACE_GIT_DIFF = "workspace.git_diff"`，并补齐 Core `SUPPORTED_CAPABILITIES` 中此前遗漏的 `workspace.search_files` / `terminal.sessions` / `event_trigger.manage`（与客户端声明保持一致）。
   - `PROTOCOL_VERSION` 保持 `0.1.0`（开发期固定，破坏性变更直接更新 schema 与全部调用方）。
2. **Git 执行安全基线（对齐 Codex `get_git_diff.rs`）**：
   - 固定参数 `diff --no-color --no-ext-diff --no-textconv --submodule=short --ignore-submodules=dirty --no-renames`，不执行外部 diff driver/textconv，不递归子模块差异。
   - 环境变量 `GIT_TERMINAL_PROMPT=0`、`GIT_ASKPASS=""`、`GIT_ALLOW_PROTOCOL=""`；stdin 关闭；`kill_on_drop`；超时取配置中心 `tools.command_timeout_ms`，不新增配置键。
   - 置于 `oc-core/src/harness/workspace_diff/`（port + Git CLI 适配器 + 路径校验 + 错误类型），通过 `Harness.workspace_differ` 注入；RPC 处理器在 `rpc/handlers/workspace.rs`，仅做参数/会话解析与错误映射。
3. **`client` 类型化封装**：`CoreClient::git_diff(session_id, path)`；同步 `CLIENT_CAPABILITIES`。
4. **TUI `/diff [path]`**：命令发出 `EffectExt::LoadGitDiff`；`AppEvent::GitDiffLoaded` 打开 `Overlay::Diff(DiffView)`；`ui/modal/diff.rs` 复用 `ui::diff::line_style` 着色、按显示宽度截断、支持滚动/翻页/首尾跳转/Esc 关闭；无改动、非 Git 仓库、截断均有明确提示。
5. **诊断/用量/上下文命令**：
   - `/doctor`：`runtime.health` → `Overlay::Health`（连接状态、客户端、协议版本、Core 状态、数据库、会话数、沙箱与执行环境）。
   - `/usage` `/cost`：`runtime.cost(session_id?)` → `Overlay::Usage`（作用域、请求数、输入/输出/缓存 token、累计成本（micro-USD 转 USD，4 位小数）、定价覆盖、分模型明细）。
   - `/context`：`session.summary` + `config.get("harness.context_window_tokens")` → `Overlay::Context`（会话、工作目录、模型、模型声明窗口（来自模型目录）、配置窗口、回合/工具/压缩/恢复/子代理计数、事件水位）。只展示真实数据，不估算伪造的 token 占用。
6. **`/plan [off|default]`**：把会话权限模式切到 `plan`（或恢复 `default`），写会话作用域 `config.set(permission.mode)`，复用既有配置与事件链。
7. **`/init` `/review [补充指令]`**：构造本地化指令作为普通用户消息提交（空闲 `SubmitTurn`、忙碌 `EnqueueInbox`、只读拒绝），由 Agent Loop 使用既有文件工具写 `AGENTS.md` 或执行审查；不直接写文件、不绕过审批与审计。
8. **`/hooks`**：`config.list(category="hooks")` 逐项 `config.get` 解析生效值（读取失败回落定义默认值）→ `Overlay::Hooks` 只读列表。
9. **i18n**：新增诊断/用量/上下文/Hook 相关键全部进入 `text_table.rs` + `zh_cn.rs` + `en_us.rs` 三表；删除不再使用的 `NoticeDiffUnsupported`。
10. **协议 Schema**：`ProtocolSchema` 补入 `workspace.search_files` 与 `workspace.git_diff` DTO（此前 schema 未收录工作区查询 DTO），重新生成 `packages/protocol/schema/protocol.schema.json`。
11. **`/timeline`（OpenCode 对标）**：新增 `Overlay::Timeline { selected }` 与 `ui/modal/timeline.rs`，按转录条目列出角色与摘要（复用既有 `Reader*` 角色标签与 `TranscriptTitle`/`SearchHint`/`ReaderEmpty`），`j/k` 或方向键移动、Enter 以条目下标设置 `transcript_jump` 跳转、Esc/q 关闭；不新增 i18n 键。
12. **命令别名（对齐 OpenCode/Codex 常见别名）**：`app/commands.rs` 增加 `COMMAND_ALIASES` 与 `canonical()`：`continue→resume`、`checkpoints→rewind`、`exit→quit`、`themes→theme`、`models→model`、`mcps→mcp`、`stats→usage`、`agents→subagents`；`execute_command` 与 `find` 先归一化，命令面板与帮助仍只列规范名。

## 备选方案

- TUI 直接调用 `git`：违反“TUI 只依赖 `oc-protocol`/`oc-client`、Core 是唯一 IO 边界”，Windows/远程不一致；拒绝。
- 新增配置键 `workspace.git_diff_timeout_ms`：可复用 `tools.command_timeout_ms` 且不引入额外迁移/校验成本；本轮复用，后续如需要再拆分。
- `/context` 用启发式估算上下文占用：违反“不伪造数据”；只显示真实摘要与窗口配置。
- `/init` `/review` 直接写文件/启子进程：绕过权限与审计；拒绝。
- `session.delete` / `session.archive` / `/cd` / Team 面板：需要新增协议与仓储，本轮不做并在研究中登记。

## 后果

- 正面：`/diff` 具备真实数据源与安全基线；7 类命令（`/doctor` `/usage` `/cost` `/context` `/plan` `/init` `/review` `/hooks`）接入真实 RPC/Agent 链路；协议 schema 覆盖工作区查询 DTO。
- 约束：`diff` 只反映相对 `HEAD` 的已跟踪文件变化与未跟踪列表，不包含已暂存与未暂存之间的差异拆分；超 512 KiB 截断；`untracked` 不含忽略文件。
- 测试：`oc-core/tests/workspace_git_diff.rs`（参数校验、非 Git 目录、真实仓库含 path 过滤的 ignored 用例）；`apps/tui/tests/t5_parity.rs`（10 项，含时间线与别名）；既有 TUI 测试全绿。
