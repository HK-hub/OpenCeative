//! 子代理管理端口：类型发现、委派与后台子代理生命周期管理。

use std::future::Future;
use std::pin::Pin;

use tokio::sync::watch;

use super::types::{
    SubagentError, SubagentLaunch, SubagentProfileInfo, SubagentRequest, SubagentResumeRequest,
    SubagentSnapshot,
};

/// 子代理异步结果类型。
pub type SubagentFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 子代理管理端口。
pub trait SubagentManager: Send + Sync {
    /// 列出可用子代理类型（名称、说明），按名称排序。
    fn profiles(&self) -> Vec<SubagentProfileInfo>;

    /// 委派一次子代理任务。
    ///
    /// `request.run_in_background=false` 时同步等待最终结果并用 `cancel` 作为
    /// 子循环取消信号；`true` 时立即返回初始快照并在后台运行（使用独立取消
    /// 信号，不随父 turn 取消，需通过 [`kill`](Self::kill) 终止）。
    fn spawn(
        &self,
        request: SubagentRequest,
        cancel: watch::Receiver<bool>,
    ) -> SubagentFuture<'_, Result<SubagentLaunch, SubagentError>>;

    /// 续聊已有子代理会话：复用其消息历史与类型元数据，追加新任务。
    ///
    /// 子会话必须属于 `parent_session_id`；运行中或深度超限时拒绝。
    fn resume(
        &self,
        request: SubagentResumeRequest,
        cancel: watch::Receiver<bool>,
    ) -> SubagentFuture<'_, Result<SubagentLaunch, SubagentError>>;

    /// 列出父会话创建的后台子代理快照（按启动时间排序）。
    fn list(&self, parent_session_id: &str) -> Vec<SubagentSnapshot>;

    /// 等待指定后台子代理进入终态或超时；`session_ids` 为空表示等待该父会话全部后台子代理。
    ///
    /// `wait_ms=0` 立即返回快照；跨父会话或不存在的子会话返回
    /// [`SubagentError::UnknownSubagent`]。
    fn wait(
        &self,
        parent_session_id: &str,
        session_ids: &[String],
        wait_ms: u64,
    ) -> SubagentFuture<'_, Result<Vec<SubagentSnapshot>, SubagentError>>;

    /// 终止运行中的后台子代理；返回是否找到并发出取消信号（已终态、重复请求或跨会话返回 false）。
    fn kill(&self, parent_session_id: &str, session_id: &str) -> bool;
}
