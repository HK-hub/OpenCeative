//! 扩展副作用（T2/T3）：Inbox、检查点、面板、权限、配置、终端、附件与通知。
use super::settings::LocalSettings;
use oc_protocol::MessageAttachment;
/// 扩展副作用集合。
#[derive(Debug)]
pub enum EffectExt {
    /// 刷新 Inbox 队列。
    LoadInbox(String),
    /// 编辑 Inbox 项。
    InboxEdit {
        /// 目标会话。
        session_id: String,
        /// 当前 epoch。
        lease_epoch: u64,
        /// 待编辑项。
        item_id: String,
        /// 新文本。
        content: String,
        /// 新附件（省略保留）。
        attachments: Option<Vec<MessageAttachment>>,
    },
    /// 取消 Inbox 项。
    InboxCancel {
        /// 目标会话。
        session_id: String,
        /// 当前 epoch。
        lease_epoch: u64,
        /// 目标项。
        item_id: String,
    },
    /// 将 Inbox 项标记为 steer。
    InboxSteer {
        /// 目标会话。
        session_id: String,
        /// 当前 epoch。
        lease_epoch: u64,
        /// 目标项。
        item_id: String,
    },
    /// 立即发送 Inbox 项。
    InboxSendNow {
        /// 目标会话。
        session_id: String,
        /// 当前 epoch。
        lease_epoch: u64,
        /// 目标项。
        item_id: String,
    },
    /// 重排 Inbox 顺序。
    InboxReorder {
        /// 目标会话。
        session_id: String,
        /// 当前 epoch。
        lease_epoch: u64,
        /// 新的完整 pending 顺序。
        item_ids: Vec<String>,
    },
    /// 恢复被暂停的 Inbox。
    InboxResume {
        /// 目标会话。
        session_id: String,
        /// 当前 epoch。
        lease_epoch: u64,
    },
    /// 载入检查点列表。
    LoadCheckpoints(String),
    /// 预览检查点恢复影响。
    PreviewCheckpoint {
        /// 目标会话。
        session_id: String,
        /// 检查点标识。
        checkpoint_id: String,
    },
    /// 恢复到检查点。
    RestoreCheckpoint {
        /// 目标会话。
        session_id: String,
        /// 当前 epoch。
        lease_epoch: u64,
        /// 检查点标识。
        checkpoint_id: String,
        /// 是否恢复对话。
        restore_conversation: bool,
        /// 是否恢复工作区。
        restore_workspace: bool,
        /// 是否恢复待办。
        restore_todos: bool,
    },
    /// 手动创建检查点。
    CreateCheckpoint {
        /// 目标会话。
        session_id: String,
        /// 当前 epoch。
        lease_epoch: u64,
        /// 可选标签。
        label: Option<String>,
    },
    /// 分叉会话。
    ForkSession {
        /// 源会话。
        session_id: String,
        /// 当前 epoch。
        lease_epoch: u64,
        /// 可选新标题。
        title: Option<String>,
    },
    /// 载入会话面板数据（todo/task/goal/cron/background）。
    LoadPanels(String),
    /// 载入目录数据（长期记忆与会话事件触发规则）。
    LoadCatalog {
        /// 目标会话。
        session_id: String,
    },
    /// 载入内置提示词模板。
    LoadPrompts,
    /// 预览提示词模板装配结果。
    PreviewPrompt {
        /// 模板标识。
        template_id: String,
        /// 渲染用工作区路径。
        workspace: String,
        /// 会话工作模式。
        mode: String,
    },
    /// 按需加载技能正文与资源清单。
    LoadSkillBody {
        /// 项目标识。
        project_id: String,
        /// 技能名。
        name: String,
    },
    /// 删除一条长期记忆。
    DeleteMemory {
        /// 记忆标识。
        id: String,
    },
    /// 删除一条会话事件触发规则。
    DeleteTrigger {
        /// 目标会话。
        session_id: String,
        /// 触发规则标识。
        trigger_id: String,
    },
    /// 载入挂起中的 MCP elicitation。
    LoadMcpElicitations,
    /// 响应一条 MCP elicitation。
    RespondMcp {
        /// 请求标识。
        id: String,
        /// 用户动作。
        action: oc_protocol::McpElicitationActionDto,
    },
    /// 解释工具在当前会话作用域下的权限处置。
    ExplainTool {
        /// 目标会话。
        session_id: String,
        /// 工具名。
        tool_name: String,
    },
    /// 解释待审批调用的命中规则。
    ExplainApproval {
        /// 目标会话。
        session_id: String,
        /// 审批请求标识（用于把解释写回审批浮层）。
        approval_id: String,
        /// 工具名。
        tool_name: String,
        /// 工具参数 JSON 文本。
        arguments: String,
    },
    /// 以指定用户消息为边界分叉会话。
    ForkAtMessage {
        /// 源会话。
        session_id: String,
        /// 当前 epoch。
        lease_epoch: u64,
        /// 边界消息标识。
        message_id: String,
        /// 分叉后是否继续打开检查点面板以回退文件。
        restore_files: bool,
    },
    /// 把转录导出为 Markdown 文件。
    ExportFile {
        /// 目标路径。
        path: String,
        /// Markdown 正文。
        content: String,
    },
    /// 查询会话工作区的只读 Git 差异（`/diff`）。
    LoadGitDiff {
        /// 目标会话。
        session_id: String,
        /// 可选相对路径过滤。
        path: Option<String>,
    },
    /// 查询 Core 运行健康状态（`/doctor`）。
    LoadHealth,
    /// 查询持久化用量/账单汇总（`/usage`、`/cost`）。
    LoadUsage {
        /// 限定会话；`None` 表示全局汇总。
        session_id: Option<String>,
    },
    /// 查询会话上下文与统计（`/context`）。
    LoadContext {
        /// 目标会话。
        session_id: String,
    },
    /// 查询 hooks 配置定义与生效值（`/hooks`）。
    LoadHooks {
        /// 目标会话；用于解析会话作用域覆盖。
        session_id: Option<String>,
    },
    /// 查询团队花名册（`/team` 或 Team 面板）。
    LoadTeam {
        /// 目标会话。
        session_id: String,
    },
    /// 查询当前仓库的 worktree 记录（`/worktrees` 面板）。
    LoadWorktrees {
        /// 目标会话。
        session_id: String,
    },
    /// 用外部编辑器编辑当前输入草稿（主循环挂起/恢复终端）。
    OpenEditor {
        /// 编辑器初始文本。
        initial: String,
    },
    /// 设置会话目标。
    GoalSet {
        /// 目标会话。
        session_id: String,
        /// 当前 epoch。
        lease_epoch: u64,
        /// 目标描述。
        objective: String,
    },
    /// 暂停会话目标。
    GoalPause {
        /// 目标会话。
        session_id: String,
        /// 当前 epoch。
        lease_epoch: u64,
    },
    /// 恢复会话目标。
    GoalResume {
        /// 目标会话。
        session_id: String,
        /// 当前 epoch。
        lease_epoch: u64,
    },
    /// 清除会话目标。
    GoalClear {
        /// 目标会话。
        session_id: String,
        /// 当前 epoch。
        lease_epoch: u64,
    },
    /// 删除任务板条目。
    TaskDelete {
        /// 目标会话。
        session_id: String,
        /// 任务标识。
        task_id: String,
    },
    /// 暂停 Cron 任务。
    CronPause {
        /// 目标会话。
        session_id: String,
        /// 调度标识。
        schedule_id: String,
    },
    /// 恢复 Cron 任务。
    CronResume {
        /// 目标会话。
        session_id: String,
        /// 调度标识。
        schedule_id: String,
    },
    /// 立即执行 Cron 任务。
    CronRunNow {
        /// 目标会话。
        session_id: String,
        /// 当前 epoch。
        lease_epoch: u64,
        /// 调度标识。
        schedule_id: String,
    },
    /// 删除 Cron 任务。
    CronDelete {
        /// 目标会话。
        session_id: String,
        /// 调度标识。
        schedule_id: String,
    },
    /// 终止后台任务。
    BackgroundKill {
        /// 任务标识。
        task_id: String,
    },
    /// 读取后台任务输出。
    BackgroundOutput {
        /// 任务标识。
        task_id: String,
        /// 起始偏移。
        offset: u64,
    },
    /// 载入权限规则（会话上下文）。
    LoadPermissionRules {
        /// 会话标识。
        session_id: String,
    },
    /// 写回权限规则（会话作用域）。
    SavePermissionRules {
        /// 会话标识。
        session_id: String,
        /// 规则数组。
        rules: serde_json::Value,
    },
    /// 载入配置定义列表。
    LoadConfigDefinitions,
    /// 读取配置当前有效值（用于编辑预填）。
    LoadConfigValue {
        /// 配置键。
        key: String,
        /// 会话上下文。
        session_id: Option<String>,
    },
    /// 写入用户作用域配置。
    SaveUserConfig {
        /// 配置键。
        key: String,
        /// 新值。
        value: serde_json::Value,
    },
    /// 持久化本地 TUI 偏好。
    SaveSettings(Box<LocalSettings>),
    /// 列出终端会话。
    TerminalList {
        /// 会话标识。
        session_id: String,
    },
    /// 启动终端会话。
    TerminalSpawn {
        /// 关联会话。
        session_id: String,
        /// 可选启动命令（首个 token 为程序）。
        command: Option<String>,
        /// 列数。
        cols: u16,
        /// 行数。
        rows: u16,
    },
    /// 向终端写入输入。
    TerminalWrite {
        /// 终端标识。
        terminal_id: String,
        /// base64 编码的输入字节。
        data_base64: String,
    },
    /// 增量读取终端输出。
    TerminalRead {
        /// 终端标识。
        terminal_id: String,
        /// 读取游标。
        after_cursor: u64,
    },
    /// 终止终端。
    TerminalKill {
        /// 终端标识。
        terminal_id: String,
    },
    /// 移除终端记录。
    TerminalRemove {
        /// 终端标识。
        terminal_id: String,
    },
    /// 调整终端尺寸。
    TerminalResize {
        /// 终端标识。
        terminal_id: String,
        /// 列数。
        cols: u16,
        /// 行数。
        rows: u16,
    },
    /// 执行用户显式 Shell 命令（`!` 模式）。
    ShellExecute {
        /// 目标会话。
        session_id: String,
        /// 当前 controller epoch。
        lease_epoch: u64,
        /// 客户端生成的 Shell 标识。
        shell_id: String,
        /// 待执行命令。
        command: String,
    },
    /// 取消运行中的用户 Shell。
    ShellCancel {
        /// 目标会话。
        session_id: String,
        /// 当前 controller epoch。
        lease_epoch: u64,
        /// 目标 Shell 标识。
        shell_id: String,
    },
    /// 执行 `/btw` 一次性侧问。
    SideQuestion {
        /// 目标会话。
        session_id: String,
        /// 当前 controller epoch。
        lease_epoch: u64,
        /// 侧问问题。
        question: String,
    },
    /// 读取本地文件并作为附件加入输入框。
    AttachFile {
        /// 文件路径。
        path: String,
    },
    /// 通过 OSC 52 复制文本到剪贴板（主循环直接输出）。
    CopyText(String),
    /// 发送桌面通知（主循环按终端能力降级输出）。
    Notify {
        /// 标题。
        title: String,
        /// 正文。
        body: String,
    },
}
