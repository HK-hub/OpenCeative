# 40 子代理 Worktree 隔离（`isolation: worktree`）

- 状态：已实施并验证（2026-12-31，方案 A；选项工具不可用，按规则记录后采用推荐方案）
- 关联调研：`docs/research/20261231-subagent-worktree-isolation.md`
- 关联 ADR：`docs/adr/0049-subagent-worktree-isolation.md`
- 覆盖范围：`oc-core::harness::subagent`、`tools/subagent`、`harness/assembly/tools.rs` 与测试/文档。

## 1. 目标与非目标

### 1.1 目标

1. `subagent` 工具新增可选参数 `isolation: "none" | "worktree"`（默认 `none`）；工具描述明确告知模型何时使用（并行会修改同一仓库时）。
2. `isolation="worktree"` 时由 `WorktreeManager` 创建临时 worktree（名称 `subagent-<uuid>`，目录 `<repo_root>/.opencreative/worktrees/<name>`，分支 `oc-wt/<name>`），并通过 `LoopRequest.cwd_override` 让子代理全部工具执行、系统提示词 `{{workspace}}`、环境事件都落在 worktree 中。
3. 完成（成功/失败/取消）后统一结算：`remove(discard_changes=false)` 成功→无改动自动清理；返回 `Dirty`→`keep` 标记保留并返回路径/分支与未提交文件/提交计数。
4. 续聊继承隔离语义：从最新 `SubagentStarted` 事件读取 `isolation`/`worktree` 元数据；worktree 仍可用则复用，已清理则新建；`SubagentStarted/Completed` 记录 worktree 结果。
5. `worktree.enabled=false` 或 worktree 管理器缺失时，`isolation="worktree"` 必须 fail closed（`IsolationUnavailable`），禁止静默回退主工作区。
6. 不新增协议 DTO/RPC/schema 变更、不新增数据库表/列、不新增依赖。

### 1.2 非目标

- 不实现自动 merge/PR、`EnterWorktree/ExitWorktree` 会话级切换、跨进程 worktree lock、自动过期清理扫描。
- 不改变默认 `none` 行为与现有 `create_worktree/remove_worktree/keep_worktree` 工具语义。
- 不实现工作区文件复制（gitignored 文件）或外部 VCS。

## 2. 领域模型与接口

```rust
/// 子代理隔离模式。
pub enum SubagentIsolation { None, Worktree }
impl SubagentIsolation {
    pub fn as_str(self) -> &'static str; // "none" | "worktree"
    pub fn parse(raw: &str) -> Option<Self>;
}

/// 已结束子代理的 worktree 结算结果。
pub struct SubagentWorktree {
    pub name: String,
    pub path: String,
    pub branch: String,
    pub retained: bool,
    pub dirty_files: u32,
    pub dirty_commits: u32,
}
```

- `SubagentRequest` 增加 `isolation: SubagentIsolation`（默认由工具解析为 `None`）。
- `SubagentSnapshot`/`SubagentOutcome` 增加 `worktree: Option<SubagentWorktree>`。
- `SubagentRuntime` 增加 `worktrees: Option<Arc<dyn WorktreeManager>>`（组合根注入 `Harness.worktree`）。
- `SubagentError` 增加 `IsolationUnavailable(String)` 与 `WorktreeUnavailable { session_id, reason }`（稳定错误面）。

## 3. 生命周期顺序

```text
subagent(isolation=worktree)
  ├─ 校验请求/类型/深度/并发槽位
  ├─ SubagentStart Hook（阻断则不创建 worktree）
  ├─ WorktreeManager::create({ board_session_id=parent, name=subagent-<uuid>, task_id=None })
  ├─ 创建子会话（fork_context 可选）；失败则 cleanup 强制移除并返回错误
  ├─ SubagentStarted 事件（增加 isolation / worktree / worktree_path / worktree_branch）
  ├─ build_loop_for：提示词 workspace 使用 worktree 路径
  ├─ run_child(cwd_override=worktree_path)
  ├─ 统一结算 worktree：
  │    remove(discard_changes=false) → Ok：retained=false（自动清理）
  │    Dirty{files,commits}         → keep()；retained=true，记录 files/commits
  │    其他错误                      → keep() 并告警；retained=true（不删用户数据）
  ├─ SubagentCompleted 事件（增加 worktree 结果字段）
  └─ 同步返回/后台通知携带 worktree 结果（保留时含 path/branch）
```

## 4. 续聊（resume）与元数据

- `SubagentStarted` payload 新增：`isolation`、`worktree`（名称）、`worktree_path`、`worktree_branch`（仅隔离时）。
- `prepare_resume` 扫描父会话事件取**最新**一条匹配子会话 id 的 `SubagentStarted`：`subagent_type`、`isolation`、`worktree`。
- 若 `isolation=worktree`：
  1. `WorktreeManager::list(parent.cwd)` 找到同名且状态 `Active|Kept` 且目录存在的记录 → 复用（`cwd_override` 指向该路径，不再新建）。
  2. 否则新建临时 worktree（新名称），保证续聊仍在隔离工作区运行。
  3. 若 `worktree.enabled=false` 或 manager 不可用 → `IsolationUnavailable` fail closed。
- 续聊完成同样执行 worktree 结算；`emit_started` 写入新的元数据以更新后续扫描。

## 5. 并发、取消、恢复与安全

- 名称生成：`subagent-` + `Uuid::new_v4().simple()`（≤64 字符，满足 `validate_worktree_name`）；并发创建经 `WorktreeManager::create` 唯一性保护，冲突返回明确错误。
- 取消/失败：worktree 结算在子循环结束后始终执行（含取消），无改动自动清理、有改动保留；结算失败仅告警并优先保留（不强制删除）。
- 子代理被 `kill` 或后台完成：同样在 `run_background_worker` 中结算并写入快照/通知。
- 工具体执行仍受既有策略/审批/Hook/沙箱约束；worktree 只是 cwd 边界，不替代执行环境沙箱。
- 管理类工具（`create_worktree/remove_worktree/keep_worktree/...`）继续因子代理白名单排除，子代理不能越权删除他人 worktree。
- 清理仅通过 `remove(discard_changes=false)`，禁止默认 `discard_changes=true` 删除可能含用户改动的目录。

## 6. 配置与协议

- 复用 `worktree.enabled` 配置（默认 true）；无新增配置键。
- 工具 schema 新增 `isolation` 枚举与描述；不改变 `oc-protocol` DTO/RPC，`PROTOCOL_VERSION` 保持 `0.1.0`。
- 事件 payload 仅追加已存在的 `event_payload` 常量化键（在 `constants.rs` 新增 `ISOLATION`/`WORKTREE`/`WORKTREE_PATH`/`WORKTREE_BRANCH` 等常量，避免裸字符串）。

## 7. 测试与验收

- `tests/subagent_worktree.rs`：
  - `isolation=worktree` 创建 worktree、子代理工具写入发生在 worktree 目录而非主工作区；无改动时记录 `Removed` 且结果 `retained=false`。
  - 子代理在 worktree 中产生改动/提交时结果 `retained=true`、包含 path/branch 与计数，记录状态 `Kept`。
  - `worktree.enabled=false` 时请求隔离 fail closed，不创建 worktree/不创建子会话。
  - 续聊复用仍可用的 worktree；已自动清理时新建 worktree；缺元数据/无隔离的子代理续聊行为不变。
  - 失败/取消路径仍执行结算（无改动清理）。
- 更新既有 subagent 快照/通知断言（新增 worktree 字段为 `None` 时输出不变）。
- 门禁：fmt、Clippy、workspace tests、`cargo xtask schema --check`、`cargo xtask check`。
