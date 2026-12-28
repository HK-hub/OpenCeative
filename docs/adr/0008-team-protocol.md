# ADR-0008：结构化团队协议（消息优先级、shutdown/plan 握手与审批冒泡）

- 状态：提议（待用户验收）
- 日期：2026-12-28
- 决策者：OpenCreative 团队 + 用户验收确认（方案 A，2026-12-28）
- 取代：无（在 ADR-0007 基础上增量扩展；不改变对外协议 DTO）

## 背景

ADR-0007 已落地 SQLite 持久团队、成员、邮箱与多轮 teammate worker。Harness 清单 s16 要求补齐结构化团队协议：多来源消息优先级与防饥饿、lead 对 teammate 的协作式 shutdown、teammate 向 lead 的计划审批握手、以及 teammate 审批向 lead 人类审批通道的冒泡。调研见 `docs/research/20261228-team-protocol.md`：Claude Code Agent Teams 区分 lead/teammate 并支持计划审批与权限提示冒泡；OpenClaude/Qwen 使用专用 `shutdown_response`/`plan_approval_response` 工具而非自由文本；AgentScope 将子代理审批投影到 leader；Microsoft Agent Framework ADR-0049、OpenAI Agents SDK 与 LangGraph Interrupt 均要求超时/取消 fail closed。本项目复用现有 SQLite/SeaORM、`ApprovalGateway`/`ApprovalBroker`、`TurnRegistry`、邮箱与统一工具管线，不引入新第三方依赖。

约束：SQLite 是唯一真相源；开发期只维护单一 baseline；内部不做兼容；审批决定只能由持有有效 controller 租约的人类通道解析；团队消息与计划正文一律视为不可信数据；不改变对外协议 DTO/schema（`PROTOCOL_VERSION` 保持 `2026-12-28.1`）。

## 备选方案

| 方案 | 内容 | 代价 | 结论 |
|---|---|---|---|
| A（推荐） | 持久请求表 + 阻塞式 shutdown/plan 握手 + 消息优先级分层 + 人类审批冒泡 | 阻塞握手占用请求方 turn；新增请求表与 4 个工具 | **采用** |
| B | 异步邮箱式协议（立即返回 request_id，后台计时器过期） | 需要后台过期任务、响应消息状态与去重；计划审批门禁弱 | 不采用 |
| C | 扩展 `send_message` 结构化 JSON | 非法状态可表达（teammate 发起 shutdown）；自由文本解析脆弱 | 不采用 |
| D | 仅做优先级与审批冒泡 | 不满足 s16 完整目标 | 不采用 |

## 决策

### 1. 消息优先级与防注入

1. `team_messages` 增加 `priority`（整数，`Control=0 > Lead=1 > Peer=2`）：`ShutdownRequest`/`PlanApprovalRequest` 为 `Control`，lead 发送的普通消息为 `Lead`，成员间消息与结果回传为 `Peer`。
2. `claim_pending_messages` 在同一事务内先取最小 priority（最高优先级层），只领取该层内按 `created_at_ms`/`rowid` FIFO 的消息并写入 `delivered_at_ms`；低优先级层不会被高优先级消息饿死。
3. `<teammate-message>` 信封对载荷中的同名标签做转义（`defang_envelope_tags`），防止伪造信封或提前闭合；`plan_approval_request` 注入时追加密文提示声明载荷不可信。

### 2. team_requests 持久化与事务语义

1. 单一 baseline 新增 `team_requests`：`id` 主键、`team_id`（外键团队级联）、`kind`（`shutdown`/`plan_approval`）、`requester_session_id`/`requester_name`、`target_session_id`/`target_name`、`status`（`pending`/`approved`/`rejected`/`expired`/`cancelled`）、`payload`、`resolution`、`created_at_ms`、`expires_at_ms`、`resolved_at_ms`；索引 `idx_team_requests_team_status(team_id, kind, status)` 与 `idx_team_requests_team_created(team_id, created_at_ms)`。
2. DDD 分层：`domain::repositories::TeamRequestRepository` 端口挂到 `Repositories.team_requests`；新增实体 `entities/team_request.rs`、Mapper 双向映射与 `SqliteTeamRequestRepository`。
3. 仓储语义：
   - `create_request` 在事务内校验团队存在、发起方/目标属于团队且互不相同，并检查同团队同类别同发起方同目标是否已有 `pending`（重复返回 `DuplicatePending`）；
   - `resolve_request` 原子迁移：已终态返回 `AlreadyResolved` 并保留首次决定；对 `Approved`/`Rejected` 在 `expires_at_ms < now` 时落为 `Expired` 并返回 `Expired`；否则写入目标状态与 `resolution`/`resolved_at_ms`；
   - `cancel_pending_requests` 将团队全部 `pending` 置为 `cancelled`；`list_requests` 按创建时间排序。
4. `TeamRequestInsert::Created` 使用 `Box<TeamRequest>` 降低枚举体积；`TeamRequestResolution` 保留完整记录供等待方/调用方读取。

### 3. 协作式 shutdown 握手

1. lead 工具 `shutdown_teammate(to, reason?)` 调用 `TeamManager::request_shutdown`：校验 lead 身份与目标成员活跃/worker 在线，创建 `shutdown` 请求（`expires_at_ms = now + team.shutdown_grace_ms`），登记 `oneshot` 等待者后投递最高优先级 `ShutdownRequest` 控制消息并唤醒目标 worker。
2. teammate 工具 `shutdown_response(request_id, approve, reason?)` 调用 `respond_shutdown`：校验请求属于本成员且仍 `pending`；批准时置 `Approved` 并触发 `graceful_rx=true`（当前 turn 结束后 worker 进入终态 `Stopped`）；拒绝必须提供非空原因，置 `Rejected` 并继续工作。
3. lead 侧 `select!` 等待响应、宽限超时或调用方取消：超时将请求置 `Expired` 并强制取消 teammate turn、写 `Cancelled`；取消置 `Cancelled`（不强制停止）。响应与超时并发时由仓储 `AlreadyResolved` 保证首次决定生效，不重复强制停止。

### 4. 计划审批握手

1. teammate 工具 `submit_plan(plan, summary?)` 调用 `TeamManager::submit_plan`：校验成员身份与正文长度，创建 `plan_approval` 请求（`expires_at_ms = now + team.plan_approval_timeout_ms`），登记 `oneshot` 等待者后向 lead 投递 `PlanApprovalRequest` 并触发 lead 邮箱投递。
2. lead 工具 `plan_approval_response(request_id, approve, feedback?)` 调用 `resolve_plan`：校验 lead 身份、请求属于本团队且 `pending`，原子写入 `Approved`/`Rejected` 后唤醒等待方；阻塞中的 `submit_plan` 返回结构化 `TeamPlanDecision`（批准附带反馈，拒绝返回 feedback 供修订后重新提交）。
3. 超时/取消均 fail closed：等待方将请求置 `Expired`/`Cancelled` 并返回对应错误；lead 响应与超时竞争时以仓储原子结果为准，绝不返回“已批准”。

### 5. 审批冒泡与安全边界

1. `ApprovalGateway` 增加 `approval_scope(session_id) -> Option<ApprovalScope>` 默认实现返回 `None`；`ApprovalScope { session_id, origin_label }` 表示审批的承载会话与来源标签。
2. `TeamApprovalGateway` 仅装配到 teammate 的 `AgentBuildContext`（受 `team.permission_bubbling` 控制）：返回 lead 会话 scope，将 prompt 的 `session_id` 改写为 lead，并读取 lead 当前 controller 的 `lease_epoch` 写入 `controller_epoch`；不改变参数摘要、`call_index`、过期时间与单次使用语义。
3. `DefaultToolExecutor` 依据 scope 将 `ApprovalRecord` 写入 lead 会话并记录 `origin_session_id`（teammate 会话）与 `origin_label`（teammate 名称）；`ApprovalRequested`/`ApprovalResolved` 事件写入 lead 会话，事件载荷带 origin 字段；审批摘要标注“队友 <name> 的工具 ...”。
4. `approval.respond` 仍以 lead 会话的 controller 租约与 epoch 校验后写入仓储并唤醒 broker；teammate/peer/lead 模型生成的普通文本或团队消息不能解析审批。`team.permission_bubbling=false` 时审批归属与事件保持 teammate 本地会话。

### 6. 配置、工具与协议兼容

1. 新增 3 条 `team.*` 配置（baseline 配置总数 101 → 104）：`team.permission_bubbling`（boolean，默认 true）、`team.shutdown_grace_ms`（duration_ms，默认 30000，100..=600000）、`team.plan_approval_timeout_ms`（duration_ms，默认 600000，100..=3600000）。
2. 新增 4 个工具（内置工具 34 → 38）归入 `tools/team/`：`shutdown_teammate`（Medium → Ask）、`shutdown_response`/`submit_plan`/`plan_approval_response`（Low → Allow）；teammate 白名单排除 `shutdown_teammate`/`plan_approval_response`，subagent 白名单排除全部团队工具。
3. 不修改 `oc-protocol` DTO/schema 与 `PROTOCOL_VERSION`；团队协议工具与消息均在 Core 内部领域层实现。

## 测试与验收

- 仓储契约 `tests/team_protocol_persistence.rs`：优先级分层领取、唯一 pending、原子解析/过期/取消、旧库拒绝由既有建库测试覆盖。
- 运行时 `tests/team_protocol_shutdown.rs`/`tests/team_protocol_plan.rs`：批准优雅停止（Stopped）、拒绝继续工作、宽限超时强制停止、计划阻塞审批/拒绝反馈/超时 fail closed、角色校验与未知请求拒绝。
- 审批冒泡 `tests/team_approval.rs`/`tests/team_approval_local.rs`：lead 会话归属与 origin 记录/事件、错误 session/epoch 拒绝、Deny 不产生文件副作用、关闭冒泡本地回退。
- 白盒 `src/testing/team.rs` 与工具测试 `tests/team_tools.rs`、配置测试 `tests/runtime_config.rs` 同步更新。

## 后果与风险

- 阻塞握手会占用 lead/teammate 当前 turn；通过显式超时与取消令牌限定等待上限。
- pending 请求在进程重启后不会重建 `oneshot` 等待者；重启后响应工具会因无有效等待/已过期而拒绝并落终态，不伪造完成。跨重启恢复留待后续阶段。
- 不包含 s17 任务 owner/claim/revision、s18 worktree 隔离、跨进程消息总线与 RPC/UI 管理端点。
