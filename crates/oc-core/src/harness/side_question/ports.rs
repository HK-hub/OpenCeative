//! 侧问端口、请求与错误。

use std::future::Future;
use std::pin::Pin;

use super::settings::SideQuestionSettingsError;
use crate::domain::error::StoreError;
use crate::harness::error::HarnessError;
use crate::harness::provider::{CostError, ProviderError};

/// 侧问异步结果类型。
pub type SideQuestionFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 一次侧问请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SideQuestionRequest {
    /// 目标会话。
    pub session_id: String,
    /// 用户问题。
    pub question: String,
}

/// 侧问结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SideQuestionResult {
    /// 模型回答。
    pub answer: String,
}

/// 侧问服务端口。
pub trait SideQuestionService: Send + Sync {
    /// 生成一次不污染会话历史的临时回答。
    fn ask<'a>(
        &'a self,
        request: SideQuestionRequest,
    ) -> SideQuestionFuture<'a, Result<SideQuestionResult, SideQuestionError>>;
}

/// 侧问错误。
#[derive(Debug, thiserror::Error)]
pub enum SideQuestionError {
    /// 会话不存在。
    #[error("会话不存在")]
    SessionNotFound,
    /// 侧问已禁用。
    #[error("侧问功能已禁用")]
    Disabled,
    /// 问题无效。
    #[error("侧问问题无效：{0}")]
    InvalidQuestion(String),
    /// 模型返回空回答。
    #[error("模型未返回侧问回答")]
    EmptyAnswer,
    /// Provider 调用失败。
    #[error(transparent)]
    Provider(#[from] ProviderError),
    /// 账单写入失败。
    #[error(transparent)]
    Cost(#[from] CostError),
    /// 存储失败。
    #[error(transparent)]
    Store(#[from] StoreError),
    /// Harness 作用域或上下文错误。
    #[error(transparent)]
    Harness(#[from] HarnessError),
    /// 设置校验失败。
    #[error(transparent)]
    Settings(#[from] SideQuestionSettingsError),
}
