//! 评测端口：运行器、Provider 工厂、存储工厂与场景加载器。

use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::Arc;

use crate::domain::repositories::Repositories;
use crate::harness::execution::CancelToken;
use crate::harness::provider::ChatProvider;

use super::trials::EvalJudgeVerdict;
use super::types::{EvalError, EvalReport, EvalScenario, EvalSuite};

/// 评测异步结果类型。
pub type EvalFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 评测运行器端口。
pub trait EvalRunner: Send + Sync {
    /// 顺序运行整套评测；单场景失败记入报告，取消返回 [`EvalError::Cancelled`]。
    fn run(
        &self,
        suite: EvalSuite,
        cancel: CancelToken,
    ) -> EvalFuture<'_, Result<EvalReport, EvalError>>;
}

/// 评测场景 Provider 句柄：运行时驱动与场景结束后的完整性校验。
pub struct EvalProviderHandle {
    /// 注入 AgentLoop 的 Provider。
    pub provider: Arc<dyn ChatProvider>,
    /// 场景结束后的校验（例如 cassette 必须全部消费）。
    pub finalize: Option<Box<dyn FnOnce() -> Result<(), EvalError> + Send>>,
}

/// 评测 Provider 工厂端口：为场景构造离线可复现的 Provider。
pub trait EvalProviderFactory: Send + Sync {
    /// 为场景与工作区创建 Provider 句柄。
    fn create(
        &self,
        scenario: &EvalScenario,
        workspace: &Path,
    ) -> EvalFuture<'_, Result<EvalProviderHandle, EvalError>>;
}

/// 评测临时存储工厂端口：每个场景获得隔离的仓储集合。
pub trait EvalStoreFactory: Send + Sync {
    /// 创建一组新的隔离仓储。
    fn create(&self) -> EvalFuture<'_, Result<Repositories, EvalError>>;
}

/// 场景加载器端口。
pub trait ScenarioLoader: Send + Sync {
    /// 从目录加载评测套件。
    fn load(&self, root: &Path) -> EvalFuture<'_, Result<EvalSuite, EvalError>>;
}

/// judge 请求：只暴露场景标识、评分标准与最终回复。
pub struct EvalJudgeRequest<'a> {
    /// 场景定义。
    pub scenario: &'a EvalScenario,
    /// 本次试验的最终回复。
    pub final_response: &'a str,
    /// 场景配置的评分标准。
    pub rubric: &'a str,
    /// 试验序号（从 1 开始）。
    pub trial: u32,
}

/// LLM-as-judge 端口：返回通过与否及理由；实现必须把解析失败视为失败。
pub trait EvalJudge: Send + Sync {
    /// 对一次场景试验评分。
    fn judge<'a>(
        &'a self,
        request: EvalJudgeRequest<'a>,
        cancel: CancelToken,
    ) -> EvalFuture<'a, Result<EvalJudgeVerdict, EvalError>>;
}
