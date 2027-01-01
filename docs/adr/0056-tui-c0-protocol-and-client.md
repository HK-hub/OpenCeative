# ADR-0056：TUI 客户端 C0 协议扩展与 `oc-client` 架构

- 状态：已接受（2027-01-01，C0 + T1 已实施）
- 关联调研：`docs/research/20270101-tui-deep-research.md`、`docs/research/20270101-client-readiness-tui-desktop.md`
- 关联设计：`docs/design/48-TUI客户端架构与实施计划.md`

## 背景

启动 TUI 客户端前发现 `oc-client` 仅提供 `connect/initialize/health/subscribe_events/call`，缺少类型化 RPC、自动重连/游标续订/desync 处理、Core 启动器、controller 冲突接管与共享事件投影；协议层缺少会话元数据更新、历史消息读取与工作区文件搜索 RPC，导致“切换模式/Agent、恢复会话历史、`@` 文件补全”无法在不绕过架构的前提下实现。

## 决策

1. **协议新增（`PROTOCOL_VERSION` 保持 `0.1.0`）**：
   - `session.update`（`SessionUpdateParams/Result`）：controller 有效 epoch 可更新 `title`/`mode`/`agent_profile`（`clear_agent_profile` 清空）；事务内追加 `EventKind::SessionUpdated`，同步投影 `SessionSummary.title`。
   - `session.messages`（`SessionIdParams -> SessionMessagesResult`）：读取活动时间线消息历史，供客户端恢复转录与工具结果。
   - `workspace.search_files`（`WorkspaceSearchParams -> WorkspaceSearchResult`）：Core 复用 `ignore` 遍历会话 `cwd`（跳过 `.git`、遵循 gitignore），返回相对路径/评分；作为 `WorkspaceFileSearcher` 端口注入，默认实现 `IgnoreWorkspaceFileSearcher`。
   - 能力常量 `WORKSPACE_SEARCH`、`TERMINAL_SESSIONS`、`EVENT_TRIGGER_MANAGE`；配置键常量 `oc_protocol::config_keys::{HARNESS_DEFAULT_MODEL, PERMISSION_MODE}`。
2. **`oc-client` 扩展**：拆分为 `transport`（`LocalClient`，`from_stream` 可测试）、`client`（`CoreClient` 连接管理 + 自动重连一次重试）、`api/*`（类型化方法）、`events`（`EventStream` 持久事件/增量/desync 归一与游标续订）、`controller`（`ensure_controller`/`takeover_controller`/`release_controller`，冲突时由 UI 显式选择接管或只读）、`launch`（连接既有 Core 或拉起 `opencreative-core serve`，随机 Token 仅经 `OPENCREATIVE_TOKEN` 环境变量传递，退出终止自启子进程）、`projection`（共享 `SessionProjection` reducer：去重/流式合并/`StreamReset`/desync/快照重建）。
3. **TUI 客户端（`apps/tui`，包 `oc-tui`，二进制 `opencreative-tui`）**：`ratatui 0.30.2` + `crossterm 0.29.0` + `unicode-width`/`unicode-segmentation`；Elm 风格 `AppEvent -> update -> Effect`；`Runtime` 异步执行 RPC/事件流；TUI 仅依赖 `oc-client`/`oc-protocol`。
4. **TUI 文案层**：`apps/tui/src/i18n/` 以「键 → 中/英模板」单一定义源展开 `Text` 枚举与查表函数（新增键必然同时具备两种语言）；用户可见提示统一用 `LocalizedText`（键 + 参数）保存并在绘制时按当前 locale 渲染，因此异步副作用层不持有语言、`/lang` 切换后不会残留旧文案。权限模式取值集中在 `PermissionMode` 枚举，避免命令层与配置层散落字面量。
5. **测试**：`crates/oc-cli/tests/client_contract.rs`（真实 Core 二进制 + 类型化 RPC + 事件流 `SessionUpdated` + controller 冲突/接管 + 关闭清理）；`crates/oc-client/tests/projection.rs`；`apps/tui/tests/update.rs`、`apps/tui/tests/snapshot.rs`（TestBackend + insta）与 `apps/tui/tests/i18n.rs`（双语渲染、嵌套占位符、权限模式解析）。

## 备选方案

- 客户端直接本地读文件做 `@` 补全：绕过 Core 工作区/worktree 语义且未来远程客户端不可用；改为 `workspace.search_files` RPC。
- controller 增加 TTL/心跳：改动持久化与多客户端语义；现有 `session.controller.transfer` 已支持显式接管，先由客户端冲突对话框触发接管/只读。
- 在 TUI 内实现事件 reducer：未来 Desktop/其他客户端会重复实现；下沉 `oc-client::projection` 共享。

## 后果

- 正面：客户端与 Core 保持单向依赖；C0 类型化 SDK 与共享投影可被未来 CLI/Desktop 复用；TUI 具备可测试的 reducer、快照与真实 Core 契约测试。
- 风险/限制：`ToolCallCompleted` 事件不含工具结果正文，实时卡片仅展示状态与参数，完整结果在会话快照/历史消息刷新后展示；TUI 本地偏好（主题/语言/键位）目前仅命令行/运行时切换，持久化配置留待 T3；`session.update` 不改变消息历史。
