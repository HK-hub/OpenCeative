//! 用户提问组件的输入上限与事件状态常量。

/// 单次提问允许的最大问题数量。
pub const MAX_QUESTIONS: usize = 12;
/// 单个问题允许的最大选项数量。
pub const MAX_OPTIONS_PER_QUESTION: usize = 12;
/// 问题标识最大字符数。
pub const MAX_QUESTION_ID_CHARS: usize = 64;
/// 选项标识最大字符数。
pub const MAX_OPTION_ID_CHARS: usize = 64;
/// 问题标题最大字符数。
pub const MAX_QUESTION_TITLE_CHARS: usize = 200;
/// 问题说明最大字符数。
pub const MAX_QUESTION_DESCRIPTION_CHARS: usize = 2_000;
/// 选项标题最大字符数。
pub const MAX_OPTION_TITLE_CHARS: usize = 160;
/// 选项说明最大字符数。
pub const MAX_OPTION_CONTENT_CHARS: usize = 1_000;
/// 单题自定义答案最大字符数。
pub const MAX_CUSTOM_ANSWER_CHARS: usize = 4_000;
/// 全部问题后的补充回答最大字符数。
pub const MAX_SUPPLEMENT_CHARS: usize = 4_000;

/// `question_resolved` 事件状态：用户已提交答案。
pub const QUESTION_STATUS_RESOLVED: &str = "resolved";
/// `question_resolved` 事件状态：等待超时。
pub const QUESTION_STATUS_EXPIRED: &str = "expired";
/// `question_resolved` 事件状态：运行取消。
pub const QUESTION_STATUS_CANCELLED: &str = "cancelled";
/// 待回答问题组持久化状态：等待用户回答。
pub const QUESTION_STATUS_PENDING: &str = "pending";
/// 恢复后问题过期且无实时等待者时写入的工具结果占位文本。
pub(super) const EXPIRED_TOOL_RESULT: &str = "用户提问已过期，未取得回答；请根据当前上下文继续。";
