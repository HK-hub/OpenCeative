# ADR-0062：TUI T8 多仓库 Diff、Shell 模式、/btw、图像预览与内联 Scrollback

- 状态：已接受（T8 已实施）
- 日期：2027-01-03
- 关联调研：`docs/research/20270103-tui-t8-residual-parity-research.md`
- 关联设计：`docs/design/48-TUI客户端架构与实施计划.md`

## 背景

T7 对齐后仍存在五项影响成熟度的差距：多根工作区无法在 `/diff` 中切换仓库；`!` Shell 与 `/btw` 缺少协议级实现；图片附件不可视；固定 alt-screen 无法利用终端原生 scrollback。五项能力都必须遵守现有依赖方向、安全边界、事件与配置规范。

## 决策

### 1. 多仓库 Diff（T8.1）

- 破坏性更新 `WorkspaceGitDiffResult`：
  - `repositories: Vec<WorkspaceRepositoryDiff>`：每个仓库包含 `root`、`staged`、`unstaged`、`untracked`、`truncated`。
  - `skipped: Vec<WorkspaceRepositoryDiffSkip>`：记录非 Git 或查询失败的授权目录及原因，不静默丢弃。
- Core 从会话 `cwd` 与 `additional_dirs` 收集授权根，去重后逐个调用 `WorkspaceDiffer`；结果按主 cwd 优先、其余按授权顺序排列。
- 所有 Git 查询继续使用既有安全参数、禁交互/网络环境、超时与截断上限。
- TUI `DiffView` 增加仓库下标与仓库 tabs；`[`/`]` 切换仓库，`Tab`/`Shift+Tab`/`1-3` 切换 staged/unstaged/untracked，`n/p` 跳转文件。

### 2. `!` Shell 模式（T8.2）

- 新增 `session.shell` 与 `session.shell.cancel`；参数包含 `session_id/client_id/lease_epoch/shell_id/command`。
- 新增 Harness `UserShell` 端口与默认实现；实现必须通过统一 `ToolExecutor` 执行 `run_command`，从而复用 Schema、策略/护栏、审批、执行环境/沙箱、结果截断、Hook 与遥测，禁止 TUI 或 RPC handler 直接启动进程。
- `ToolExecutionRequest` 增加工具事件策略：普通 Agent 调用记录 `ToolCallStarted`，用户 Shell 由服务自行记录最终 `ToolCallCompleted`（含 command/output/status），避免未完成幽灵卡片与重复事件。
- 每个会话默认只允许 1 个运行中 Shell（可配置）；执行结束追加 `ToolCallCompleted` 事件，供重载恢复与审计。取消通过 watch 通道传递给执行环境；成功后不写入模型消息，因此不污染上下文。
- 配置新增 `shell.enabled`、`shell.max_command_chars`、`shell.max_concurrent_per_session`。

### 3. `/btw` 侧问（T8.3）

- 新增 `session.btw`；请求包含 `session_id/client_id/lease_epoch/question`，返回 `answer`。
- 新增 Harness `SideQuestionService` 端口与默认实现：
  - 加载当前会话消息与最新压缩记录，复用 ContextAssembler 投影历史；
  - 不暴露任何工具、不修改消息/事件日志、不触发工具循环；
  - 在系统提示追加“仅根据已有对话回答、不要调用工具或采取行动”；
  - 通过 Provider `complete()` 一次性生成，记录 `ModelCallKind::SideQuestion` 账单；
  - 模型不可用或额度不足直接返回错误，不自动重试其他模型。
- 配置新增 `side_question.enabled`、`side_question.max_question_chars`、`side_question.max_output_tokens`。
- TUI `/btw [question]` 打开独立浮层，支持滚动、复制与关闭；不计入会话转录。

### 4. 终端图像预览（T8.4）

- 引入 `ratatui-image = 12.0.0`（关闭默认 `chafa-dyn`，仅启用 `crossterm`）与 `image = 0.25.10`（按需启用 png/jpeg/gif/webp/bmp）。
- 启动时在读取事件前调用 `Picker::from_query_stdio()`；失败回退 `Picker::halfblocks()`。
- `/preview [N]` 从当前输入附件与会话历史图片附件中选择目标；解码使用字节上限、`image::Limits` 内存/维度上限与 EXIF 方向修正。
- 浮层使用 `Image + Protocol` 绘制，支持左右切换图片；未知协议自动使用 Unicode 半块降级，解码失败不影响文本 TUI。

### 5. 内联 Scrollback（T8.5）

- TUI 新增 `--inline` 启动参数；内联模式不进入 alternate screen，使用 ratatui `Viewport::Inline(height)`。
- 维护已提交转录下标；每帧将稳定前缀（用户/助手/已完成工具/通知/错误）渲染成固定宽度行并通过 `Terminal::insert_before` 写入终端 scrollback，viewport 只绘制未提交项与流式输出。
- 运行中的工具与流式文本不提前提交；终端 resize 后未提交区重排，已写入历史由终端原生重排。
- 退出内联模式时恢复 raw mode/光标/bracketed paste 并输出换行，不发送 `LeaveAlternateScreen`。

## 后果

- 优点：五项能力均为真实数据链路，Shell 不绕过统一执行管线，BTW 不污染上下文，图片使用成熟协议实现，内联模式复用 ratatui 而非自研终端。
- 风险：多仓库 Diff 会执行多次 Git；通过有界并发/顺序执行与超时控制。终端图片协议依赖终端能力查询；查询失败/编码失败自动降级。内联模式涉及终端恢复与 resize，需要专门的 `TestBackend` 与 smoke 测试。
- 开发期不保留旧 `WorkspaceGitDiffResult` 字段兼容；所有调用方、Schema 与测试同步更新。
