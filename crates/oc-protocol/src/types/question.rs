//! AskUserQuestion 工具协议：问题、选项、答案与交互 RPC DTO。

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// 选择题的答案数量类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum QuestionSelectionMode {
    /// 单选。
    Single,
    /// 多选。
    Multiple,
}

/// 单个选项；`title` 为选项标题，`content` 为选项说明，`recommended` 标记推荐项。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AskQuestionOption {
    /// 选项稳定标识（问题内唯一）。
    pub id: String,
    /// 选项标题。
    pub title: String,
    /// 选项说明内容。
    #[serde(default)]
    pub content: String,
    /// 是否推荐。
    #[serde(default)]
    pub recommended: bool,
}

/// 单个问题。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AskQuestionItem {
    /// 问题稳定标识（整组唯一）。
    pub id: String,
    /// 问题标题。
    pub title: String,
    /// 问题说明/背景。
    #[serde(default)]
    pub description: String,
    /// 单选或多选。
    pub selection_mode: QuestionSelectionMode,
    /// 选项列表。
    pub option_items: Vec<AskQuestionOption>,
}

/// 单个问题的回答。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AskQuestionAnswer {
    /// 对应问题标识。
    pub question_id: String,
    /// 选中的选项标识；自定义回答时可省略。
    #[serde(default)]
    pub selected_option_ids: Vec<String>,
    /// 用户自己输入的答案。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_answer: Option<String>,
}

/// 整组问题的完整回答与最终补充。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AskUserQuestionResult {
    /// 每题答案（顺序与问题一致）。
    pub answers: Vec<AskQuestionAnswer>,
    /// 全部问题回答后的补充说明。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supplement: Option<String>,
}

/// 等待用户回答的问题组。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PendingQuestion {
    /// 问题组标识。
    pub id: String,
    /// 所属会话。
    pub session_id: String,
    /// 问题列表。
    pub questions: Vec<AskQuestionItem>,
    /// 过期时间（UTC Unix 毫秒）；`None` 表示一直等待用户作答。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at_ms: Option<u64>,
    /// 创建时间（UTC Unix 毫秒）。
    pub created_at_ms: u64,
}

/// `question.list` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct QuestionListParams {
    /// 目标会话。
    pub session_id: String,
}

/// `question.list` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct QuestionListResult {
    /// 当前待回答问题组。
    pub questions: Vec<PendingQuestion>,
}

/// `question.respond` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct QuestionRespondParams {
    /// 目标会话。
    pub session_id: String,
    /// 问题组标识。
    pub question_id: String,
    /// 调用方客户端标识。
    pub client_id: String,
    /// controller 租约 epoch。
    pub lease_epoch: u64,
    /// 全部问题的回答。
    pub answers: Vec<AskQuestionAnswer>,
    /// 可选最终补充回答。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supplement: Option<String>,
}

/// `question.respond` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct QuestionRespondResult {
    /// 是否成功匹配并解决待回答问题组。
    pub resolved: bool,
}
