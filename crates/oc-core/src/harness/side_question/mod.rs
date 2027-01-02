//! `/btw` 一次性侧问：复用会话上下文，但不写消息/事件、不暴露工具。

mod ports;
mod service;
mod settings;

pub use ports::{
    SideQuestionError, SideQuestionFuture, SideQuestionRequest, SideQuestionResult,
    SideQuestionService,
};
pub use service::{DefaultSideQuestionService, SideQuestionDeps};
pub use settings::{
    DEFAULT_SIDE_QUESTION_MAX_OUTPUT_TOKENS, DEFAULT_SIDE_QUESTION_MAX_QUESTION_CHARS,
    MAX_SIDE_QUESTION_MAX_OUTPUT_TOKENS, MAX_SIDE_QUESTION_MAX_QUESTION_CHARS,
    MIN_SIDE_QUESTION_MAX_OUTPUT_TOKENS, MIN_SIDE_QUESTION_MAX_QUESTION_CHARS,
    SideQuestionSettings, SideQuestionSettingsError,
};
