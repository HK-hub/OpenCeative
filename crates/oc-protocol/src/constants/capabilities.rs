//! Core 在握手时声明的能力标识，客户端与测试必须引用这些常量。
/// 客户端可从事件游标继续读取会话事件。
pub const EVENTS_CURSOR: &str = "events.cursor";
/// 客户端可申请、释放或移交会话 controller 租约。
pub const CONTROLLER_LEASE: &str = "controller.lease";
/// 客户端可注册与查询本地项目。
pub const PROJECT_MANAGE: &str = "project.manage";
/// 客户端可创建与查询会话。
pub const SESSION_MANAGE: &str = "session.manage";
/// 客户端可以启动 Agent turn 并接收 turn 结果。
pub const AGENT_TURN: &str = "agent.turn";
/// 客户端可以响应工具审批请求。
pub const TOOL_APPROVAL: &str = "tool.approval";
/// 客户端可以接收并回答 `ask_user_question` 交互问题。
pub const TOOL_QUESTION: &str = "tool.question";
/// Core 支持将长会话压缩为追加式摘要事件。
pub const CONTEXT_COMPACTION: &str = "context.compaction";
/// 客户端可执行并取消用户显式 Shell 命令。
pub const SESSION_SHELL: &str = "session.shell";
/// 客户端可执行不写入历史的 `/btw` 一次性侧问。
pub const SESSION_BTW: &str = "session.btw";
/// 客户端可读写数据库配置中心。
pub const CONFIG_MANAGE: &str = "config.manage";
/// 客户端可查询持久化模型调用账单。
pub const COST_LEDGER: &str = "cost.ledger";
/// 客户端可读取并控制会话目标（Goal）。
pub const GOAL_MANAGE: &str = "goal.manage";
/// 客户端可查询工作区文件（用于 `@` 文件补全等只读能力）。
pub const WORKSPACE_SEARCH: &str = "workspace.search_files";
/// 客户端可查询会话工作区的只读 Git 差异（`/diff`）。
pub const WORKSPACE_GIT_DIFF: &str = "workspace.git_diff";
/// 客户端可管理持久终端会话。
pub const TERMINAL_SESSIONS: &str = "terminal.sessions";
/// 客户端可管理事件触发规则。
pub const EVENT_TRIGGER_MANAGE: &str = "event_trigger.manage";
/// 客户端可只读查看团队花名册。
pub const TEAM_ROSTER: &str = "team.roster";
/// 客户端可只读查询会话仓库的 worktree 记录。
pub const WORKTREE_LIST: &str = "worktree.list";
