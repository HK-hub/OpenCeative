# ADR-0010：任务级 Git Worktree 隔离与 AgentLoop cwd 覆盖

- 状态：已接受（用户验收通过，2026-12-29）
- 日期：2026-12-28
- 决策者：OpenCreative 团队 + 用户选项确认（方案 A，2026-12-28；选项工具在 Default 模式不可用，已按规范记录并采用推荐方案）
- 取代：无（扩展 s12 任务系统与 s15/s16/s17 Agent Teams）

## 背景

s15-s17 解决了“谁干什么”（任务/owner/claim）与“怎么通信”（邮箱/协议握手），但并行 teammate 仍共享 lead 的工作目录：并发修改同一文件会互相覆盖，无法干净回滚或审查，也无法按任务隔离工作区。Harness 清单 s18（Worktree Isolation：Separate Directories, No Conflicts）要求任务可绑定独立 Git worktree，队友认领带 worktree 的任务时切换到该目录执行，删除默认保护未提交改动。调研见 `docs/research/20261228-worktree-isolation.md`：Claude Code Agent `isolation: worktree`、OpenClaude `createAgentWorktree` + `cwdOverride`、OpenCode SQLite worktree 注册表、Codex `WorktreeManager`、Qwen E2E 矩阵均以“独立目录 + 命名分支 + 有改动保留/脏树拒绝删除 + 每任务 cwd 覆盖”为核心；理论依据为最小权限、Blackboard、OCC 与 Contract Net。本项目复用现有 SQLite/SeaORM、`TaskRepository`、`WorktreeGit` 端口与统一 `ToolExecutor`，不引入新依赖；Git 操作直接调用本机 `git` CLI，不自写 git 逻辑。

## 备选方案

| 方案 | 内容 | 代价 | 结论 |
|---|---|---|---|
| A（推荐） | 任务级 worktree + SQLite 注册表 + 3 个 lead-only 工具 + AgentLoop 每轮 `cwd_override` + 删除保护 | 需要本机 git；每次 git 操作有进程开销；不做自动清理/当前会话切换 | **采用** |
| B | 仅创建/绑定 worktree，不接入 AgentLoop cwd | 队友仍在主目录执行，不满足隔离执行，等价未装配 | 不采用 |
| C | 方案 A + 会话级 `EnterWorktree`/`ExitWorktree` + 自动清理 sweep + git lock + subagent isolation | 跨恢复/会话 cwd 语义复杂，范围超出 s18 核心 | 不采用（留后续） |

## 决策

### 1. 领域模型与端口

1. `harness/worktree/types.rs`：`WorktreeStatus { Active, Kept, Removed }`、`WorktreeRecord`（id/name/board_session_id/repo_root/path/branch/base_branch/base_commit/task_id/status/timestamps）、`CreateWorktreeRequest`/`RemoveWorktreeRequest`/`KeepWorktreeRequest`、`WorktreeSaveOutcome`；`WorktreeSettings { enabled }`。
2. `harness/worktree/name.rs`：`validate_worktree_name` 仅允许 `[A-Za-z0-9._-]{1,64}`，拒绝空值、`.`/`..`、路径分隔符与控制字符，防止目录逃逸。
3. `harness/worktree/ports.rs`：
   - `WorktreeGit`（Git 适配器端口）：`repo_root(cwd)`、`create(GitWorktreeCreate)`、`remove(GitWorktreeRemove)`、`changes(GitWorktreeChangesRequest)`；
   - `WorktreeManager`（生命周期端口）：`create`、`remove`、`keep`、`list`。
4. `harness/worktree/git_cli.rs`：`GitCliWorktree` 使用 Tokio 子进程、固定 argv、`GIT_TERMINAL_PROMPT=0`/`GIT_ASKPASS=""`、60s 超时；`worktree add -b <branch> <path> <base>` 后 `rev-parse HEAD` 记录 `base_commit`；删除执行 `worktree remove --force` + `branch -D`；改动检测使用 `status --porcelain` 与 `rev-list --count <base_commit>..HEAD`。
5. `harness/worktree/manager.rs`：`DefaultWorktreeManager` 固定 `<repo_root>/.opencreative/worktrees/<name>`、分支 `oc-wt/<name>`、基础引用 `HEAD`；创建先校验名称/仓库/任务 pending 未绑定/名称可用，再执行 git 创建并写 SQLite（DB 失败或重复则 best-effort 回滚 git），最后绑定任务（不改任务状态、revision+1）；删除校验 in-progress 与脏树/领先提交（`discard_changes=false` 返回 `Dirty { files, commits }`），成功后记录置 `Removed` 并清除 pending 任务绑定（completed 保留历史绑定）；`keep` 仅把 Active 置 Kept；同名重建会重新激活已移除记录。

### 2. 持久化与 DDD

1. 单一 baseline 新增 `worktree_records` 表（实体 `entities/worktree_record.rs`、Mapper `mappers/worktree.rs`、`baseline/worktree.rs`）：唯一索引 `uq_worktree_records_repo_name(repo_root, name)`、`idx_worktree_records_task_status(task_id, status)`、`idx_worktree_records_repo_created(repo_root, created_at_ms)`；与既有会话协议 `worktrees` 表（协议 DTO）互不混用。
2. `domain/repositories/worktree.rs`：`WorktreeRepository`（`save`/`get`/`get_by_task`/`list`/`update_status`），`Repositories.worktrees` 装配 `SqliteWorktreeRepository`；`get_by_task` 只返回 Active/Kept 记录。
3. `tasks` 表新增可空列 `worktree`；`TaskRepository` 新增 `bind_worktree` 与 `clear_worktree_if_pending`（`repositories/task/bind.rs` 事务实现）：仅 pending 可绑定、同 worktree 幂等、不同 worktree 返回 `AlreadyBound`、CAS `revision+1`，绑定/清除均不改变任务状态；`BoardScopedTaskRepository` 透传两个方法。

### 3. 工具与策略

1. 新增 3 个 lead-only 工具（`harness/tools/worktree/{mod,create,remove,keep}.rs`，均经 `ToolRegistry`/`ToolExecutor` 管线）：
   - `create_worktree(name, task_id?)`（Medium → Ask）：创建 worktree + 分支并可选绑定 pending 任务；
   - `remove_worktree(name, discard_changes?)`（Medium → Ask）：受 in-progress 与脏树保护，`discard_changes=true` 才强制删除；错误提示 `discard_changes=true`/`keep_worktree`；
   - `keep_worktree(name)`（Low → Allow）：标记保留。
2. `policy/defaults.rs` 增加 `WORKTREE_MUTATION_TOOLS`（Ask）与 `WORKTREE_MANAGEMENT_TOOLS`（Allow）规则组；`harness/assembly/` 在 `settings.worktree.enabled` 为 true 时由 `WorktreeManager` 端口注册 3 工具（`worktree.enabled=false` 不注册）。
3. teammate 工具白名单（`team/prompt.rs`）与 subagent 委派判定（`subagent/child.rs`）排除 3 个 worktree 工具；`task_list`/`task_get` 输出新增 `worktree` 信息。

### 4. 接入 AgentLoop 与 teammate worker

1. `LoopRequest` 增加 `cwd_override: Option<PathBuf>`；`StateMachineAgentLoop` 每轮解析有效 cwd（显式覆盖必须存在且为目录，否则 `HarnessError::InvalidWorkingDirectory` 失败码 `invalid_working_directory`），`LoopState` 持有本轮 cwd，`ToolExecutionRequest.cwd` 与系统提示词 `{{workspace}}` 使用有效 cwd；memory/skills 仍绑定 `session.cwd`。override 只作用于本轮，不修改会话持久 cwd、不调用进程级 `chdir`。
2. `team/worker.rs` 维护 `last_task_id`，`next_work_item` 顺序为 inbox/协议消息 → `team/task_turn.rs::next_task_turn`；`task_turn` 支持自动认领（`team.auto_claim_tasks=true`）与通过 `task_claim` 工具中途认领后的下一轮恢复（仅本会话拥有的 in_progress 且带 worktree 的任务，同一任务不重复自动重试）。
3. `resolve_worktree_dir` 经 `repositories.worktrees.get_by_task` 解析路径并校验状态可用与目录存在；不可用时 fail closed（不释放、不回退主目录，记录告警并设置 `last_task_id` 避免轮询重试），worker 退出时 `finish_worker` 仍会释放名下 in_progress 任务。
4. `team/message.rs::claimed_task_prompt` 增加 `- worktree: <name>|(主工作区)`，任务提示声明 worktree 边界与不可信文本。

### 5. 配置与边界

1. 新增 1 条配置（配置总数 106 → 107）：`worktree.enabled`（boolean，默认 true，控制 3 个 worktree 工具注册与任务 worktree 执行）。
2. 内置工具 39 → 42（新增 `create_worktree`/`remove_worktree`/`keep_worktree`）；不改变对外协议 DTO/schema，`PROTOCOL_VERSION` 保持 `2026-12-28.1`。
3. 非目标：当前会话 `EnterWorktree`/`ExitWorktree` 切换、subagent `isolation` 参数、自动 merge/PR、自动清理扫描、`git worktree lock`、gitignored 复制/sparse checkout、LFS/partial clone 特殊处理、协议 DTO 变更、跨进程恢复。

## 测试与验收

- 白盒 `src/testing/worktree.rs`：名称校验合法与边界值。
- 管理器/仓储 `tests/worktree_manager.rs`：FakeWorktreeGit + 真实 SQLite，覆盖创建绑定与重开持久化、删除保护（in-progress/dirty/discard/清绑定/重建）、keep/list、非 Git 仓库。
- 工具/装配 `tests/worktree_tools.rs`：3 工具参数/输出/错误映射、Harness 注册与默认策略、`worktree.enabled=false` 不注册。
- 运行时 `tests/worktree_agent_cwd.rs`：真实 Harness + teammate worker + RoutingProvider，覆盖自动认领 worktree 任务后在 worktree 读/写/完成、`task_claim` 中途认领后下一轮切换 cwd、worktree 缺失 fail closed 保持认领。
- 真实 git 契约 `tests/worktree_git.rs`（`#[ignore]`，需本机 git）：真实创建/分支/脏检测/提交计数/remove/discard。
- 配置 `tests/runtime_config.rs`：`worktree.enabled` 默认值、覆盖与校验；`src/testing/team.rs` 验证 teammate 白名单排除。

## 后果与风险

- 并行 teammate 按任务获得独立目录与分支，互不覆盖；有改动的 worktree 默认不能被误删，需显式 `discard_changes=true` 或 `keep_worktree`。
- 需要本机 `git`；非 Git 仓库、git 失败或超时返回明确错误，不在主目录静默回退。
- 当前无自动清理/锁/合并；删除已移除记录的同名 worktree 会重新激活记录（保留审计 id 更新为最新状态）。残余目录或崩溃后记录由后续清理任务/人工处理。
- worktree 目前由 lead 管理并绑定 pending 任务；任务完成后的合并/PR、审查与清理留待后续阶段。
