//! 子代理模型解析端口与默认父感知实现。

mod resolver;

use oc_protocol::Session;

use crate::harness::model_policy::ModelExecutionPolicy;

use super::ports::SubagentFuture;
use super::types::{SubagentError, SubagentProfile, SubagentRequest};

pub use resolver::ParentAwareSubagentModelResolver;

/// 子代理模型解析端口。
pub trait SubagentModelResolver: Send + Sync {
    /// 按请求 > 画像 > 父当前模型解析并校验模型策略。
    fn resolve<'a>(
        &'a self,
        request: &'a SubagentRequest,
        profile: &'a SubagentProfile,
        parent: &'a Session,
    ) -> SubagentFuture<'a, Result<ModelExecutionPolicy, SubagentError>>;
}
