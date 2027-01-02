# 48 TUI 客户端架构与实施计划（C0 前置 + T1/T2/T3）

- 状态：C0、T1、T2、T3 已全部实施并验证（2027-01-01）；落地细节见 ADR-0057
- 关联调研：`docs/research/20270101-tui-deep-research.md`、`docs/research/20270101-client-readiness-tui-desktop.md`

## 1. 目标与非目标

**目标**
1. 交付纯 Rust TUI 薄客户端 `opencreative-tui`（crate `apps/tui`，包名 `oc-tui`），只依赖 `oc-protocol`/`oc-client`，不依赖 `oc-core`。
2. 先完成 C0：补齐客户端 SDK 与最小协议缺口（类型化客户端、自动重连/游标续订/desync、Core 启动器、controller 接管、`session.update`、`workspace.search_files`、能力常量、共享事件投影/契约测试）。
3. 再按 T1/T2/T3 逐步实现 Codex/OpenCode/Claude Code 级 TUI 功能子集，每阶段可独立验收、独立提交。

**非目标（MVP 不做）**
- 云账号/登录、语音、Pets、Remote Control、云任务、插件市场；Codex 的 70+ slash 命令与 70+ 子模块不照搬。
- 内联历史插入（`insert_history`）与复杂终端回滚策略：MVP 使用 alt-screen 全屏 + 转录 overlay。
- 图片内联缩略图（iTerm2/kitty/Ghostty 协议）：T3 按终端能力降级；桌面端与 UI 原型相关实现不在本设计内。
- 不支持不存在的服务端能力（缺 RPC 的功能只在协议补齐后上线，不在 TUI 层伪造）。

## 2. 总体架构

```text
apps/tui (bin: opencreative-tui)
  ├── app/        main 事件循环、AppState 所有权、Effect 执行、帧调度
  ├── input/      crossterm EventStream 适配、键位上下文、补全触发
  ├── ui/         纯渲染：screens/ + widgets/（ratatui）
  ├── render/     markdown → Lines、syntect 高亮、diff、宽度/换行
  ├── theme/      语义色 token + dark/light 调色板
  └── i18n/       zh-CN（默认）/ en-US key 表
        │
        ▼
oc-client (CoreClient / EventStream / Controller / Launch / projection)
        │
        ▼
oc-protocol (DTO / methods / capabilities / TransientEvent / EventKind)
```

依赖方向：`apps/tui -> oc-client -> oc-protocol`，禁止引入 `oc-core` 依赖或复制 Core 业务规则。

### 2.1 运行时模型（参考 Codex `AppEvent` + Elm Architecture）

- **单一 UI 所有者**：`AppState` 只由主循环线程（单 Tokio 任务）持有；渲染与 reducer 不持有锁、不跨 `.await` 持有 `std::sync::Mutex`。
- **单向数据流**：`UiEvent -> reduce(&mut AppState, UiEvent) -> Vec<Effect>`；`Effect` 由 `EffectRunner` 异步执行并把结果再投递为 `UiEvent::RpcResult`。
- **事件来源**：
  1. 终端输入：`crossterm::event::EventStream` → `UiEvent::Key/Resize/Paste/Focus`；
  2. Core 实时事件：`oc-client::EventStream` → `UiEvent::Persistent(Event)` / `UiEvent::Delta(TransientEventNotification)` / `UiEvent::Desync`；
  3. 异步 RPC 结果：`UiEvent::RpcResult { tag, result }`；
  4. 定时器：`UiEvent::Tick`（重连状态、spinner、节流刷新）。
- **帧调度**：`FrameRequester` + 最小帧间隔（默认 `TUI_MIN_FRAME_INTERVAL_MS = 16`，可按设置调整）合并高频 delta；绘制使用 `crossterm::SynchronizedUpdate` 包裹（终端的 DEC 2026 同步更新），draw 前后隐藏/恢复光标。
- **终端恢复**：`TerminalGuard` 在 Drop/panic hook 中关闭 raw mode、退出 alt-screen、关闭 bracketed paste/mouse/focus capture、恢复光标（防止崩溃后终端损坏）。

### 2.2 事件投影（C0 共享 reducer，TUI/未来客户端复用）

C0 在 `oc-client` 提供纯数据投影模块（不依赖 ratatui），语义与 OpenCode `solid/data.ts` 的“live/reloaded”合并、Codex 事件驱动的转录模型一致：

```rust
/// 持久事件 + 瞬时增量 + 快照重载的统一客户端事件。
pub enum ClientEvent {
    Persistent(Event),            // 持久事件（按 seq 递增）
    Delta(TransientEventNotification),
    Desync { session_id: String, after_seq: u64 },
    Resynced { session_id: String, snapshot_seq: u64 },
}

/// 会话级 UI 投影状态（TUI 与未来客户端共用规则）。
pub struct SessionProjection {
    pub session: Session,
    pub last_seq: u64,
    pub transcript: Vec<TranscriptItem>,
    pub streaming: Option<StreamingDraft>,
    pub approvals: Vec<ApprovalRequest>,
    pub questions: Vec<PendingQuestion>,
    pub inbox: Vec<InboxItem>,
    pub todos: Vec<TodoItem>,
    pub goal: Option<SessionGoal>,
    pub connection: ConnectionPhase,
}
impl SessionProjection {
    pub fn apply(&mut self, event: ClientEvent) -> ProjectionDirty;
}
```

关键规则：
- **幂等/有序**：持久事件按 `seq` 去重，`seq <= last_seq` 丢弃；`event.delta` 按 turn 内 `seq` 排序，跨 turn 忽略旧 run/turn。
- **流式草稿**：`ModelTextDelta`/`ModelReasoningDelta`/`ToolCallDelta` 写入 `StreamingDraft`；`StreamReset{reason}` 清空草稿；`AssistantMessage` 持久化到达时以持久消息替换草稿；`TurnCompleted/Failed/Cancelled` 终结当前草稿。
- **审批/提问**：`ApprovalRequested`/`QuestionRequested` 加入待处理列表，`ApprovalResolved`/`QuestionResolved` 移除；同时支持 `approval.list`/`question.list` 在重连/快照时对账。
- **desync 恢复**：收到 `event.desync` 或 `event.list` 返回 `requires_snapshot=true` 时，丢弃流式草稿与本地乐观项，依次执行 `session.get` + `event.list(after_seq=0 或最近检查点)` 重建 `SessionProjection`，再恢复 `event.subscribe(after_seq=last_seq)`。
- **重连**：连接断开后指数退避（1s→2s→4s→…上限 15s，可配置）重连 + `initialize`（同一 client_id）+ 重新 `event.subscribe(after_seq=last_seq)`；重连期间 UI 显示 `Reconnecting` 状态并禁用提交。

### 2.3 控制器租约（C0 封装）

- 客户端以稳定 `client_id`（例如 `tui-<uuid>` 持久化于本地 TUI 设置，重启保持同一 ID）在打开会话时 `session.controller.claim`。
- 冲突（`leased=false`，返回当前 `controller`）：UI 弹出冲突对话框，提供：
  1. **接管控制权**：调用 `session.controller.transfer { from_client_id=当前持有者, to_client_id=本客户端, lease_epoch=当前 epoch }`，成功后更新本地 epoch 并继续；
  2. **只读查看**：不提交 turn/审批，只订阅事件；
  3. **取消**。
- 退出/切换会话时 `session.controller.release`；进程崩溃遗留租约由下次启动的“接管”流程处理（无需服务端 TTL 改造）。

## 3. C0：客户端 SDK 与协议前置（实施在 T1 之前）

### 3.1 `oc-protocol` 增补（`PROTOCOL_VERSION` 保持 `0.1.0`）

1. 能力常量：`capabilities::{TERMINAL_SESSIONS="terminal.sessions", EVENT_TRIGGER_MANAGE="event_trigger.manage", WORKSPACE_SEARCH="workspace.search_files"}`；`LocalClient`/`CoreClient` initialize 能力列表按需声明。
2. `session.update`：`SessionUpdateParams { session_id, client_id, lease_epoch, title: Option<String>, mode: Option<String>, agent_profile: Option<String>, clear_agent_profile: bool }` → `SessionUpdateResult { session: Session }`；仅 controller 有效 epoch 可调用；校验 mode 合法与 profile 存在；仓储更新 `sessions.title/mode/agent_profile/updated_at_ms`，事务内追加 `EventKind::SessionUpdated`（新增事件类型与 payload `{title,mode,agent_profile}`），并广播给事件订阅者。
3. `workspace.search_files`：`WorkspaceSearchParams { session_id, query, limit: Option<u32> }` → `WorkspaceSearchResult { files: Vec<WorkspaceFileMatch { path, name, score }> }`。Core 按会话 `cwd`（含 worktree 覆盖）使用既有 `ignore` + `globset` 遍历，跳过 `.git` 与越界路径，返回相对路径（最多 200 条，默认 50）；查询为空返回最近文件/根目录文件（按 mtime 或字典序，具体在实施设计中确定并测试）。
4. `session.messages`：`SessionIdParams` → `SessionMessagesResult { messages: Vec<MessageNode> }`，读取会话活动时间线的持久化消息历史（用于打开/恢复会话、desync 重建与工具结果回显）；会话不存在返回 NOT_FOUND。
5. `EventKind::SessionUpdated` 进入持久事件流；schema 重新生成（`cargo xtask schema`），`packages/protocol/schema/protocol.schema.json` 同步。
6. 客户端配置键常量：`oc_protocol::config_keys::{HARNESS_DEFAULT_MODEL, PERMISSION_MODE}`，供客户端避免魔法字符串（与 Core 配置常量保持一致）。

### 3.2 `oc-client` 重构与扩展（依赖仍仅 `oc-protocol`）

```text
crates/oc-client/src/
  lib.rs            re-exports CoreClient / CoreLaunchOptions / ClientEvent / SessionProjection
  transport.rs      现有 LocalClient（全双工行帧、请求 id 关联、通知广播）
  client.rs         CoreClient：initialize + 类型化 RPC 方法
  events.rs         订阅管理、游标、重连、desync 判定、ClientEvent 分发
  controller.rs     claim/ensure/takeover/release + client_id 持久化辅助
  launch.rs         启动/发现 Core 二进制、随机 Token、健康探测、退出回收
  projection.rs     SessionProjection 与纯 reducer（见 §2.2）
```

`CoreClient` 类型化方法（C0/T1 必需）：`connect`、`connect_or_launch`、`health`、`add_project/list_projects`、`create_session/get_session/list_sessions/fork_session/update_session`、`subscribe_session`、`claim_controller/ensure_controller/takeover_controller/release_controller`、`submit_turn/cancel_turn`、`list_approvals/respond_approval`、`list_questions/respond_question`、`list_models/list_modes/list_agents`、`list_skills/load_skill`、`list_inbox/enqueue/edit/cancel/steer/reorder/send_now/resume`、`search_files`、`compact_session`、`config_list/config_get/config_set`、`session_cost`、`terminal_*`（T3 用）、通用 `call` 兜底。

`oc-client::launch` 设计：
- `CoreLaunchOptions { database: Option<PathBuf>, endpoint: Option<String>, core_binary: Option<PathBuf>, model: Option<String>, base_url: Option<String>, startup_timeout_ms: u64 }`（默认值来自常量/配置，禁止魔法值）。
- 默认数据库路径复用 `~/.opencreative/`（与 Core `default_app_data_dir` 一致）；默认 endpoint 与 Core CLI 约定一致（Windows 命名管道名带目录哈希 / Unix socket 路径）。
- 生成随机 Token（UUID v4 组合），只通过子进程环境变量 `OPENCREATIVE_TOKEN` 传递；**不写入命令行参数、日志、错误信息**；Core 已支持 `OPENCREATIVE_TOKEN` 环境变量（clap `env`）。
- 启动 `opencreative-core serve --database <path> --endpoint <endpoint> [--model ...] [--base-url ...]`，轮询 `runtime.health`/连接直到就绪（超时可配置），失败时终止子进程并返回脱敏错误。
- Drop/退出时先释放 controller、关闭连接，再优雅/强制终止子进程（不允许孤儿 Core）；若连接的是既有 Core 则不拥有其生命周期。

### 3.3 C0 测试与验收

- `oc-protocol`：新 DTO 序列化往返/schema 漂移检查。
- `oc-core`：`session.update`（controller 校验、mode/agent 校验、`SessionUpdated` 事件、并发 epoch 拒绝）；`workspace.search_files`（查询/限制/隐藏/越界/不存在会话、gitignore 行为）；RPC 往返。
- `oc-client`：纯 reducer 单测（事件序列→投影、delta 合并、`StreamReset`、desync 重载、重复 seq 幂等）；启动器单测（fake binary/超时/退出清理/Token 不泄漏）；重连逻辑用 fake duplex transport 测试续订游标。
- `oc-core` 契约测试（使用 dev-dependency `oc-client`）：真实 CoreService + IPC 服务端 → `CoreClient` 类型化调用、订阅、重连后 `after_seq` 续传、`event.desync` 快照重建。

## 4. TUI 信息架构与交互（T1–T3）

### 4.1 主界面布局（alt-screen）

```text
┌─ Sidebar (28–34 cols, Ctrl+B 折叠) ─┬─ Transcript (flex, 可滚动/搜索) ───────────────┐
│ Projects / Sessions (当前高亮)        │ 用户消息 / 助手消息 / reasoning / 工具调用卡片    │
│ + New Session                        │ 压缩摘要 / 系统通知 / 审批与提问状态徽标          │
│ 活动会话: mode · agent · 控制权徽标     │ 流式草稿（文本/reasoning/tool 参数）             │
├──────────────────────────────────────┴──────────────────────────────────────────────┤
│ Composer（多行自适应，最多 8 行；`/` 命令、`@` 文件、`$` 技能补全浮层）                 │
├─────────────────────────────────────────────────────────────────────────────────────┤
│ Status line: 连接状态 · 模型 · 模式/Agent · cwd/分支 · context 用量 · 成本 · 队列数     │
└─────────────────────────────────────────────────────────────────────────────────────┘
```

- 转录滚动：`PgUp/PgDn`、`Ctrl+U/Ctrl+D`、鼠标滚轮（可选）；底部粘性仅当用户位于底部时自动跟随新内容。
- Overlay 层（模态）：
  - Command palette（`Ctrl+P`）：搜索/执行动作（slash 命令 UI 化）；
  - Session picker（`/sessions`、启动参数 `--continue`/`--session <id>`），显示标题/模式/时间/消息数；
  - Model / Mode / Agent picker（`/model` `/mode` `/agent`；模型切换通过 `config.set` 的 session 作用域写 `harness.default_model`；mode/agent 调用 `session.update`）；
  - Transcript pager（`Ctrl+O`，只读全文/复制友好模式）；
  - Approval modal（风险等级、参数摘要、规则说明 `permission.explain`、选项：允许一次/本会话允许/拒绝/永久规则 T2）；
  - Question form（单选/多选/自定义答案/补充答案）；
  - Todo/Task/Goal/Cron/Background/Subagents 面板（T2）；
  - Terminal panel（T3，`terminal.*` 增量游标）；
  - Settings/Theme/Keymap/Help 弹窗（T3）。

### 4.2 默认键位（可配置，TUI 键位表集中定义）

| 上下文 | 按键 | 动作 |
|---|---|---|
| 全局 | `Ctrl+P` | 命令面板 |
| 全局 | `Ctrl+O` | 转录 pager |
| 全局 | `Ctrl+B` | 折叠/展开侧栏 |
| 全局 | `Ctrl+R` | 历史消息/输入搜索（T2） |
| 全局 | `Ctrl+L` | 重绘（清屏） |
| 全局 | `Ctrl+C` | 输入非空：清空输入；空：取消当前 turn（若运行）/再次退出 |
| 全局 | `Ctrl+D` | 空输入时退出（释放 controller/终止自启 Core） |
| 全局 | `Ctrl+T` | Todo/Task 面板（T2） |
| 全局 | `Ctrl+G` | Goal 面板（T2） |
| 输入框 | `Enter` | 提交（turn.submit / 队列规则见下） |
| 输入框 | `Shift+Enter`（终端不支持时 `Alt+Enter`/`Ctrl+J`） | 插入换行 |
| 输入框 | `Esc` | 关闭补全/浮层；否则取消运行中 turn（`turn.cancel`） |
| 输入框 | `Tab` | 接受补全（`/` 命令、`@` 文件、`$` 技能） |
| 输入框 | `↑` / `↓` | 历史输入（空输入时）/ 补全选择（补全打开时） |
| 输入框 | `Ctrl+V` / 终端粘贴 | 多行粘贴（bracketed paste 事件合并） |
| 输入框 | `Shift+Tab` | 循环会话权限模式（`config.set` session 作用域 `permission.mode`，T2） |
| 审批弹窗 | `1/Y`、`2/S`、`3/N`、`Esc` | 允许一次 / 本会话允许 / 拒绝 / 关闭（提交拒绝需明确确认，防误触） |
| 弹窗列表 | `↑↓/jk`、`Enter`、`Esc`、`/` 过滤 | 选择/确认/关闭/过滤 |

> 提交语义（T1）：空闲时 `turn.submit`；运行中默认进入 Inbox 排队（`session.inbox.enqueue`），提供“steer/立即发送”快捷动作（T2），避免 UI 层并发启动第二个 turn。

### 4.3 功能分期

**T1（MVP 主流程）**
- 连接/自启 Core、`initialize`、controller 获取/接管/释放、重连状态显示。
- 项目列表 + 会话列表/新建/切换（`project.*`、`session.list/create/get`）。
- 会话流式对话：`turn.submit`、`event.subscribe`、`event.delta`（文本/reasoning/tool 参数）、`stream_reset`、`turn.cancel`、`AssistantMessage/TurnCompleted/Failed/Cancelled` 落盘对账。
- 工具调用卡片（名称/参数摘要/状态：运行中/成功/失败/取消；结果截断预览）。
- 审批弹窗（`approval.list/respond` + `ApprovalRequested/Resolved` 事件对账、`permission.explain` 说明）。
- 提问表单（`question.list/respond` + 事件对账）。
- 模型选择（`model.list` + `config.set` session 作用域）与模式/Agent 选择（`mode.list`/`agent.list` + `session.update`）。
- Composer：多行输入、历史、bracketed paste、`/` 命令补全（内置核心命令）、`@` 文件补全（`workspace.search_files`）、`$` 技能补全（`skill.list`）。
- 核心 slash 命令：`/help` `/new` `/sessions` `/model` `/mode` `/agent` `/permissions`（查看/切换 mode）`/compact` `/status` `/clear` `/quit`；`/resume` `/fork` `/rewind` 放 T2。
- 状态栏：连接状态、模型、模式/Agent、cwd、controller 状态、上下文/用量（`runtime.cost` 或事件 usage，按可用数据）。
- 中英文文案 + dark/light 语义主题（基础 token，可在配置中切换）。

**T2（效率与对标增强）**
- Inbox 队列面板/编辑/取消/重排/steer/send_now；运行中消息排队与提醒。
- 检查点 `/rewind`（`session.checkpoint.list/preview/restore`）与会话 `/fork`、`/resume`。
- 转录搜索/跳转、历史会话 picker、消息复制（文本/代码块）。
- Todo/Task/Goal/Cron/Background/Subagents 面板与侧栏徽标；`/goal`、`/tasks`、`/bg`、`/cron` 命令。
- Markdown 完整渲染 + syntect 代码高亮 + diff 卡片（工具参数/结果 diff；`/diff` 待 `workspace.git_diff` 设计）。
- 主题选择器、键位覆盖（本地 TUI 设置 + 文档化默认表）、vim 模式（输入框，T2 末或 T3）。
- 审批规则页（`permission.rules` 配置读写）与权限模式循环。

**T3（终端、设置与无障碍）**
- 终端面板：`terminal.spawn/write/read/resize/kill` 游标增量渲染；多终端 tab；守护进程模式（`--pty-daemon-endpoint`）可选。
- 设置页：`config.list/get/set` + 本地 TUI 偏好（主题/语言/键位/帧率/自动跟随）；凭据只显示 `credential:` 引用。
- 终端标题/进度、桌面通知（终端 OSC 与平台能力降级）、减少动画、高对比/屏幕阅读器友好模式（线性文本输出）。
- 图片粘贴/附件（`MessageAttachment`）与可选内联图片缩略图（按终端能力探测降级）。

## 5. 渲染与输入技术方案

- **Markdown**：`pulldown-cmark 0.13` 解析事件流 → 自研 `render/markdown.rs` 输出 `ratatui::text::{Line, Span}`；支持标题/粗斜体/行内代码/代码块/列表/引用/链接/表格（T2）；不引入 Web HTML 渲染。
- **高亮**：`syntect 5` + `two-face 0.5`，按代码块语言缓存高亮结果（LRU，容量配置化）；未知语言降级纯文本。
- **宽度与换行**：统一 `render/width.rs`：`unicode-width`（CJK/全角，ambigous 明确策略）+ `unicode-segmentation`（grapheme/emoji ZWJ）+ `unicode-linebreak`/`unicode-bidi` 负责换行与双向文本；所有截断/对齐/光标定位必须经该模块，附中英混排/Emoji 快照测试。
- **输入框**：优先 `ratatui-textarea 0.9.5`（实施前 `cargo tree` 校验与 ratatui 0.30 兼容）；若不兼容，实现独立 `ui/widgets/textarea.rs`（自持 Vec<Line> 与光标/选区/粘贴队列/vim 模式，不复制第三方源码）。输入框必须支持 bracketed paste 合并、多行、CJK 光标宽度、补全浮层（命令/文件/技能）与历史。
- **终端能力探测**：`terminal.rs` 检测 Windows Terminal/ConPTY、TERM、COLORTERM、tmux、kitty/iTerm2、支持 OSC 8 超链接/同步输出等；能力不足时降级（无颜色降级、Shift+Enter 不支持则用 Ctrl+J、无 mouse 则纯键盘）。
- **剪贴板**：T1 依赖终端 bracketed paste（不直接读系统剪贴板）；T2/T3 如需系统剪贴板/图片粘贴，评估 `arboard 3.7` 或 Codex 平台分包策略（平台验证后引入）。
- **异常与恢复**：panic hook 恢复终端；RPC 错误以 Toast/状态栏呈现并写入本地 TUI 日志（`~/.opencreative/tui/`，默认不含消息正文与 Token）；Core 断开自动重连，自启 Core 崩溃时提示重启/重新拉起。

## 6. 影响矩阵（C0 + T1 首批）

| 位置 | 变更 |
|---|---|
| `crates/oc-protocol/src/types/session.rs`、`types/workspace.rs`(新)、`types/event.rs`、`lib.rs` | `session.update`、`workspace.search_files` DTO/方法常量/能力常量/`EventKind::SessionUpdated` |
| `crates/oc-core/src/domain/repositories/mod.rs`、`infrastructure/persistence/repositories/session.rs` | `SessionRepository::update_session`（标题/mode/agent_profile + 事件同事务） |
| `crates/oc-core/src/rpc/handlers/session.rs`、`handlers/workspace.rs`(新)、`rpc/dispatch.rs`、`handlers/mod.rs` | 新 RPC 处理器与分发；`session.update` controller 校验 |
| `crates/oc-core/src/harness/workspace_search.rs`(新) | 复用 `ignore`/`globset` 的文件搜索领域辅助（会话 cwd/worktree 解析） |
| `crates/oc-client/src/{lib,transport,client,events,controller,launch,projection}.rs` | 类型化客户端、重连/desync、controller、启动器、共享投影 |
| `crates/oc-core/tests/client_contract.rs`(新)、`crates/oc-client/src/testing/*` 或 tests | 契约/重连/启动器/投影测试 |
| `apps/tui/`（新 workspace member，`oc-tui`，bin `opencreative-tui`） | TUI 实现（T1 起）；`Cargo.toml` workspace members/default-members 增加 |
| `packages/protocol/schema/protocol.schema.json` | `cargo xtask schema` 重新生成 |
| 文档 | 新 ADR（`session.update`/`workspace.search_files` 公共契约与客户端边界）、`docs/standards/agent-verified-components.md` 增补 TUI 组件实证 |

> 实施补充：实际落地时新增了 `session.messages`（历史消息读取）与 `config_keys` 常量模块，见 ADR-0056；C0 契约测试位于 `crates/oc-cli/tests/client_contract.rs`（真实 Core 二进制 + IPC + 事件流 + controller 接管）。

无数据库基线变更（`session.update` 复用既有 `sessions` 列；`SessionUpdated` 只是新增事件类型，SQLite `events.kind` 为文本列）。

## 7. 测试策略

1. **纯逻辑单测**：`oc-client::projection` reducer（持久事件序列、delta 合并、`StreamReset`、desync 重载、重复 seq、turn 边界）；`oc-client::controller` 状态机；`oc-client::launch` 参数/Token 脱敏/退出清理。
2. **契约测试**（`oc-core/tests`，dev-dependency `oc-client`）：真实 `CoreService` + IPC 服务端 + `CoreClient`（类型化调用、事件游标、重连续传、desync、controller 接管、`session.update`、`workspace.search_files`）。
3. **TUI 快照测试**：`TestBackend` + `insta 1.49`（`apps/tui/tests/snapshots/`）覆盖主界面/侧栏/转录/工具卡片/审批弹窗/提问表单/命令面板/模型模式选择器/空态/错误态/中英混排/窄终端；CJK/Emoji/长行截断必须有用例。
4. **TUI reducer 测试**：`apps/tui/tests/reducer.rs` 以 fake `ClientEvent` 驱动 `AppState`，断言 Effect 产生与状态迁移（不触网）。
5. **PTY 冒烟（可选/本地脚本）**：`portable-pty` 启动 `opencreative-tui` + fake/真实 Core，验证启动、输入、退出终端恢复；CI 仅跑不依赖外部服务/模型的用例。
6. **门禁**：每阶段 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --offline -- -D warnings`、`cargo test --workspace`、`cargo xtask schema --check`、`cargo xtask check`。

## 8. 验收标准

**C0 验收**
- `oc-client` 提供类型化 `CoreClient`、`EventStream`（重连/续订/desync）、`CoreLaunchOptions` 启动器、controller 封装与 `SessionProjection`；契约测试覆盖断线重连续传、desync 重载、Token 不泄漏、退出无孤儿进程。
- `session.update` 与 `workspace.search_files` 经 RPC/事件/仓储/测试/文档完整上线；schema 同步；无旧兼容分支。

**T1 验收**
- 真实 Core 下可完成：启动/连接 → 选项目/建会话 → 流式对话（文本/reasoning/工具卡片）→ 审批 → 提问 → 取消 → 切换模型/模式 → `@`/`$`/`/` 补全 → 退出释放控制权且无孤儿 Core。
- 快照覆盖所有 T1 屏幕与中英混排；reducer 单测覆盖 `stream_reset`、desync、重连。

**T2/T3 验收**
- 按 §4.3 功能清单逐项验收；每项对应 RPC/事件接线与测试；不出现“仅有 UI 无后端能力”的假功能。

## 9. 风险与待确认

1. **终端差异**：Windows Terminal/ConPTY、VS Code 终端、tmux、macOS Terminal 的键位（Shift+Enter）、鼠标、同步输出支持不同；需能力探测与降级（测试矩阵至少覆盖 Windows Terminal 与 macOS Terminal 模拟）。
2. **alt-screen 回滚**：MVP 无终端历史滚动，用户依赖 `Ctrl+O` pager；T2 评估 raw/scrollback 模式。
3. **协议新增影响**：`EventKind::SessionUpdated` 与 `session.update`/`workspace.search_files` 需在 ADR 记录并影响 schema；不修改 `PROTOCOL_VERSION`（开发期固定 0.1.0）。
4. **TUI 本地偏好配置**：主题/语言/键位/帧率/TUI 日志目录等本地设置与配置中心（`config.*`）边界需在 ADR 明确（建议：服务端可调参数走配置中心；纯客户端 UI 偏好存 `~/.opencreative/tui/settings.json`，凭据不落该文件）。
5. **待用户确认**：本设计（尤其 C0 的 `session.update`/`workspace.search_files` 协议新增与 T1 范围）审核通过后按阶段实施与提交；若希望调整范围（例如 T1 是否包含 `/fork`、是否先不做 `workspace.search_files` 而改用本地文件扫描），需在实施前确认。

## 10. T2/T3 实施补充（2027-01-01）

- 受控的本地设置：`~/.opencreative/tui/settings.json`（主题/语言/vim/减少动画/线性模式/通知/自动跟随/tick/键位覆盖），不与配置中心混用。
- 新增浮层：Inbox 队列（编辑/取消/steer/立即发送/重排/恢复）、检查点（`/rewind` 列表→预览→恢复）、转录搜索（`/search`、Ctrl+F）、会话面板（`/todo` `/tasks` `/goal` `/bg` `/cron` `/subagents`）、主题选择器（`/theme`）、权限规则页（`/rules`）、设置页（`/settings`，Local/Core/Keymap）、终端面板（`/terminal`）与文本输出查看器。
- 新命令：`/inbox` `/rewind` `/checkpoint` `/fork` `/resume` `/search` `/copy [code]` `/todo` `/tasks` `/goal [text|pause|resume|clear]` `/bg` `/cron` `/subagents` `/rules` `/settings` `/terminal [cmd]` `/attach <path>` `/vim`。
- 渲染：Markdown（`pulldown-cmark`）+ 代码高亮（`syntect` + LRU 缓存）+ diff 卡片；`vt100` 驱动终端面板；`screen_reader` 线性模式与 `HighContrast` 主题；OSC 0 标题/OSC 52 剪贴板/OSC 777/9/BEL 通知降级；`/attach` 读取文件为 base64 附件随消息提交。
- 键位默认表：`palette=ctrl+p`、`transcript=ctrl+o`、`sidebar=ctrl+b`、`clear_notice=ctrl+l`、`search=ctrl+f`、`inbox=ctrl+g`、`settings=f2`、`theme=ctrl+t`、`checkpoints=ctrl+r`（可在设置页 Keymap 标签或 settings.json 覆盖）。
- 测试：`tests/t2_features.rs`（10 项）与 `tests/t3_features.rs`（8 项）覆盖队列、检查点、搜索复制、面板、主题、规则、vim、键位覆盖、终端生命周期与输入转发、设置页、OSC、窗口标题、减少动画/线性模式、附件与 Markdown/diff。
- 未覆盖/已知约束：终端输出为 vt100 纯文本渲染（不保留全部颜色）；内联图片仅能力探测并降级为文本；`/diff` 待 `workspace.git_diff` 设计；权限规则页当前提供读取与删除（新增复杂规则通过设置页或命令写入 JSON）。

## 11. T4 实施补充（2027-01-01）

- 目标：在不动协议与 Core 的前提下，补齐与 Claude Code / Codex / OpenCode 的交互差距，并把 T2/T3 遗留的泛前缀文件结构整改为按职责命名的模态目录。决策见 ADR-0058，调研见 `docs/research/20270102-tui-t4-parity-research.md`。
- 新增/增强命令：`/backtrack`（消息级回溯分叉）、`/statusline`（状态栏条目编排）、`/rename`、`/export [path]`、`/prompts` `/skills` `/memory` `/triggers` `/mcp` `/tools`；`/copy all`；`/sessions` 支持输入关键字过滤；`/diff` 明确提示未实现。
- 输入编辑：`app/undo.rs` 撤销栈、`app/kill_ring.rs` kill-ring、`app/composer_edit.rs` 编辑动作、`app/fuzzy.rs` 模糊评分（命令/技能/文件补全统一使用）；键位 `Ctrl+K/U/W/Y/Z/A/E`、`Alt+B/F/D/Y/Backspace`。
- 状态栏：`app/status_line.rs` 定义 21 项条目、默认顺序与别名；`settings.json` 新增 `status_line` 字段；`ui/status_bar.rs` 按显示宽度裁剪，`ui/status_items.rs` 无数据静默。
- 回溯与导出：`/backtrack` 通过 `session.fork`（`BeforeMessage`）分叉并把原文回填输入框，`f` 分叉后联动检查点面板回退文件；`/export` 写文件走 `spawn_blocking`。
- 目录面板：统一 `Overlay::Catalog`，支持提示词预览、技能正文、记忆/触发删除、MCP elicitation 响应、权限解释查看与刷新。
- 审批：新增 `4/A` 始终允许、过期倒计时与 `e` 规则解释（`permission.explain`）。
- 模态目录结构：UI 侧 `apps/tui/src/ui/modal/{dispatch,popup,dialog/*,picker/*,panel/*,setting/*,question,terminal,statusline,backtrack,catalog}.rs`，状态侧 `apps/tui/src/app/modal/{state,question,prompt,panel,search}.rs`；移除全部 `overlay_*` 文件与 `app/overlay_state.rs`，无兼容别名。命名规则已写入 `AGENTS.md` §2 第 12 条。
- 测试：`tests/t4_features.rs`（10 项：撤销合并、kill-ring/yank、CJK 编辑、模糊排序、状态栏解析/渲染/选择器/转义、目录加载、通知开关）与 `tests/t4_panels.rs`（10 项：回溯分叉/空态/带文件打开检查点、重命名、导出、`/copy all`/`/diff`、目录面板刷新、记忆删除/详情、审批始终允许与解释、会话过滤）。
- 未覆盖：`/diff`（待 `workspace.git_diff`）、`/delete`（协议无 `session.delete`）、目录面板的批量编辑（保持查看/删除/响应）。

## 12. T5 对标补充（2027-01-02）

- 目标：按 `docs/research/20270102-tui-full-parity-research.md` 补齐命令面与只读查询数据面。决策见 ADR-0059。
- 协议与 Core：新增只读 `workspace.git_diff`（`{session_id, path?}` → `{root, diff, untracked, truncated}`）；Git 参数固定禁外部 diff/textconv/子模块递归，禁交互与网络环境变量，超时取 `tools.command_timeout_ms`，输出 512 KiB 截断；`Harness.workspace_differ` 注入；Schema 收录工作区查询 DTO 并重新生成。
- 客户端：`CoreClient::git_diff`；能力列表同步 `workspace.git_diff`。
- 新命令：`/diff [path]`、`/doctor`、`/usage`、`/cost`、`/context`、`/plan [off|default]`、`/init`、`/review [instructions]`、`/hooks`、`/timeline`。
- 命令别名：`continue→resume`、`checkpoints→rewind`、`exit→quit`、`themes→theme`、`models→model`、`mcps→mcp`、`stats→usage`、`agents→subagents`（命令面板与帮助只展示规范名）。
- 新浮层：`Overlay::Diff`（`ui/modal/diff.rs`，复用 unified diff 着色、滚动/翻页/首尾/Esc）、`Overlay::Health`、`Overlay::Usage`、`Overlay::Context`、`Overlay::Hooks`（只读信息浮层统一 `Esc/q/Enter` 关闭）、`Overlay::Timeline`（`ui/modal/timeline.rs`，Enter 跳转转录条目）。
- 语义边界：`/init` 与 `/review` 以普通用户消息提交（忙碌入队、只读拒绝），由 Agent Loop 执行；`/context` 只展示 `session.summary` 与模型/配置窗口，不估算伪造 token；`/hooks` 读取 `hooks.*` 配置定义与生效值。
- 测试：`crates/oc-core/tests/workspace_git_diff.rs`、`apps/tui/tests/t5_parity.rs`（10 项）。
- 仍未覆盖（需协议/仓储前置）：`session.delete`/`session.archive`、`/cd` 与 `--add-dir`、Team/Hooks 写管理、模型 reasoning effort/变体、`/undo`、`/editor`、草稿 stash。

## 13. T6 补齐（2027-01-02）

- 目标：完成调研清单中剩余需要协议/仓储前置的可行项。决策见 ADR-0060。
- 会话生命周期：`session.archive`/`session.delete`（controller 校验、软删除保留审计事件）、`session.list.archived_session_ids`、`session.update.cwd`（校验并规范化目录）；新事件 `SessionArchived`/`SessionDeleted`。TUI 新增 `/cd [path]`、`/pwd`、`/archive`（按当前归档态切换）、`/delete`（`Overlay::DeleteConfirm`，仅 `y/Y` 确认）；会话选择器显示 `[已归档]` 标记。
- 团队：`team.roster` 只读 RPC 与 `TEAM_ROSTER` 能力；TUI `/team` 打开 `PanelKind::Team` 面板，Enter 打开成员会话；状态栏新增 `team` 条目（共 22 项）。
- 推理强度：新增 `harness.reasoning_effort` 配置（空/minimal/low/medium/high/xhigh，种子化校验），经 `ChatRequest.reasoning_effort` 下发：OpenAI Chat → 顶层 `reasoning_effort`，OpenAI Responses → `reasoning.effort`；`/effort [档位|clear]` 写会话作用域配置；无参显示当前档位。
- 外部编辑器：`/editor`（空白起稿）与 `Alt+E`（编辑当前草稿）触发 `EffectExt::OpenEditor`，主循环挂起终端运行 `$VISUAL`/`$EDITOR`（回退 `notepad`/`vi`）编辑临时草稿后恢复并回填输入框。
- 草稿暂存：`Alt+S` 保存当前输入为自动命名草稿（或输入为空时恢复最近草稿）；`/stash`/`/stash pop` 恢复最近草稿，`/stash <name>` 恢复指定草稿；持久化在本地 `settings.json` 的 `stashes`。
- Hooks 编辑：`/hooks` 支持选择与 Enter/e 编辑（写用户作用域配置），`ConfigApplied` 对 `hooks.*` 自动重新加载。
- 文案与结构：翻译表按 `shell`/`features` 拆分目录（`zh_cn/`、`en_us/`），`Text::ALL` 覆盖测试；删除未引用键；新增 `/pwd` 独立命令与 `teammates→team` 别名。
- 测试：`crates/oc-core/tests/session_lifecycle.rs`、`crates/oc-core/tests/provider_reasoning_effort.rs`、`apps/tui/tests/t5_parity.rs`（11 项）、`apps/tui/tests/t6_lifecycle.rs`（6 项）。
- 仍未覆盖（已评估，需单独设计）：`--add-dir` 多根工作区（需策略/路径解析改造）、终端图片缩略图（需终端图形协议与图片解码能力）、内联历史渲染（需放弃 alt-screen 模式）、Anthropic thinking 预算映射、`/undo`（`/rewind` 已覆盖语义）。

## 14. T7 全量差距对齐（2027-01-03）

- 目标：按 `docs/research/20270102-tui-t7-full-parity-research.md` 对齐 Claude Code / OpenCode / Codex 的 TUI 核心工作流。决策见 ADR-0061。
- T7.1：`StepEnded` 增加 cache read/write tokens；`SessionSummary` 与客户端 `SessionProjection` 折叠真实上下文与累计用量，`/context` 与状态栏 `context` 展示真实值；Anthropic `reasoning_effort` 映射为 adaptive thinking + `output_config.effort`，`count_tokens` 剥离推理字段。
- T7.2：`workspace.git_diff` 拆分 `staged`/`unstaged`/`untracked`，TUI diff 支持分面切换与文件跳转；新增只读 `worktree.list` 与 `/worktrees` 面板，Enter 通过 `session.update.cwd` 切换 worktree。
- T7.3：`Session.additional_dirs` 全链路（协议/JSON 列/事件/创建/更新/分叉/子代理继承）；`resolve_workspace_path`、PolicyInput 护栏、`@file` 解析和系统提示词共享同一授权根；TUI 支持 `--add-dir`、`/add-dir`、`/dirs`，取得 controller 后合并 CLI 目录。
- T7.4：会话标签（持久化 `open_tabs`、标签栏、`Ctrl+PageUp/PageDown`、`Alt+1..9`、`/tab`）、按会话自动草稿恢复（tick 节流、提交/清空删除）、`Ctrl+R` 历史搜索（检查点改绑 `Alt+R`）、命令分类与 MRU、`@` 文件 frecency、`/keymap` `/raw` `/ps` `/stop`（确认后终止本会话后台/终端任务）。
- 测试：`crates/oc-core/tests/{session_additional_dirs,workspace_additional_dirs,worktree_rpc,workspace_git_diff}.rs`、`crates/oc-core/src/testing/workspace_roots.rs`、`apps/tui/tests/{t7_diff,t7_worktree,t7_roots,t7_productivity,t7_tabs}.rs` 与全量 `cargo xtask check`。
- 后续单列：终端图像缩略图（Sixel/Kitty/iTerm2/Unicode 探测与截图测试）、`!` shell 模式与 `/btw` 侧线程（需协议与审计设计）、内联 scrollback 与多仓库 diff tabs。

## 15. T8 剩余差距对齐（2027-01-03）

- 目标：按 `docs/research/20270103-tui-t8-residual-parity-research.md` 完成 T7 后续单列的五项能力，保持协议/Core/Client/TUI 全链路与安全边界。决策见 ADR-0062。
- T8.1 多仓库 Diff：`workspace.git_diff` 返回 `repositories[]` 与 `skipped[]`；Core 汇总主 cwd 与 `additional_dirs` 授权仓库并去重/并发查询；TUI `/diff` 支持 `[`/`]` 仓库切换、分面切换、文件跳转与跳过提示。
- T8.2 `!` Shell：新增 `session.shell` / `session.shell.cancel`、Harness `UserShell` 端口与配置 `shell.*`；Core 通过统一 `ToolExecutor` 执行 `run_command`，复用策略/审批/执行环境/结果治理，持久化 `ToolCallCompleted`；TUI 支持 `!cmd`、运行中拒绝并发、Esc 取消、输出浮层与复制。
- T8.3 `/btw` 侧问：新增 `session.btw`、`SideQuestionService` 与配置 `side_question.*`；复用上下文与压缩摘要、隐藏工具、不写消息/事件，记录 `side_question` 账单；TUI 独立回答浮层支持滚动、复制与关闭。
- T8.4 图片预览：引入 `ratatui-image 12.0.0` + `image 0.25.10`；启动时探测终端图形能力失败回退 halfblocks；`/preview [N]` 支持多图循环切换、大小/格式/内存限额与 EXIF 方向修正。
- T8.5 内联 scrollback：新增 `--inline`，使用 ratatui `Viewport::Inline` 与 `insert_before` 将稳定转录前缀写入终端原生历史，viewport 保留未提交项与流式输出；内联模式恢复终端时不发送 `LeaveAlternateScreen`。
- 测试：`crates/oc-core/tests/{workspace_git_diff,session_shell,session_btw}.rs`、`apps/tui/tests/{t7_diff,t8_shell,t8_btw,t8_image,t8_inline}.rs` 与全量 `cargo xtask check`。
