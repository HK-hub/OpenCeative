//! 文案表：以「键 → 中文 / 英文」三元组集中定义全部界面文案。
//!
//! 关键不变量：枚举 `Text` 与两张语言表由同一个宏展开生成，
//! 因此不可能出现「新增键漏翻译」或「翻译表引用已删除键」的漂移。
//! 模板内使用 `{0}`、`{1}` 占位符表示运行期参数，禁止在调用点拼接半句中文。

/// 生成 `Text` 枚举与双语查表函数。
macro_rules! text_table {
    ($($(#[$meta:meta])* $key:ident => ($zh:expr, $en:expr),)*) => {
        /// 界面文案键。
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Text {
            $($(#[$meta])* $key,)*
        }

        impl Text {
            /// 返回该键在指定语言下的模板。
            pub(crate) fn translate(self, locale: super::Locale) -> &'static str {
                match self {
                    $(Self::$key => match locale {
                        super::Locale::ZhCn => $zh,
                        super::Locale::EnUs => $en,
                    },)*
                }
            }
        }
    };
}

text_table! {
    /// 应用标题。
    AppTitle => ("OpenCreative", "OpenCreative"),
    /// 侧栏标题。
    Sessions => ("会话", "Sessions"),
    /// 空会话列表。
    NoSessions => ("暂无会话", "No sessions"),
    /// 输入框占位。
    ComposerPlaceholder => (
        "输入消息，/ 命令，@ 文件，$ 技能（Enter 发送 · Ctrl+P 命令 · Ctrl+O 转录）",
        "Message, / commands, @ files, $ skills (Enter send · Ctrl+P commands · Ctrl+O transcript)"
    ),
    /// 连接中。
    Connecting => ("正在连接 Core…", "Connecting to Core…"),
    /// 已连接。
    Connected => ("已连接", "Connected"),
    /// 重连中。
    Reconnecting => ("连接断开，正在重连…", "Disconnected, reconnecting…"),
    /// 连接失败。
    Failed => ("连接失败", "Connection failed"),
    /// 状态栏重连标记。
    ReconnectingShort => ("重连中", "reconnecting"),
    /// 审批弹窗标题。
    ApprovalTitle => ("工具调用审批", "Tool approval"),
    /// 允许一次。
    AllowOnce => ("允许一次", "Allow once"),
    /// 本会话允许。
    AllowSession => ("本会话允许", "Allow for session"),
    /// 拒绝。
    Deny => ("拒绝", "Deny"),
    /// 提问弹窗标题。
    QuestionTitle => ("需要你的回答", "Your answer is needed"),
    /// 自定义答案。
    CustomAnswer => ("自定义答案", "Custom answer"),
    /// 补充回答。
    Supplement => ("补充说明", "Additional notes"),
    /// 提交。
    Submit => ("提交", "Submit"),
    /// 模型选择。
    ModelPicker => ("选择模型", "Select model"),
    /// 模式选择。
    ModePicker => ("选择工作模式", "Select mode"),
    /// Agent 选择。
    AgentPicker => ("选择 Agent", "Select agent"),
    /// 会话选择。
    SessionPicker => ("选择会话", "Select session"),
    /// 控制权冲突标题。
    ConflictTitle => ("另一客户端已持有该会话的控制权", "Another client holds this session"),
    /// 接管控制权。
    Takeover => ("接管控制权", "Take over control"),
    /// 只读查看。
    ReadOnly => ("只读查看", "View read-only"),
    /// 取消。
    Cancel => ("取消", "Cancel"),
    /// 帮助。
    Help => ("帮助", "Help"),
    /// 转录浮层标题。
    TranscriptTitle => ("转录（Esc · ↑↓ · PgUp/PgDn）", "Transcript (Esc · Up/Down · PgUp/PgDn)"),
    /// 命令面板标题。
    CommandPaletteTitle => ("命令面板", "Command palette"),
    /// 选择器空列表。
    EmptyList => ("（空）", "(empty)"),
    /// 命令面板无匹配。
    NoMatchingCommand => ("（无匹配命令）", "(no matching command)"),
    /// 空转录提示。
    EmptyTranscript => ("开始对话：输入消息后按 Enter 发送", "Start chatting: type a message and press Enter"),
    /// 工具运行中。
    ToolRunning => ("运行中", "running"),
    /// 工具完成。
    ToolCompleted => ("已完成", "completed"),
    /// 工具失败。
    ToolFailed => ("失败", "failed"),
    /// 工具取消。
    ToolCancelled => ("已取消", "cancelled"),
    /// 队列提示。
    QueuedHint => ("已加入队列", "Queued"),
    /// 退出。
    Quit => ("退出", "Quit"),
    /// 思考中。
    Thinking => ("正在思考…", "Thinking…"),
    /// 附件数量。
    AttachmentCount => ("[{0} 个附件]", "[{0} attachment(s)]"),
    /// 控制器：控制中。
    ControllerActive => ("控制中", "controlling"),
    /// 控制器：控制中带 epoch。
    ControllerActiveEpoch => ("控制中#{0}", "controller #{0}"),
    /// 控制器：只读。
    ControllerReadOnly => ("只读", "read-only"),
    /// 控制器：未取得控制权。
    ControllerNone => ("未取得控制权", "no control"),
    /// 控制器：未持有（状态行简写）。
    ControllerUnclaimed => ("未取得", "unclaimed"),
    /// 控制器 epoch 数值。
    ControllerEpochValue => ("控制权 {0}", "controller epoch {0}"),
    /// 默认模型占位。
    DefaultModelLabel => ("默认模型", "default model"),
    /// 默认值占位。
    DefaultLabel => ("默认", "default"),
    /// 标签：会话。
    LabelSession => ("会话", "session"),
    /// 标签：模式。
    LabelMode => ("模式", "mode"),
    /// 标签：模型。
    LabelModel => ("模型", "model"),
    /// 标签：Agent。
    LabelAgent => ("Agent", "agent"),
    /// 标签：权限。
    LabelPermission => ("权限", "permission"),
    /// 标签：工作目录。
    LabelWorkspace => ("工作区", "workspace"),
    /// 标签：账单。
    LabelBilling => ("账单", "billing"),
    /// 账单摘要行。
    CostSummary => (
        "请求 {0} · 输入 {1} · 输出 {2} · 成本 {3} USD",
        "requests {0} · in {1} · out {2} · cost {3} USD"
    ),
    /// 无账单数据。
    NoBilling => ("暂无账单", "no billing data"),
    /// 状态栏模型段。
    StatusModelBadge => ("│ {0} · {1} · {2} · {3}:{4} ", "│ {0} · {1} · {2} · {3}: {4} "),
    /// 状态栏用量段。
    StatusUsageBadge => ("│ {0} tok · {1}$ ", "│ {0} tok · {1}$ "),
    /// 状态栏控制段。
    StatusControllerBadge => ("│ {0} ", "│ {0} "),
    /// 状态栏重连段。
    StatusReconnectBadge => ("│ {0}", "│ {0}"),
    /// 状态详情分段（标签 + 值）。
    StatusPart => ("{0} {1}", "{0} {1}"),
    /// 状态详情整行（分段以竖线分隔）。
    StatusDetailLine => (
        "{0} | {1} | {2} | {3} | {4} | {5} | {6} | {7}",
        "{0} | {1} | {2} | {3} | {4} | {5} | {6} | {7}"
    ),
    /// 新会话默认标题。
    NewSessionTitle => ("新会话", "New session"),
    /// 审批风险行。
    ApprovalRiskLine => ("风险：{0} · 调用 {1}", "risk: {0} · call {1}"),
    /// 冲突持有者行。
    ConflictHolderLine => ("当前持有者：{0}（epoch {1}）", "current holder: {0} (epoch {1})"),
    /// 帮助：编辑键位。
    HelpLineComposer => (
        "Enter 发送 · Shift+Enter/Ctrl+J 换行 · Esc 取消 turn/关闭浮层",
        "Enter send · Shift+Enter/Ctrl+J newline · Esc cancel turn/close overlay"
    ),
    /// 帮助：导航键位。
    HelpLineNavigation => (
        "Ctrl+P 命令面板 · Ctrl+O 转录 · Ctrl+B 侧栏 · PgUp/PgDn 滚动",
        "Ctrl+P command palette · Ctrl+O transcript · Ctrl+B sidebar · PgUp/PgDn scroll"
    ),
    /// 帮助：输入键位。
    HelpLineEditing => (
        "Ctrl+C 清空/取消/二次退出 · Tab 接受补全 · ↑↓ 历史/补全",
        "Ctrl+C clear/cancel/quit · Tab accept completion · Up/Down history"
    ),
    /// 帮助：关闭提示。
    HelpCloseHint => ("Esc / Enter 关闭", "Esc / Enter to close"),
    /// 提问：自定义前缀。
    QuestionCustomPrefix => ("自定义：", "custom: "),
    /// 提问：自定义占位。
    QuestionCustomPlaceholder => ("(Tab 输入)", "(Tab to edit)"),
    /// 提问：补充前缀。
    QuestionSupplementPrefix => ("补充说明（Enter 提交）：", "notes (Enter submits): "),
    /// 提问：底部提示。
    QuestionFooterHint => (
        "Tab 切换选项/自定义 · Enter 下一题 · 末题 Enter 提交 · Esc 关闭",
        "Tab switch option/custom · Enter next · Enter submits on last · Esc close"
    ),
    /// 提问：推荐标记。
    QuestionRecommended => ("（推荐）", " (recommended)"),
    /// 提问：单选模式。
    QuestionModeSingle => ("单选", "single"),
    /// 提问：多选模式。
    QuestionModeMultiple => ("多选", "multiple"),
    /// 提示：无活动会话。
    NoticeNoActiveSession => ("当前没有活动会话", "no active session"),
    /// 提示：只读不可发送。
    NoticeReadOnlySend => ("当前为只读查看，无法发送消息", "read-only view: cannot send messages"),
    /// 提示：只读不可修改会话。
    NoticeReadOnlyUpdate => ("当前为只读查看，无法修改会话", "read-only view: cannot update the session"),
    /// 提示：只读不可审批。
    NoticeReadOnlyApproval => (
        "当前为只读查看，无法处理审批",
        "read-only view: cannot respond to approvals"
    ),
    /// 提示：只读不可回答。
    NoticeReadOnlyAnswer => (
        "当前为只读查看，无法回答问题",
        "read-only view: cannot answer questions"
    ),
    /// 提示：只读不可取消。
    NoticeReadOnlyCancel => (
        "当前为只读查看，无法取消 turn",
        "read-only view: cannot cancel the turn"
    ),
    /// 提示：只读不可压缩。
    NoticeReadOnlyCompact => (
        "当前为只读查看，无法压缩上下文",
        "read-only view: cannot compact context"
    ),
    /// 提示：已切换为只读查看。
    NoticeReadOnlyChosen => ("以只读方式查看会话", "viewing session in read-only mode"),
    /// 提示：无可用项目。
    NoticeNoProjects => ("没有可用项目，无法新建会话", "no project available to create a session"),
    /// 提示：正在新建会话。
    NoticeCreatingSession => ("正在新建会话…", "creating session…"),
    /// 提示：模型目录为空。
    NoticeEmptyModels => ("模型目录为空或尚未加载", "model catalog is empty or not loaded yet"),
    /// 提示：模式列表为空。
    NoticeEmptyModes => ("模式列表为空或尚未加载", "mode list is empty or not loaded yet"),
    /// 提示：Agent 列表为空。
    NoticeEmptyAgents => ("Agent 列表为空或尚未加载", "agent list is empty or not loaded yet"),
    /// 提示：尚未打开会话。
    NoticeSessionNotOpen => ("尚未打开会话", "no session opened yet"),
    /// 提示：语言已切换。
    NoticeLangToggled => ("已切换语言：{0}", "language switched: {0}"),
    /// 提示：主题已切换。
    NoticeTheme => ("主题：{0}", "theme: {0}"),
    /// 提示：未知命令。
    NoticeUnknownCommand => (
        "未知命令：/{0}（输入 /help 查看可用命令）",
        "unknown command: /{0} (type /help for the command list)"
    ),
    /// 提示：权限模式已切换。
    NoticePermissionMode => ("权限模式：{0}", "permission mode: {0}"),
    /// 提示：正在压缩上下文。
    NoticeCompacting => ("正在压缩上下文…", "compacting context…"),
    /// 提示：上下文已压缩。
    NoticeCompacted => ("上下文已压缩", "context compacted"),
    /// 提示：无需压缩。
    NoticeNothingToCompact => ("无需压缩", "nothing to compact"),
    /// 提示：配置已更新。
    NoticeConfigUpdated => ("已更新配置：{0}", "config updated: {0}"),
    /// 提示：controller 申请失败。
    NoticeControllerFailed => ("controller 申请失败：{0}", "controller claim failed: {0}"),
    /// 提示：已接管控制权。
    NoticeTakeoverDone => ("已接管控制权", "control taken over"),
    /// 提示：已切换模型。
    NoticeModelSwitched => ("已切换模型：{0}", "model switched: {0}"),
    /// 提示：二次退出确认。
    NoticeQuitConfirm => ("再按一次 Ctrl+C 退出", "press Ctrl+C again to quit"),
    /// 提示：消息已排队。
    NoticeMessageQueued => ("消息已加入队列", "message queued"),
    /// 提示：已请求取消。
    NoticeCancelRequested => ("已请求取消当前 turn", "cancellation requested for the current turn"),
    /// 提示：无运行中 turn。
    NoticeNoRunningTurn => ("当前没有运行中的 turn", "no running turn to cancel"),
    /// 提示：未连接 Core。
    NoticeNotConnected => ("尚未连接 Core", "not connected to Core"),
    /// 失败模板。
    FailureLine => ("{0}失败：{1}", "{0} failed: {1}"),
    /// 操作：通用调用。
    CtxCall => ("调用", "call"),
    /// 操作：加载项目。
    CtxLoadProjects => ("加载项目", "load projects"),
    /// 操作：注册项目。
    CtxAddProject => ("注册项目", "register project"),
    /// 操作：加载会话。
    CtxLoadSessions => ("加载会话", "load sessions"),
    /// 操作：读取会话。
    CtxReadSession => ("读取会话", "read session"),
    /// 操作：新建会话。
    CtxCreateSession => ("新建会话", "create session"),
    /// 操作：接管控制权。
    CtxTakeover => ("接管控制权", "take over control"),
    /// 操作：发送消息。
    CtxSubmitTurn => ("发送消息", "send message"),
    /// 操作：排队消息。
    CtxEnqueue => ("排队消息", "queue message"),
    /// 操作：取消 turn。
    CtxCancelTurn => ("取消 turn", "cancel turn"),
    /// 操作：更新会话。
    CtxUpdateSession => ("更新会话", "update session"),
    /// 操作：写入配置。
    CtxSetConfig => ("写入配置", "write config"),
    /// 操作：压缩上下文。
    CtxCompact => ("压缩上下文", "compact context"),
    /// 操作：刷新审批。
    CtxRefreshApprovals => ("刷新审批", "refresh approvals"),
    /// 操作：刷新问题。
    CtxRefreshQuestions => ("刷新问题", "refresh questions"),
    /// 操作：加载模型目录。
    CtxLoadModels => ("加载模型目录", "load model catalog"),
    /// 操作：加载模式列表。
    CtxLoadModes => ("加载模式列表", "load mode list"),
    /// 操作：加载 Agent 列表。
    CtxLoadAgents => ("加载 Agent 列表", "load agent list"),
    /// 操作：加载技能列表。
    CtxLoadSkills => ("加载技能列表", "load skill list"),
    /// 操作：搜索文件。
    CtxSearchFiles => ("搜索文件", "search files"),
    /// 操作：提交审批。
    CtxRespondApproval => ("提交审批", "submit approval"),
    /// 操作：提交回答。
    CtxRespondQuestion => ("提交回答", "submit answer"),
}
