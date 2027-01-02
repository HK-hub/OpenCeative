//! 模态浮层枚举：当前打开的浮层及其必要的运行态。
//!
//! 只承载「哪个浮层打开、选中到哪一项」这类可渲染状态；
//! 键位处理与副作用分发分别在 `app::keys_*` 与 `app::runtime_*`。

use oc_protocol::{ApprovalRequest, CheckpointPreview, SessionController};

use super::confirm::{DeleteConfirm, StopConfirm};
use super::context::ContextView;
use super::diff::DiffView;
use super::hooks::HooksView;
use super::panel::CatalogKind;
use super::panel::PanelKind;
use super::panel::SettingsTab;
use super::prompt::PromptState;
use super::question::QuestionForm;
use super::search::SearchMatch;
use crate::app::shell::ShellOutputView;
use crate::app::side_question::SideQuestionView;
use crate::app::status_line::StatusItem;

/// 模态浮层。
#[derive(Debug, Clone)]
pub enum Overlay {
    /// 帮助。
    Help,
    /// 命令面板。
    CommandPalette {
        /// 过滤查询。
        query: String,
        /// 选中下标。
        selected: usize,
    },
    /// 会话切换。
    SessionPicker {
        /// 过滤关键字。
        query: String,
        /// 选中下标。
        selected: usize,
    },
    /// 模型选择。
    ModelPicker {
        /// 选中下标。
        selected: usize,
    },
    /// 模式选择。
    ModePicker {
        /// 选中下标。
        selected: usize,
    },
    /// Agent 选择。
    AgentPicker {
        /// 选中下标。
        selected: usize,
    },
    /// 审批弹窗。
    Approval {
        /// 待审批请求。
        approval: ApprovalRequest,
        /// 规则解释（可选）。
        explain: Option<String>,
        /// 选中动作（0 允许一次，1 本会话允许，2 拒绝，3 始终允许）。
        selected: usize,
    },
    /// 提问表单。
    Question(QuestionForm),
    /// 控制权冲突。
    Conflict {
        /// 当前持有者。
        controller: SessionController,
        /// 选中动作（0 接管，1 只读，2 取消）。
        selected: usize,
    },
    /// 转录 pager（只读全文）。
    Transcript {
        /// 顶部行偏移。
        scroll: usize,
    },
    /// Inbox 队列面板。
    Inbox {
        /// 选中下标。
        selected: usize,
    },
    /// 检查点选择器（`/rewind`）。
    Checkpoints {
        /// 选中下标。
        selected: usize,
    },
    /// 检查点恢复预览。
    CheckpointPreview {
        /// 预览结果。
        preview: Box<CheckpointPreview>,
        /// 选中动作（0 全部恢复，1 仅对话，2 取消）。
        selected: usize,
    },
    /// 转录搜索结果。
    Search {
        /// 查询串。
        query: String,
        /// 命中列表。
        matches: Vec<SearchMatch>,
        /// 选中下标。
        selected: usize,
    },
    /// 会话面板（Todo / Task / Goal / Cron / Background / Subagents）。
    Panel {
        /// 面板类别。
        kind: PanelKind,
        /// 选中下标。
        selected: usize,
    },
    /// 主题选择器。
    ThemePicker {
        /// 选中下标。
        selected: usize,
    },
    /// 权限规则页。
    Rules {
        /// 选中下标。
        selected: usize,
    },
    /// 设置页。
    Settings {
        /// 当前标签。
        tab: SettingsTab,
        /// 选中下标。
        selected: usize,
    },
    /// 终端面板。
    Terminal,
    /// 文本输出查看器（后台任务输出）。
    TextOutput {
        /// 标题。
        title: crate::i18n::Text,
        /// 行内容。
        lines: Vec<String>,
        /// 滚动偏移。
        scroll: usize,
    },
    /// 纯文本转录 pager（`/raw`，便于复制）。
    RawTranscript {
        /// 顶部行偏移。
        scroll: usize,
    },
    /// 输入历史搜索（Ctrl+R）。
    HistorySearch {
        /// 查询串。
        query: String,
        /// 命中的历史下标（最新在前）。
        matches: Vec<usize>,
        /// 选中下标。
        selected: usize,
    },
    /// 单行输入浮层。
    Prompt(PromptState),
    /// 状态栏条目选择器（`/statusline`）。
    Statusline {
        /// 当前草稿条目顺序（仅含已启用条目）。
        items: Vec<StatusItem>,
        /// 目录内选中下标。
        selected: usize,
    },
    /// 消息级回溯选择器（`/backtrack`）。
    Backtrack {
        /// 选中的用户消息下标。
        selected: usize,
    },
    /// 目录浏览面板（`/prompts` `/skills` `/memory` `/triggers` `/mcp` `/tools`）。
    Catalog {
        /// 面板类别。
        kind: CatalogKind,
        /// 选中下标。
        selected: usize,
    },
    /// 工作区差异查看器（`/diff`）。
    Diff(DiffView),
    /// 运行诊断（`/doctor`）。
    Health(oc_protocol::HealthResult),
    /// 用量与账单（`/usage`、`/cost`）。
    Usage(oc_protocol::RuntimeCostResult),
    /// 上下文统计（`/context`）。
    Context(ContextView),
    /// Hook 配置列表（`/hooks`）。
    Hooks(HooksView),
    /// 转录时间线（`/timeline`）。
    Timeline {
        /// 选中的转录条目下标。
        selected: usize,
    },
    /// 删除会话确认（`/delete`）。
    DeleteConfirm(DeleteConfirm),
    /// 终止本会话后台/终端任务确认（`/stop`）。
    StopConfirm(StopConfirm),
    /// 用户 Shell 输出（`!` 模式）。
    ShellOutput(ShellOutputView),
    /// `/btw` 侧问回答浮层。
    SideQuestion(SideQuestionView),
    /// 终端图片预览。
    ImagePreview,
}
