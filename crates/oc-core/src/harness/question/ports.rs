//! 用户提问端口：工具只依赖该接口，不感知事件仓储与 RPC。

use std::future::Future;
use std::pin::Pin;

use oc_protocol::AskUserQuestionResult;
use tokio::sync::watch;

use super::error::QuestionError;
use super::types::QuestionRequest;

/// 用户提问网关端口。
pub trait QuestionGateway: Send + Sync {
    /// 发起问题组并等待用户回答；取消、超时或通道关闭必须返回对应错误。
    fn ask(
        &self,
        request: QuestionRequest,
        cancel: watch::Receiver<bool>,
    ) -> Pin<Box<dyn Future<Output = Result<AskUserQuestionResult, QuestionError>> + Send + '_>>;
}
