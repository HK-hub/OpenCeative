//! JSON-RPC 方法名常量，客户端、Core 与测试必须引用同一组常量。
/// 执行版本协商、认证与能力交换。
pub const INITIALIZE: &str = "initialize";
/// 返回本地运行时健康状态，不修改任何状态。
pub const RUNTIME_HEALTH: &str = "runtime.health";
/// 注册一个已存在的本地项目目录。
pub const PROJECT_ADD: &str = "project.add";
/// 列出已注册的项目。
pub const PROJECT_LIST: &str = "project.list";
/// 创建绑定项目与固定工作目录的会话。
pub const SESSION_CREATE: &str = "session.create";
/// 以现有顶层会话为源创建分叉会话（复制消息与待办）。
pub const SESSION_FORK: &str = "session.fork";
/// 更新会话元数据（标题、工作模式、Agent Profile）。
pub const SESSION_UPDATE: &str = "session.update";
/// 归档或取消归档会话。
pub const SESSION_ARCHIVE: &str = "session.archive";
/// 软删除会话（保留审计事件，隐藏会话）。
pub const SESSION_DELETE: &str = "session.delete";
/// 读取会话活动时间线的持久化消息历史。
pub const SESSION_MESSAGES: &str = "session.messages";
/// 按标识读取会话。
pub const SESSION_GET: &str = "session.get";
/// 列出全部本地会话。
pub const SESSION_LIST: &str = "session.list";
/// 读取由会话事件投影得到的会话摘要。
pub const SESSION_SUMMARY: &str = "session.summary";
/// 申请会话唯一的 active controller 租约。
pub const SESSION_CONTROLLER_CLAIM: &str = "session.controller.claim";
/// 释放调用方持有的 controller 租约。
pub const SESSION_CONTROLLER_RELEASE: &str = "session.controller.release";
/// 将 controller 租约移交给另一个客户端。
pub const SESSION_CONTROLLER_TRANSFER: &str = "session.controller.transfer";
/// 读取游标之后的会话事件。
pub const EVENT_LIST: &str = "event.list";
/// 建立带游标的实时事件订阅；后续事件通过 `event.notification` 推送。
pub const EVENT_SUBSCRIBE: &str = "event.subscribe";
/// 服务端推送的实时事件通知方法。
pub const EVENT_NOTIFICATION: &str = "event.notification";
/// 服务端推送的瞬时流式增量通知方法（不落库）。
pub const EVENT_DELTA_NOTIFICATION: &str = "event.delta";
/// 慢消费者失步时的重同步通知方法。
pub const EVENT_DESYNC_NOTIFICATION: &str = "event.desync";
/// 启动一轮 Agent 执行并等待完成。
pub const TURN_START: &str = "turn.start";
/// 异步提交一轮 Agent 执行并立即返回 turn 句柄。
pub const TURN_SUBMIT: &str = "turn.submit";
/// 取消指定会话中正在执行的 turn。
pub const TURN_CANCEL: &str = "turn.cancel";
/// 响应待处理工具审批请求。
pub const APPROVAL_RESPOND: &str = "approval.respond";
/// 列出当前待回答的用户问题组。
pub const QUESTION_LIST: &str = "question.list";
/// 提交用户问题组答案。
pub const QUESTION_RESPOND: &str = "question.respond";
/// 列出会话待处理审批请求。
pub const APPROVAL_LIST: &str = "approval.list";
/// 解释一次工具调用的权限决策。
pub const PERMISSION_EXPLAIN: &str = "permission.explain";
/// 手动压缩会话上下文。
pub const SESSION_COMPACT: &str = "session.compact";
/// 执行一条用户显式 Shell 命令（统一经策略、审批、执行环境与审计）。
pub const SESSION_SHELL: &str = "session.shell";
/// 取消指定会话中运行中的用户 Shell 命令。
pub const SESSION_SHELL_CANCEL: &str = "session.shell.cancel";
/// 基于当前会话上下文执行一次不写入历史的侧问。
pub const SESSION_BTW: &str = "session.btw";
/// 列出配置定义。
pub const CONFIG_LIST: &str = "config.list";
/// 按作用域解析单个配置有效值。
pub const CONFIG_GET: &str = "config.get";
/// 写入配置覆盖值。
pub const CONFIG_SET: &str = "config.set";
/// 删除配置覆盖值。
pub const CONFIG_UNSET: &str = "config.unset";
/// 查询配置变更历史。
pub const CONFIG_HISTORY: &str = "config.history";
/// 查询持久化模型调用成本汇总。
pub const RUNTIME_COST: &str = "runtime.cost";
/// 列出 Core 可用的工作模式能力包。
pub const MODE_LIST: &str = "mode.list";
/// 列出可选的 Agent Profile。
pub const AGENT_LIST: &str = "agent.list";
/// 读取会话当前待办清单。
pub const TODO_LIST: &str = "todo.list";
/// 读取会话当前目标。
pub const GOAL_GET: &str = "goal.get";
/// 创建或替换会话目标。
pub const GOAL_SET: &str = "goal.set";
/// 暂停会话目标。
pub const GOAL_PAUSE: &str = "goal.pause";
/// 恢复会话目标并开启新窗口。
pub const GOAL_RESUME: &str = "goal.resume";
/// 清除会话目标。
pub const GOAL_CLEAR: &str = "goal.clear";
/// 列出挂起中的 MCP Elicitation 请求。
pub const MCP_ELICITATION_LIST: &str = "mcp.elicitation.list";
/// 回答挂起中的 MCP Elicitation 请求。
pub const MCP_ELICITATION_RESPOND: &str = "mcp.elicitation.respond";
/// 向会话 Inbox 追加一条 pending 消息。
pub const SESSION_INBOX_ENQUEUE: &str = "session.inbox.enqueue";
/// 列出会话 Inbox 中的 pending 消息。
pub const SESSION_INBOX_LIST: &str = "session.inbox.list";
/// 编辑会话 Inbox 中的 pending 消息。
pub const SESSION_INBOX_EDIT: &str = "session.inbox.edit";
/// 取消会话 Inbox 中的 pending 消息。
pub const SESSION_INBOX_CANCEL: &str = "session.inbox.cancel";
/// 将 pending 消息切换为 steer 模式。
pub const SESSION_INBOX_STEER: &str = "session.inbox.steer";
/// 重排全部 pending 消息顺序。
pub const SESSION_INBOX_REORDER: &str = "session.inbox.reorder";
/// 立即发送 pending 消息（取消当前 turn 后优先投递）。
pub const SESSION_INBOX_SEND_NOW: &str = "session.inbox.send_now";
/// 清除 Inbox 暂停状态并唤醒自动推进。
pub const SESSION_INBOX_RESUME: &str = "session.inbox.resume";
/// 创建会话检查点（消息边界 + 待办/目标 + 可选工作区文件快照）。
pub const SESSION_CHECKPOINT_CREATE: &str = "session.checkpoint.create";
/// 列出会话检查点。
pub const SESSION_CHECKPOINT_LIST: &str = "session.checkpoint.list";
/// 预览恢复到检查点将影响的对话、待办与文件。
pub const SESSION_CHECKPOINT_PREVIEW: &str = "session.checkpoint.preview";
/// 恢复到指定检查点。
pub const SESSION_CHECKPOINT_RESTORE: &str = "session.checkpoint.restore";
/// 删除指定检查点。
pub const SESSION_CHECKPOINT_DELETE: &str = "session.checkpoint.delete";
/// 列出内置与自定义系统提示词模板。
pub const PROMPT_LIST: &str = "prompt.list";
/// 按模板与变量预览渲染后的系统提示词。
pub const PROMPT_PREVIEW: &str = "prompt.preview";
/// 列出长期记忆条目。
pub const MEMORY_LIST: &str = "memory.list";
/// 按标识删除长期记忆。
pub const MEMORY_DELETE: &str = "memory.delete";
/// 列出会话任务板（可过滤状态）。
pub const TASK_LIST: &str = "task.list";
/// 删除会话任务板任务（仍被依赖时拒绝）。
pub const TASK_DELETE: &str = "task.delete";
/// 列出可用技能（内置、用户与项目级）。
pub const SKILL_LIST: &str = "skill.list";
/// 加载技能正文与附带资源索引。
pub const SKILL_LOAD: &str = "skill.load";
/// 列出会话 Cron 定时任务。
pub const CRON_LIST: &str = "cron.list";
/// 删除 Cron 定时任务。
pub const CRON_DELETE: &str = "cron.delete";
/// 立即执行一次 Cron 任务。
pub const CRON_RUN_NOW: &str = "cron.run_now";
/// 暂停 Cron 定时任务。
pub const CRON_PAUSE: &str = "cron.pause";
/// 恢复已暂停的 Cron 定时任务。
pub const CRON_RESUME: &str = "cron.resume";
/// 更新 Cron 定时任务。
pub const CRON_UPDATE: &str = "cron.update";
/// 列出会话后台任务。
pub const BACKGROUND_LIST: &str = "background.list";
/// 读取后台任务输出。
pub const BACKGROUND_OUTPUT: &str = "background.output";
/// 终止后台任务。
pub const BACKGROUND_KILL: &str = "background.kill";
/// 列出可用模型目录（可触发远端刷新）。
pub const MODEL_LIST: &str = "model.list";
/// 列出持久终端会话。
pub const TERMINAL_LIST: &str = "terminal.list";
/// 启动持久终端会话。
pub const TERMINAL_SPAWN: &str = "terminal.spawn";
/// 向终端会话写入输入。
pub const TERMINAL_WRITE: &str = "terminal.write";
/// 读取终端输出增量。
pub const TERMINAL_READ: &str = "terminal.read";
/// 调整终端会话尺寸。
pub const TERMINAL_RESIZE: &str = "terminal.resize";
/// 终止终端会话进程。
pub const TERMINAL_KILL: &str = "terminal.kill";
/// 移除终端会话记录。
pub const TERMINAL_REMOVE: &str = "terminal.remove";
/// 搜索会话工作区文件（只读；用于客户端文件补全）。
pub const WORKSPACE_SEARCH_FILES: &str = "workspace.search_files";
/// 查询会话工作区相对 HEAD 的只读 Git 差异与未跟踪文件列表。
pub const WORKSPACE_GIT_DIFF: &str = "workspace.git_diff";
/// 列出会话事件触发规则。
pub const EVENT_TRIGGER_LIST: &str = "event_trigger.list";
/// 创建会话事件触发规则。
pub const EVENT_TRIGGER_CREATE: &str = "event_trigger.create";
/// 删除会话事件触发规则。
pub const EVENT_TRIGGER_DELETE: &str = "event_trigger.delete";
/// 查询会话所属团队的成员快照（只读）。
pub const TEAM_ROSTER: &str = "team.roster";
/// 列出会话仓库根下的全部 worktree 记录（只读）。
pub const WORKTREE_LIST: &str = "worktree.list";
