# 调研与决策：Worktree Isolation（s18 任务级 Git Worktree 隔离）

- 日期：2026-12-28
- 关联需求/设计：Harness 20 项清单 s18 Worktree Isolation（Separate Directories, No Conflicts）；`docs/design/harness/10-多Agent编排与Team.md`（工作区与隔离）；`docs/design/harness/05-工具与执行系统.md`（工具与执行环境）；`docs/design/harness/03-AgentLoop与运行时.md`（Driver）
- 关联规则：`AGENTS.md` 第 9、10、11 节；`docs/rules/reference-research.md`；项目 Skill `technical-selection-research`
- 状态：**已实施并验收（2026-12-29）；选项工具在 Default 模式不可用，已记录原因并采用推荐方案 A（见 §8、§11）**
- 调研结论（推荐方案 A）：
  1. 引入任务级 Git worktree：`tasks` 增加 `worktree` 字段（worktree 名称），新增 SQLite `worktree_records` 注册表（`repo_root`、`name`、`path`、`branch`、`base_branch`、`base_commit`、`board_session_id`、`task_id`、`status`）；工作树固定放在 `<repo_root>/.opencreative/worktrees/<name>`，分支 `oc-wt/<name>`，基于创建时 `HEAD` 提交（记录 `base_commit` 用于判断是否有未合并提交）。
  2. 端口化：`WorktreeGit`（真实 `GitCliWorktree` 适配器 + 测试 Fake）、`WorktreeRepository`（SeaORM）、`WorktreeManager` 端口 + `DefaultWorktreeManager`；名称校验纯函数拒绝空值、`.`/`..`、路径分隔符、控制字符与超过 64 字符的值，防止目录逃逸。
  3. 3 个 lead-only 工具：`create_worktree(name, task_id?)`（创建 worktree + 分支并可选绑定 pending 任务，绑定只写 `tasks.worktree`/revision 而**不改任务状态**）、`remove_worktree(name, discard_changes?)`（任务 in_progress 时拒绝；有未提交文件或领先 base 的提交时默认拒绝并提示 `discard_changes=true` 或 `keep_worktree`；成功删除后清除 pending 任务的绑定）、`keep_worktree(name)`（标记保留）；teammate/subagent 白名单排除三者。
  4. **接入 AgentLoop 实际装配**：`LoopRequest` 增加 `cwd_override: Option<PathBuf>`；`StateMachineAgentLoop` 将本轮有效 cwd 传递到 `ToolExecutionRequest.cwd` 与系统提示词 `{{workspace}}`（文件/检索/命令工具及执行环境全部在 worktree 目录运行，工作区边界由现有 `resolve_workspace_path` 强制）；teammate worker 自动认领带 `worktree` 的任务时解析注册表路径并设置本轮 cwd override，任务提示携带 worktree 信息；通过 `task_claim` 工具中途认领 worktree 任务时 worker 在下一轮以 worktree cwd 继续执行（同一任务不重复自动重试）；若 worktree 记录/目录缺失则 fail closed 并释放认领。
  5. 复用现有 SQLite/SeaORM、Tokio 进程/超时、`TaskRepository`/`BoardScopedTaskRepository` 与统一工具管线；新增 1 条 `worktree.enabled`（bool，默认 true）配置（配置总数 106 → 107）；工具 39 → 42；不改变对外协议 DTO/schema（`PROTOCOL_VERSION` 保持 `2026-12-28.1`）。

## 1. 问题与约束

- 问题：s15-s17 解决了“谁干什么”（任务/owner/claim）与“怎么通信”（邮箱/协议），但并行 teammate 仍共享 lead 工作目录：并发修改同一文件会互相覆盖，无法干净回滚/审查，也无法按任务隔离工作区。
- 目标：完成任务级 Git worktree 生命周期（创建/绑定/保留/删除）、并发与脏工作区保护、把 worktree 目录真正接入 teammate 的 AgentLoop 工具执行路径，而不是只提供未被使用的管理函数。
- 非目标：当前会话 `EnterWorktree`/`ExitWorktree` 持久切换；subagent `isolation` 参数；自动 merge/PR；自动清理扫描；`git worktree lock` 与人工锁；gitignored 文件复制/sparse checkout；LFS/partial clone 特殊处理；协议 DTO/schema 变更；跨进程恢复。
- 不可违反的不变量：
  1. SQLite 是唯一真相源；新表只进单一 baseline；DDD 实体/Mapper/仓储/端口齐全；SQL 只在仓储实现。
  2. 所有 git 操作只能通过 `WorktreeGit` 端口；不自己实现 git、不拼接 shell 字符串；固定 argv、禁用交互提示（`GIT_TERMINAL_PROMPT=0`/`GIT_ASKPASS` 置空）并设置超时。
  3. worktree 路径必须位于 `<repo_root>/.opencreative/worktrees/` 下；名称只允许 `[A-Za-z0-9._-]{1,64}` 且拒绝 `.`/`..`；删除默认 fail closed（脏文件/提交拒绝）；任务执行中不可删除其 worktree。
  4. 有 worktree 的任务必须在该 worktree 目录执行工具，不能在主工作区运行后假装隔离；worktree 不可用必须 fail closed（释放认领并告警，不静默回退主目录）。
  5. 所有工具经 `ToolRegistry`/`ToolExecutor` 管线；teammate/subagent 不获得 worktree 管理工具（避免越权创建/删除目录与分支）。

## 2. 本地参考 Agent 全量调研

快照日期：2026-12-28；提交号为各 `references/<project>` 的 `git rev-parse --short=12 HEAD`。

| 项目 | 提交号 | 相关性 | 证据路径 | 设计模式/算法/数据结构 | 可借鉴与不适用项 |
|---|---|---|---|---|---|
| claude-code | `ff48a07d3757` | 直接相关（规范与提示词） | `references/claude-code/mods/types/claude-code.d.ts`、`CHANGELOG.md`；`references/system-prompts-leaks/Anthropic/claude-code/claude-code-sonnet-4.6.md:902,1017,1547-1695`；官方文档 `code.claude.com/docs/en/worktrees`（2026-12-28 抓取） | Agent 工具 `isolation: "worktree"` 创建临时 worktree，无改动自动清理、有改动返回路径/分支；`EnterWorktree`/`ExitWorktree` 当前会话切换；`.claude/worktrees/<name>` + `worktree-<name>` 分支；slug 每段 `[A-Za-z0-9._-]` ≤64；`baseRef` fresh（origin 默认分支）/head（当前 HEAD）；隔离期间阻止编辑主 checkout 或 cwd 指向主 checkout 的命令；agent worktree 使用 `git worktree lock` 防止清理并发 | **采用**：名称校验规则、`isolation: worktree` 的“有改动保留/无改动可清理”思想、每轮/每代理独立 cwd override（不修改全局 state）、基础分支选择、职责清晰的 keep/remove 语义；**不采用**：进程级 `process.chdir`、`EnterWorktree`/`ExitWorktree` 当前会话切换、git lock 与自动清理扫描（留后续）、fresh 远端 fetch |
| openclaude | `02223d95c6c8` | 直接相关（最完整实现） | `src/utils/worktree.ts`（`validateWorktreeSlug` `:76-100`、`getOrCreateWorktree` `:350-500`、`createAgentWorktree` `:1060-1140`、`removeAgentWorktree` `:1147-1200`、`cleanupStaleAgentWorktrees` `:1210-1330`）、`src/tools/{EnterWorktreeTool,ExitWorktreeTool}`、`src/tools/AgentTool/*`、`src/utils/test/worktree.*` | `.openclaude/worktrees/<slug>`；slug 每段正则 + ≤64，拒绝 `.`/`..`/空段；`git worktree add`（新分支/指定 baseRef/PR）；Windows 自动开启 `core.longpaths`；`GIT_TERMINAL_PROMPT=0`/`GIT_ASKPASS=''` 与 stdin ignore 防挂起；仓库级 mutation lock 串行 git 写操作；`createAgentWorktree` 不改 session state、不 chdir，仅返回 worktreePath/branch/headCommit/gitRoot 供子代理 `cwdOverride`；remove 从主 repo root 执行 `worktree remove --force` + `branch -D`；stale 清理仅匹配临时 slug 且 fail-closed；有未提交改动时拒绝删除 | **采用**：slug 校验、`.opencreative/worktrees` 目录、git 环境与超时、主 repo root 执行 remove、dirty 保护、cwd override 不改全局会话；**不采用**：hooks/自定义 VCS、tmux session 命名、stale 30 天 sweep、branch 复用/PR fetch、文件系统锁（改用 SQLite 事务注册表） |
| qwen-code | `b41dd7011df8` | 直接相关（E2E 规范） | `docs/e2e-tests/worktree.md`、`README.md:174-199` | `EnterWorktree`/`ExitWorktree` 工具；Agent 工具 `isolation: 'worktree'` 使用 `agent-<7hex>` 临时 worktree；无改动自动清理、有改动保留并返回 `worktreePath`/`worktreeBranch`；`.qwen/worktrees/`；`worktree-<name>` 分支；dirty 时 remove 拒绝；session 持久化 `worktreeSession` 状态；清理仅匹配 agent slug 且 uncommitted/unpushed 时 fail closed | **采用**：worktree 生命周期验收矩阵（创建/非法名/keep/remove/dirty 拒绝/自动清理条件/分支命名）、任务级隔离的失败路径覆盖；**不采用**：当前会话 Enter/Exit 状态持久化、30 天清理（本批不做自动清理） |
| codex | `c38deaad7415` | 直接相关（完整 Rust crate） | `codex-rs/worktree/src/{lib,git,metadata,paths,settings}.rs`、`tests/worktree.rs` | `WorktreeManager` + `WorktreeSettings { root, auto_cleanup_enabled, keep_count }`；创建使用 `git worktree add --detach --no-checkout` + 写入 `config.worktree` + `reset --hard`；`base_git_command` 清理 GIT_* 环境变量、禁 hooks/fsmonitor/filters；`default_worktree_base` 解析 origin/HEAD 或 main/master；`metadata.rs` 在 git 元数据目录原子写 `codex-thread.json` 绑定 thread owner（`persist_noclobber` 防覆盖） | **采用**：固定 root/保留策略思想、清理 git 环境变量、显式 base 解析、绑定元数据原子性（本批用 SQLite 注册表 + `revision`）；**不采用**：`--detach`（无命名分支，不利于 review/keep）、自定义 `config.worktree` 复杂流程、auto cleanup keep_count、桌面配置格式 |
| grok-build | `2bdd1d6a6369` | 直接相关（subagent 隔离） | `crates/common/xai-tool-types/src/task.rs:62-100,303-340,1288-1320`、`crates/codegen/xai-workflow/src/host.rs:21`、`crates/codegen/xai-fast-worktree/*` | 子代理 `task` 工具 `isolation: none|worktree`；`worktree` 模式使子代理在隔离 worktree 中执行，完成后保留并由结果返回 `worktree_path`；`xai-fast-worktree` 提供 overlay-on-FUSE 快速 worktree（Linux） | **采用**：`isolation` 语义（有改动保留并回传路径/分支）、任务级绑定思路；**不采用**：FUSE overlay（平台依赖重，本批用原生 git worktree） |
| opencode | `b12e47f12dbd` | 直接相关（SQLite 注册表） | `packages/core/src/worktree.ts`、`packages/core/src/worktree/{git,sql,directory,strategies}.ts`、`packages/core/test/worktree.test.ts`、`packages/desktop/features/workspace-tools/src/new_worktree/*` | `worktree` SQLite 表（project_id/directory/strategy/time_created，复合主键）；`Worktree` 服务 create/remove/refresh/list，策略化（git）；remove 支持 `force`（dirty 时要求 force）；refresh 发现并 prune 外部 worktree；canonical 路径校验；测试覆盖从分支创建、dirty 拒绝、外部 worktree 同步 | **采用**：SQLite 注册表 + 唯一性、remove 需显式 force/discard 的语义、canonical 路径与外部目录校验、按仓库列表；**不采用**：策略插件体系、Effect/Drizzle、外部 worktree 自动同步 refresh（本批只管理自己创建的 worktree） |
| cline | `9989d14323e8` | 相关（Kanban/CLI 任务 worktree） | `docs/usage/kanban.mdx`、`apps/cli/src/utils/worktree.ts`、`apps/vscode/webview-ui/src/components/worktrees/WorktreesView.tsx` | Kanban 每张任务卡片分配独立 git worktree + 终端；CLI `createTaskWorktree` 使用 `git worktree add --detach <path> HEAD` 到 `~/.cline/worktrees/<taskId>/<workspaceLabel>`；taskId 拒绝 `/ \ .. \0` | **采用**：任务↔worktree 一一绑定语义、非法 ID 校验、创建失败清理父目录；**不采用**：用户主目录全局 worktree 路径（本项目固定在 repo 内 `.opencreative/worktrees` 便于发现与清理）、`--detach` 无分支 |
| rig | `96958b725c2c` | 相关（工作目录绑定） | `plugins/rig-basics/src/subagents.rs`、`plugins/rig-workspaces/README.md`、`README.md:55` | 子代理 `task` 支持 `cwd`，可把已有 worktree 分配给子代理；不负责 worktree 创建/删除 | **采用**：每子代理独立 cwd 的执行模型（本批通过 `cwd_override` 实现）；**不采用**：完全手动 worktree 管理 |
| crush | `815e0190c71d` | 低 | `internal/gitutil/branch.go`、`branch_test.go` | 解析 `.git` 文件中的 `gitdir:` 指针以在 worktree 中读取分支；无 worktree 管理 | **不采用**（仅确认 gitdir 解析需求） |
| minimax-code | `83d6ef829e74` | 低 | 仓库检索 | 未检索到任务/子代理 worktree 管理（仅 background task ownership） | **不采用** |
| deepseek-harness | `e018ed8b99ec` | 低 | 仓库检索 | 未检索到 git worktree 管理；其 team 任务板采用 `writeScopes` 提示而非目录隔离 | **不采用**（写范围隔离留后续） |
| openhands | `d013c64a6b05` | 低 | 仓库检索 | 仅文档/测试提及 worktree，无任务级 worktree 自动化 | **不采用** |
| gemini-cli | `65067659da4d` | 低 | 仓库检索 | worktree 仅出现在贡献/脚本文档，无内置隔离机制 | **不采用** |
| goose | `bdaead165409` | 低 | `ui/desktop/src/preload.ts` 等 | 未检索到任务级 worktree 生命周期 | **不采用** |
| pi | `a6f957f279b5` | 低 | 仓库检索 | 仅脚本/发布流程提及 worktree | **不采用** |
| aider | `5dc9490bb35f` | 低 | 仓库检索 | 无 worktree 管理 | **不采用** |
| system-prompts-leaks | `b805324127e6` | 直接相关（提示词） | `Anthropic/claude-code/claude-code-sonnet-4.6.md:902,1017,1547-1695`；`xAI/grok-build.md` | Claude Code Agent 工具 `isolation` 参数（worktree 临时隔离、自动清理无改动、有改动回传路径/分支）；EnterWorktree/ExitWorktree 约束与 `worktree.baseRef` fresh/head 语义；Grok Build `isolation` 参数 | **采用**：工具描述/提示词语义与 keep/remove 风险提示；**不采用**：`remote` 云执行模式 |

## 3. 网络检索记录

检索日期：2026-12-28。内置 `web_search` 后端不可用（前序已记录 `gemini/gemini-2.5-flash All connection attempts failed`），继续使用本机网络直连（`curl`/`Invoke-WebRequest`、GitHub API、Crossref、官方文档站点）完成实际检索。

| 检索词/目标 | 方式与 URL | 版本/日期/证据 | 结论 |
|---|---|---|---|
| s18 清单说明 | `https://learn.shareai.run/zh/s18/`（HTTP 200） | “s18 Worktree Isolation — Separate Directories, No Conflicts”；create_worktree/bind_task_to_worktree/remove_worktree/keep_worktree/validate_worktree_name；绑定不改任务状态；队友认领带 worktree 任务时切换 cwd；有改动默认拒绝删除；事件日志 | 确认验收语义；采用真实 git worktree + SQLite 注册表，补齐 AgentLoop cwd 装配与 CAS 绑定 |
| Claude Code Worktrees 官方文档 | `curl https://code.claude.com/docs/en/worktrees`（HTTP 200，488KB） | 目录 `.claude/worktrees/<name>`、分支 `worktree-<name>`；Agent `isolation: "worktree"` 临时 worktree、无改动自动清理、有改动保留路径/分支；隔离时阻止编辑主 checkout 与 cwd 指向主 checkout 的命令；`baseRef` fresh/head；agent worktree 使用 git lock；明确共享 `.git` 目录/权限设置 | 采用目录约束、slug 规则、cwd 隔离与 dirty 保护；不采用进程级 chdir 与自动清理 sweep |
| Git worktree 官方手册 | `curl https://git-scm.com/docs/git-worktree`（HTTP 200，100KB） | `git worktree add/remove/list/prune/lock` 语义；linked worktree 独立文件与分支、共享 `.git`；`remove` 默认拒绝脏树、`--force` 强制 | 采用官方 CLI 作为唯一实现，不自写 git 逻辑；remove 前先自行校验并默认拒绝脏工作区 |
| AgentScope 最新源码 | GitHub HEAD `a6a0774a7721`（2026-12-28）；`workspace/_utils.py:49` | 提示“Prefer `git worktree` with a session-specific name...”；workspace 隔离主要依赖 docker/k8s/e2b 沙箱后端，无 worktree 生命周期服务 | 借鉴“session 专属命名 + 隔离而非锁”的原则；不采用其沙箱后端替代 git worktree（本批是文件系统分支隔离而非进程沙箱） |
| AgentScope / rig / CrewAI / LangGraph / OpenAI Agents SDK / PydanticAI / MAF / Mastra 仓库元数据 | GitHub API（2026-12-28 取得并在前序记录；本轮再次查询受未认证限流，记录已取得 SHA/日期） | AgentScope `a6a0774a7721`；rig `9c6b251045f5`（stars 9566）；CrewAI `7122963e4f05`；LangGraph `b792412387b6`；OpenAI Agents SDK `d5880694c1e9`；PydanticAI `acfda1caa3ef`；MAF `e643cf85e1fe`；Mastra `cba5d5ad4ab5` | AgentScope 仅提示 git worktree；rig 通过 `task.cwd` 手工绑定已有 worktree；CrewAI/LangGraph/OpenAI/PydanticAI/MAF/Mastra 均无内置任务级 worktree 生命周期（协作模型为静态分工/图/委派），故排除 |
| SeaORM/现有栈 | workspace `sea-orm = 2.0.4`；本地已有事务 CAS 先例（cron `claim_due`、s17 task claim） | 无需引入新 crate；SQLite 单写者 + 条件更新满足 worktree 注册表一致性 | 复用 SeaORM/Tokio process，无新增依赖 |

## 4. 外部 Agent 框架对比

| 框架 | Worktree 能力 | 隔离方式 | 生命周期/清理 | 对本项目结论 |
|---|---|---|---|---|
| AgentScope `a6a0774a7721` | `workspace/_utils.py` 建议使用 session 专属 git worktree；无内置管理器 | 主要用 Docker/K8s/E2B 沙箱隔离执行环境 | 无 worktree 生命周期 | 采用其命名与隔离原则；不由沙箱替代 worktree |
| Codex `c38deaad7415`（参考集） | 完整 `WorktreeManager`（rust crate） | `--detach` 独立目录 + thread owner 元数据 | 固定 root + auto cleanup keep_count | 借鉴元数据绑定与环境净化；不采用 detach/自动清理 |
| Claude Code `ff48a07d3757`（参考集+官方文档） | EnterWorktree/ExitWorktree + Agent isolation | cwd override / 进程 cwd 切换 + 主 checkout 写阻止 | 锁 + keep/remove + 自动清理无改动 | 采用其名称/隔离/keep-remove 语义与“有改动保留”策略 |
| rig `9c6b251045f5` | 仅 `task.cwd` 绑定已有 worktree | 每子代理 cwd | 手动 | 借鉴 cwd 绑定；补齐自动创建/清理 |
| CrewAI / LangGraph / OpenAI Agents SDK / PydanticAI / MAF / Mastra | 无任务级 git worktree 管理（Crew 顺序任务、LangGraph 图状态、OpenAI handoff、PydanticAI 委派、MAF 工作流） | 进程内共享 cwd / 图状态 | 无 | 不采用（主题不匹配） |

## 5. 理论基础与论文映射

| 理论/论文 | 来源与核验 | 对本项目设计的映射 | 适用边界 |
|---|---|---|---|
| Principle of Least Privilege（最小权限） | Saltzer & Schroeder, Proc. IEEE 1975；Crossref DOI `10.1109/PROC.1975.9939`（2026-12-28 核验） | 每个任务/队友只在其 worktree 目录拥有写权限（`resolve_workspace_path` 以 cwd 为界）；lead-only 管理工具、脏树默认拒绝删除、in-progress 禁止删除 | 仅文件系统命名空间隔离，不替代进程沙箱；子进程仍可访问绝对路径，需沙箱（另 ADR） |
| Blackboard Architecture | Hayes-Roth, Artificial Intelligence 1985；DOI `10.1016/0004-3702(85)90063-3`（2026-12-28 核验） | 任务板与 worktree 注册表是共享黑板：任务记录目标/owner/worktree，worktree 记录目录/分支/base；队友从黑板读取绑定后进入隔离工作目录 | 不实现黑板控制调度器；调度由 worker 认领循环完成 |
| Optimistic Concurrency Control | Kung & Robinson, ACM TODS 1981；DOI `10.1145/319566.319567`（2026-12-28 核验） | 任务 `revision` CAS 保护 worktree 绑定/清除；worktree 注册表唯一 `(repo_root,name)` 与 `task_id` 防止重复创建/重复绑定 | 单写者 SQLite 冲突少；外部 `git worktree add` 失败仍以 git 返回码为准 |
| Contract Net Protocol | Smith, IEEE TC 1980；DOI `10.1109/TC.1980.1675516`（2026-12-28 核验） | 任务公告（pending + worktree 绑定）→ 队友认领 → 在绑定 worktree 执行 → 完成后 keep/remove；任务与执行目录解耦 | 不实现竞价/投标评分 |
| Git worktree 官方规范 | `git-scm.com/docs/git-worktree`（2026-12-28 抓取） | 直接复用 `git worktree add/remove` 与 `branch -D`，不自实现工作树/索引；共享 `.git` 目录语义写入风险说明 | 需要本机 git；无 git 时工具失败并返回明确诊断 |

## 6. 开源组件成熟度矩阵

| 候选 | 版本/许可证 | 维护/采用 | 能力 | 契合度 | 结论 |
|---|---|---|---|---|---|
| 本机 `git` CLI（`git worktree`/`branch`/`status`/`rev-list`） | 系统 git；GPLv2（作为外部进程调用） | Git 官方标准工具 | worktree 创建/删除/状态/提交计数 | 高：与 CC/OpenClaude/OpenCode/Codex 一致 | **采用（唯一 git 后端）** |
| `git2`/`gix` crate | `git2 0.20`/`gix` | 活跃但 API 复杂、依赖重；本项目未使用 | 可编程 git | 中：worktree/checkout/filter 行为与 CLI 有差异，易漏 hooks/attributes | **不采用**（参考 Agent 均以 git CLI 为准，避免行为偏差） |
| SeaORM + SQLite（现有） | `=2.0.4`，MIT/Apache-2.0 | 已用于全部持久化 | 注册表/事务/唯一索引 | 高 | **复用** |
| Tokio `process`/`time`（现有） | `tokio 1.55.1`，MIT | 现有运行时 | 带超时/取消的 git 子进程 | 高 | **复用** |
| 文件系统锁（proper-lockfile/fs2） | — | 参考项目用于 JSON 任务文件 | 跨进程锁 | 低：SQLite 单写者事务已串行 | **不采用** |
| overlay/FUSE 快速 worktree（Grok `xai-fast-worktree`） | — | Linux 专用实验实现 | copy-on-write 目录 | 低：跨平台复杂，需 FUSE | **不采用** |

## 7. 方案对比与推荐

### 7.1 备选方案

1. **方案 A（推荐）：任务级 worktree + AgentLoop 每轮 cwd override**
   - 新增 `worktree_records` 注册表、`tasks.worktree`、`WorktreeGit`/`WorktreeRepository`/`WorktreeManager` 端口与 `GitCliWorktree`。
   - 3 个 lead-only 工具 `create_worktree(name, task_id?)`/`remove_worktree(name, discard_changes?)`/`keep_worktree(name)`；创建绑定 pending 任务（不改状态，revision+1）；删除校验 in-progress/dirty/commits，支持 discard；keep 标记保留。
   - `LoopRequest.cwd_override` + `StateMachineAgentLoop` 有效 cwd 注入工具执行与系统提示词；teammate worker 认领带 worktree 任务时解析注册表并设置 override（含 `task_claim` 工具中途认领的下一轮恢复）；worktree 缺失 fail closed 释放认领。
   - 配置 `worktree.enabled`（默认 true）；工具 39 → 42；无协议 DTO 变更。
   - 代价：需要本机 git；每次 git 操作有进程开销；不做自动清理/当前会话切换。
2. **方案 B：仅创建/绑定 worktree，不接入 AgentLoop cwd**
   - 只加工具与管理服务，队友仍在主目录执行；需要人工切目录。
   - 优势：改动小；代价：不满足 s18 “队友在隔离目录执行”与用户“必须接入 AgentLoop”的要求，等价未装配。
3. **方案 C：方案 A + 会话级 EnterWorktree/ExitWorktree + 自动清理/锁 + subagent isolation**
   - 增加当前会话 cwd 持久切换、退出恢复、30 天 sweep、`git worktree lock`、subagent `isolation`、PR/baseRef fresh 配置。
   - 优势：功能最全；代价：范围大、跨恢复/会话 cwd 语义复杂、与本批任务绑定模型重复。

### 7.2 推荐方案

- 推荐 **方案 A**：直接覆盖 s18 核心（独立目录+分支、任务绑定、队友按任务切换 cwd、dirty 保护、keep/remove），与 Claude Code AgentTool isolation / OpenClaude `createAgentWorktree` + cwdOverride / OpenCode SQLite 注册表一致；实现聚焦、可完整测试。
- 默认参数：worktree 根 `.opencreative/worktrees`；分支前缀 `oc-wt/`；基础提交 `HEAD`（记录 `base_commit`）；名称长度 1..=64；工具风险 `create_worktree`/`remove_worktree` 默认 Ask、`keep_worktree` Allow。
- 放弃 B 的原因：无法真正隔离执行；放弃 C 的原因：超出 s18 核心，会话 cwd 持久切换与自动清理需要独立设计与恢复语义。
- 自研边界：注册表仓储、名称校验、dirty/审批/绑定编排与 cwd_override 管道适配；不实现 git 协议、worktree 索引或文件锁。

## 8. 用户确认

- 确认方式：2026-12-28 已调用选项式 `message_user__request_user_input` 提交方案 A/B/C 与工具策略选项，工具返回 `request_user_input is unavailable in Default mode`（Default 模式不提供交互式选项工具）。
- 处理：按 `AGENTS.md` 第 9 节第 8 条记录无法询问原因，并采用推荐方案 A、默认删除保护（`discard_changes=false` 拒绝脏树/领先提交）与推荐工具风险（create/remove Ask、keep Allow）。
- 待确认选项（供用户验收时确认）：Q1 方案 A/B/C（已按 A 实施）；Q2 删除保护（默认拒脏树，需 `discard_changes=true`；已实施） vs 直接 `--force`；Q3 工具风险（create/remove Ask、keep Allow；已实施） vs 全部 Allow。
- 关联 ADR：`docs/adr/0010-worktree-isolation.md`（状态：提议，待用户验收）。

## 9. 实现边界、风险与不采纳项

- 目标：`worktree_records` 表/实体/Mapper/仓储与 `tasks.worktree`；`harness/worktree/`（types/name/ports/manager/git_cli/error/settings）；`worktree.enabled` 配置；`DefaultWorktreeManager` 接入 Harness、`create_worktree`/`remove_worktree`/`keep_worktree` 工具与默认策略；`LoopRequest.cwd_override` 贯穿 Driver 工具执行与系统提示词；teammate worker 认领/手工认领 worktree 任务的 cwd 恢复与退出/缺失处理；文档/ADR/调研与全量测试。
- 非目标：EnterWorktree/ExitWorktree 会话切换、自动合并/PR、自动清理 sweep、`git worktree lock`、subagent isolation 参数、writeScopes、gitignored 复制、LFS/partial clone 特殊处理、协议 DTO/schema 变更。
- 失败/并发/恢复语义：
  1. 创建失败（非 git 仓库/名称冲突/分支已存在/git 报错）：返回明确错误，不写注册表；DB 失败时回滚 git worktree（best-effort）。
  2. 删除保护：任务 in_progress → 拒绝；工作区有未提交文件（含 untracked）或领先 `base_commit` 的提交且 `discard_changes=false` → 拒绝并返回计数；`discard_changes=true` 才 `worktree remove --force` + `branch -D`；删除 pending 任务绑定的 worktree 会同时清空 `tasks.worktree`（revision+1）。
  3. 并发：SQLite 单写者事务 + `(repo_root,name)` 唯一约束；git 命令以固定 argv 执行并设 60s 超时与禁交互环境；同仓库并发 `create_worktree` 的注册表冲突由唯一约束/检查拒绝。
  4. 执行隔离：有 worktree 的任务在 `cwd_override` 下运行工具；文件工具受 `resolve_workspace_path` 约束在 worktree 边界内；`run_command` cwd=worktree；系统提示词 `{{workspace}}` 显示 worktree 路径。
  5. worktree 缺失/已删除：worker fail closed，不回退主目录、不立即释放认领并告警；worker 设置 `last_task_id` 避免轮询重试，退出时 `finish_worker` 释放名下 in_progress 任务，lead 可重新创建/解绑或要求重试。
  6. 重启/崩溃：注册表持久化；worker 重新认领时按需解析路径；不做自动清理与锁回收（后续）。
- 不采纳项：方案 B/C、git2/gix 替代 CLI、overlay/FUSE、自动合并与自动清理、主 checkout 写入硬阻止（文件工具边界已阻止越界；`run_command` 仅 cwd 隔离，shell 内 `cd` 不在本批策略范围）。

## 10. 验收与回归计划

- 验收标准：
  1. 名称校验：合法 `[A-Za-z0-9._-]{1,64}` 通过；空、超过 64、`.`/`..`、含 `/`/`\`、控制字符、空白拒绝。
  2. 生命周期：`create_worktree` 创建 `.opencreative/worktrees/<name>` 与 `oc-wt/<name>` 分支并记录 `base_commit`；绑定 pending 任务 `tasks.worktree=name` 且状态保持 pending、revision+1；重复名称/已绑定/非 pending 任务拒绝；`keep_worktree` 标记 Kept 且继续可用；`remove_worktree` 删除目录与分支并标记 Removed；重建已删除名称可重新激活记录。
  3. 删除保护：in_progress 任务拒绝；dirty 文件或领先提交拒绝并给出计数与提示；`discard_changes=true` 强制删除；删除后 pending 任务绑定清空、completed 任务保留历史绑定。
  4. AgentLoop 装配：`Harness::new` 注册 3 个 worktree 工具（受 `worktree.enabled` 控制）并配置默认策略；teammate/subagent 白名单排除；`LoopRequest.cwd_override` 使工具执行与系统提示词使用 worktree 目录；teammate 自动认领 worktree 任务时在 worktree 中读取/写入（主目录无同名文件），完成后可继续；`task_claim` 中途认领 worktree 任务后下一轮切换 cwd；worktree 缺失时 fail closed（保持认领、不回退主目录，worker 退出时释放）。
  5. 配置/文档：`worktree.enabled` 进入 baseline 种子与 RuntimeConfig（配置总数 107）；工具总数 42；ADR-0010、调研记录与设计文档同步；`cargo xtask schema --check` 通过（无协议变更）。
- 测试层级：
  - 白盒 `src/testing/worktree.rs`：名称校验纯函数与边界值。
  - 仓储/管理器 `tests/worktree_manager.rs`：FakeWorktreeGit + 真实 SQLite，覆盖创建/绑定/重复/保留/删除/dirty/in-use/discard/重建/持久化。
  - 工具/装配 `tests/worktree_tools.rs`：3 工具参数/输出/错误映射、Harness 注册与策略、白名单排除。
  - 运行时 `tests/worktree_agent_cwd.rs`：真实 Harness + teammate worker + RoutingProvider，验证 worktree 任务在隔离目录读写、完成后归属与记录。
  - 真实 git 契约 `tests/worktree_git.rs`（`#[ignore]`，需本机 git）：`GitCliWorktree` 真实创建/分支/脏检测/提交计数/remove/discard；开发时本地执行 `--ignored` 验证。
- 门禁：`cargo fmt --all`、`cargo clippy --workspace --all-targets --offline -- -D warnings`、`cargo test --workspace --offline`、`cargo xtask schema --check`、`cargo xtask check`、`git diff --check`；生产文件 ≤400 行、测试 ≤500 行、生产函数 ≤50 行。提交/推送在用户验收后执行。

## 11. 实施结果与门禁（2026-12-28）

### 11.1 落地清单

- 协议/配置：`oc-protocol` 新增 `CREATE_WORKTREE`/`REMOVE_WORKTREE`/`KEEP_WORKTREE` 工具名常量；新增 `worktree.enabled` 配置（默认 true，`seeds/worktree.rs`，配置总数 107）；`WorktreeSettings` 进入 `HarnessSettings` 与 `RuntimeConfig`。
- 领域层：`harness/worktree/{mod,types,name,ports,git_cli,manager,error}.rs`（`WorktreeGit`/`WorktreeManager` 端口、`GitCliWorktree`、`DefaultWorktreeManager`、名称校验与错误类型）。
- 持久化：`worktree_records` 表（实体/Mapper/baseline/索引）、`WorktreeRepository` + `SqliteWorktreeRepository`、`tasks.worktree` 列与 `TaskRepository::{bind_worktree,clear_worktree_if_pending}`（事务 CAS revision+1、不改任务状态）、`BoardScopedTaskRepository` 透传、`Repositories.worktrees` 装配。
- 工具/策略/装配：`harness/tools/worktree/{mod,create,remove,keep}.rs`、`policy/defaults.rs` 规则分组、`harness/assembly/` 按 `worktree.enabled` 注册并由 `WorktreeManager` 注入；teammate/subagent 白名单排除 3 个工具；`task_list`/`task_get` 展示 worktree。
- AgentLoop：`LoopRequest.cwd_override`、`StateMachineAgentLoop` 每轮有效 cwd 校验与注入（工具执行 cwd + 系统提示词 `{{workspace}}`）、`HarnessError::InvalidWorkingDirectory`（失败码 `invalid_working_directory`）、teammate `task_turn`（自动认领与 `task_claim` 中途认领恢复、worktree 缺失 fail closed）与任务提示 worktree 信息。
- 规模与拆分自检：`assembly.rs` 拆为 `assembly/{mod,parts,runtime,harness,tools,builders}.rs`；`settings.rs` 拆为 `settings/{mod,constants,error,model}.rs`；`runtime_config/resolver.rs` 拆为 `resolver/{mod,pipeline,base_settings,web_search}.rs`；`DefaultWorktreeManager::remove` 与 `bind_worktree`/baseline `create` 抽取辅助函数；所有改动过的生产文件 ≤400 行、测试文件 ≤500 行、生产函数 ≤50 行。

### 11.2 测试与门禁结果

| 检查 | 结果 |
|---|---|
| `cargo fmt --all -- --check` | 通过 |
| `cargo clippy --workspace --all-targets --offline -- -D warnings` | 通过 |
| `cargo test --workspace --offline --exclude oc-sandbox-native` | 通过：404 passed / 96 suites，0 failed（含 s18 新增 `worktree_manager` 4、`worktree_tools` 3、`worktree_agent_cwd` 3、`runtime_config` 6、`tasks` 3、`team_autonomous` 5） |
| `cargo test -p oc-core --offline --test worktree_git -- --ignored` | 通过：2 passed（真实本机 git 创建/脏检测/提交计数/remove/discard） |
| `cargo test --workspace --offline`（完整） | 仅 `oc-sandbox-native` `windows_sandbox` 的 2 个 AppContainer 用例在当前受限宿主环境失败（`CreateProcessW 失败：系统找不到指定的文件。 (os error 2)`）；测试文件已声明宿主禁用 AppContainer 时明确失败，且本次未改动 `oc-sandbox-native`；同 crate 的 Job Object 用例、lib/args 用例通过 |
| `cargo xtask schema --check` | 通过（无协议 DTO/schema 变更） |
| `cargo xtask check` | 通过（含 `cargo doc --workspace --no-deps`） |
| `git diff --check` | 通过 |

### 11.3 状态

- s18 已按方案 A 完整实施并通过上表门禁；用户于 2026-12-29 验收通过，按规范 commit/push。
- 未纳入本批的后续项：`EnterWorktree`/`ExitWorktree` 会话切换、subagent `isolation`、自动 merge/PR、自动清理 sweep、`git worktree lock`、跨进程恢复。
