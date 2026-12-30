//! 用户提问组件：`ask_user_question` 的校验、跨连接等待代理与事件记录。
//!
//! 工具执行器通过 [`QuestionGateway`] 发起问题并阻塞等待；RPC 层通过
//! [`QuestionBroker`] 列出待回答问题组并提交答案。问题组在等待期间以
//! `question_requested` 事件持久化，解决/过期/取消时追加 `question_resolved`，
//! 保证重连后可从事件与 `question.list` 恢复交互状态。

mod broker;
mod constants;
mod error;
mod ports;
mod settings;
mod types;
mod validation;

pub use broker::QuestionBroker;
pub use constants::{
    MAX_CUSTOM_ANSWER_CHARS, MAX_OPTION_CONTENT_CHARS, MAX_OPTION_ID_CHARS, MAX_OPTION_TITLE_CHARS,
    MAX_OPTIONS_PER_QUESTION, MAX_QUESTION_DESCRIPTION_CHARS, MAX_QUESTION_ID_CHARS,
    MAX_QUESTION_TITLE_CHARS, MAX_QUESTIONS, MAX_SUPPLEMENT_CHARS, QUESTION_STATUS_CANCELLED,
    QUESTION_STATUS_EXPIRED, QUESTION_STATUS_PENDING, QUESTION_STATUS_RESOLVED,
};
pub use error::QuestionError;
pub use ports::QuestionGateway;
pub use settings::{
    DEFAULT_QUESTION_TIMEOUT_MS, MAX_QUESTION_TIMEOUT_MS, MIN_QUESTION_TIMEOUT_MS,
    QUESTION_TIMEOUT_DISABLED_MS, QuestionSettings, QuestionSettingsError,
};
pub use types::{QuestionRecord, QuestionRequest, QuestionResolveOutcome, QuestionStatus};
pub use validation::{validate_answers, validate_questions};
