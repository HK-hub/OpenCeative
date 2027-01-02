# ADR-0061：TUI T7 上下文用量、Diff 2.0、Worktree、多根工作区与效率体验

- 状态：已接受（T7.1–T7.4 已实施）
- 日期：2027-01-02
- 关联设计：`docs/design/48-TUI客户端架构与实施计划.md`
- 关联调研：`docs/research/20270102-tui-t7-full-parity-research.md`
- 关联 ADR：ADR-0056～ADR-0060

## 背景

T1–T6 已交付 TUI 基础命令面、会话生命周期、Team、推理强度、编辑器与草稿暂存，但对照 Codex/OpenCode/Claude Code 仍有影响核心工作流的差距：

1. `/context` 无法显示真实上下文 token 占用；`StepEnded` 事件已含 input/output token，但未折叠到会话摘要或客户端投影。
2. Anthropic `reasoning_effort` 未映射，`/effort` 对 Anthropic Provider 无效。
3. `/diff` 只返回相对 HEAD 的单一 diff，不能区分 staged/unstaged，也不能跳转文件。
4. Core 已有 WorktreeManager，但客户端无法列出仓库 worktree。
5. 会话只支持单一 `cwd`，不支持 Claude `/add-dir`/Codex additional_dirs 的安全多根访问。
6. TUI 缺少会话标签、自动草稿恢复、Ctrl+R 历史搜索、命令 MRU/分类与文件 frecency。

## 决策

### 1. 真实上下文用量（T7.1）

- `StepEnded` 事件新增 `cache_read_tokens`/`cache_write_tokens` 载荷，并在 `ModelStepSummary` 中携带。
- `SessionSummary` 新增：
  - `last_context_tokens`：最近一次成功 `StepEnded` 的 `input_tokens`（Provider 上报的真实输入 token）；
  - `input_tokens_total`、`output_tokens_total`、`cache_read_tokens_total`、`cache_write_tokens_total`；
  - `last_model`：最近一次 `StepStarted` 的模型标识（可选）。
- `session_summaries` 基线表/实体/Mapper/投影同步新增列；`SESSION_SUMMARY_SCHEMA_VERSION` 递增为 2，旧投影检查点按既有规则从事件日志重建。
- 客户端 `SessionProjection` 新增 `ContextUsage`，从 `StepEnded`/`StepStarted` 事件实时折叠；`load_session` 同时读取摘要并通过 `SessionLoaded` 下发。
- `/context` 显示 last context tokens / 模型窗口 / 配置窗口与百分比（仅在窗口 > 0 且 last > 0 时显示，不伪造）；状态栏新增 `context` 条目。

### 2. Anthropic 推理强度映射（T7.1）

- 依据 Anthropic 官方 Python SDK（HEAD `d95e7cf`, 2026-12-22）示例：`reasoning_effort` 非空时发送：
  - `thinking: {"type":"adaptive","display":"summarized"}`
  - `output_config.effort`: `minimal→low`、`low→low`、`medium→medium`、`high→high`、`xhigh→xhigh`
- `output_config` 同时保留结构化输出 `format`；两者可共存。
- `count_tokens` 最小请求体剥离 `thinking`/`output_config`（与现有处理一致）。
- 未配置 effort 时不下发 `thinking`/effort，避免改变默认模型行为。

### 3. Diff 2.0（T7.2）

- `WorkspaceGitDiffResult` 改为：
  - `root`、`staged`（相对 `HEAD`/空树的 `--cached` diff）、`unstaged`（工作区未暂存 diff）、`untracked`、`truncated`。
- Core 固定安全参数分别执行 `git diff --cached ...` 与 `git diff ...`，不执行外部 diff driver/textconv/子模块递归，禁交互/网络，超时与字节上限沿用现有配置。
- TUI `DiffView` 保存当前视图（`staged`/`unstaged`/`untracked`）、滚动、选中文件；`Tab`/`1-3` 切换分面，`n/p` 跳转 diff 文件，`j/k`/`PgUp/PgDn` 滚动。

### 4. Worktree 浏览器（T7.2）

- 新增只读协议 `worktree.list { session_id }` → `{ worktrees: Vec<WorktreeDto> }`，`WorktreeDto` 暴露 id/name/repo_root/path/branch/base_branch/task_id/status/时间。
- Core 复用 `Harness.worktree.list(session.cwd)`；非 Git 仓库/不可用时返回可读 RPC 错误。
- TUI `/worktrees` 打开只读面板，显示分支/路径/状态，`r` 刷新，Enter 将选中路径作为会话 cwd（通过 `session.update`）或提示只读。
- 不新增 worktree 创建/删除 UI 于本批，避免与已有 worktree 工具审批策略分叉；后续可按同一协议扩展。

### 5. 多根工作区（T7.3）

- 协议：
  - `Session.additional_dirs: Vec<String>`（规范化绝对路径）；
  - `CreateSessionParams.additional_dirs: Vec<String>`（默认空）；
  - `SessionUpdateParams.additional_dirs: Option<Vec<String>>`（替换语义）；
  - `SessionForkParams` 继承源会话 additional_dirs；
  - `SessionCreated`/`SessionUpdated` 事件载荷包含 `additional_dirs`。
- 持久化：`sessions.additional_dirs` TEXT 列保存 JSON 数组（单一 baseline）；Mapper/仓储/实体同步；写入时 `spawn_blocking` 校验目录存在、canonicalize、去重、去主 cwd、数量上限（常量 `MAX_ADDITIONAL_DIRS=32`）。
- 安全：
  - `ToolContext.additional_dirs` 仅由会话注入；`resolve_workspace_path` 必须对主 cwd 或任一 additional root 做 canonicalize 前缀校验，继续拒绝 `..` 与逃逸；策略层 `PolicyInput` 同步携带同一授权根，避免路径护栏在工具前误拒绝合法绝对路径；
  - 子代理会话继承父会话 `additional_dirs`，分叉会话继承源会话并剔除与新 cwd 重复的项；
  - 相对路径只解析到主 cwd；绝对路径可落在任一已授权根；
  - 追加目录不自动继承 `.opencreative`/`AGENTS.md` 配置发现（对齐 Claude `/add-dir` 仅授权文件访问）；系统提示词列出 extra roots。
- TUI：`--add-dir <PATH>`（可重复）、`/add-dir <path>`、`/dirs`；会话加载后对 CLI 追加目录做合并更新；新建会话传递列表。
- `workspace.search_files` 仍以主 cwd 为根（与 Codex/Claude 文件补全一致），不自动扫描外根；外根仅通过绝对路径工具访问。

### 6. TUI 效率体验（T7.4）

- **会话标签**：`AppState.tabs: Vec<String>` + `LocalSettings.open_tabs`；标签栏在 >1 时显示；`Ctrl+PageUp/PageDown` 切换，`Alt+1..9` 直选，`/tab [next|prev|close|list]`；切换先释放当前 controller，再 `OpenSession` 重新加载与订阅。只保留一个 active 订阅，避免多订阅资源泄漏。
- **草稿自动恢复**：`LocalSettings.session_drafts`（按 session_id，最大 64 条/每条约 1 MiB）；`Tick` 脏检查节流写入，提交/清空时删除；会话加载时回填；不写附件与凭据。
- **输入历史搜索**：`KeyAction::HistorySearch` 默认 `Ctrl+R`，`Checkpoints` 默认改 `Alt+R`；搜索 `ComposerState.history`，Enter 填入、Esc 关闭。
- **命令面板 MRU/分类**：`CommandSpec` 增加分类；`LocalSettings.recent_commands` 记录最近执行命令（上限 16）；面板按分类分组并优先 MRU 排序。
- **文件 frecency**：`LocalSettings.file_frecency` 记录 `session_id/path → {count,last_used_ms}`；仅对 `@` 文件补全排序加权，限制上限 256 条，时间衰减使用固定半衰期常量。
- **快捷入口**：`/keymap` 打开 Settings Keymap 标签；`/raw` 打开纯文本转录 pager（copy-friendly）；`/ps` 打开后台任务面板；`/stop` 仅本会话后台/终端任务，需确认后执行。
- 落地约束：`open_tabs` ≤ 16；`session_drafts` ≤ 64 条且单条 ≤ 1 MiB，每 8 个 tick 检查一次脏状态；`recent_commands` ≤ 16；`file_frecency` ≤ 256 条、7 天半衰期衰减；`history_search=ctrl+r`、`checkpoints=alt+r`；命令面板按 5 个稳定分类分组并在分类内优先 MRU。

## 备选方案

- 不做多根工作区，只允许 TUI 本地读文件：违反 Core 唯一 IO 边界，拒绝。
- 在 TUI 里直接调用 git/diff/worktree：跨平台与远程 Core 不一致，拒绝。
- 全局只保留一个 session 订阅并让标签缓存旧快照：可能显示过期数据；采用切换重载，保证实时性。
- 草稿写入 Core 数据库：纯客户端偏好，污染事件日志与迁移，拒绝。
- 引入 nucleo-matcher 或图像库到核心批次：许可证/范围不匹配，分别拒绝/后置。

## 后果

- 正面：上下文/用量可观测、Anthropic effort 生效、Diff/Worktree/多根工作区/TUI 标签与草稿形成闭环；所有数据仍由 Core 控制。
- 约束：协议与 DB baseline 发生破坏性更新，0.x 阶段按规则同步全部调用方/生成物，不保留旧字段；`/raw` 不等于终端 scrollback；图片缩略图与 side thread 仍未实现并继续在调研文档登记。
- 测试：每批新增核心/协议/TUI 测试并在每批结束运行 `cargo xtask check`；最终跑全量三平台 CI。
