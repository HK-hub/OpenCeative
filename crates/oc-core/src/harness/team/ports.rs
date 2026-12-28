//! Agent Teams 端口：工具与组合根只依赖该接口。

use std::future::Future;
use std::pin::Pin;

use tokio::sync::watch;

use super::error::TeamError;
use super::requests::{
    TeamPlanDecision, TeamPlanResolveRequest, TeamPlanSubmitRequest, TeamShutdownOutcome,
    TeamShutdownRequest, TeamShutdownResponseRequest,
};
use super::types::{
    TeamMember, TeamMessage, TeamRoster, TeamSendReceipt, TeamSendRequest, TeamSpawnRequest,
};

/// 团队管理异步结果类型。
pub type TeamFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 团队创建、消息邮箱与成员生命周期端口。
pub trait TeamManager: Send + Sync {
    /// 由顶层 lead 会话创建命名 teammate，返回已注册成员快照并启动 worker。
    fn spawn(&self, request: TeamSpawnRequest) -> TeamFuture<'_, Result<TeamMember, TeamError>>;

    /// 从当前会话向团队成员或 lead 发送邮箱消息；支持 `*` 广播。
    fn send_message(
        &self,
        request: TeamSendRequest,
    ) -> TeamFuture<'_, Result<TeamSendReceipt, TeamError>>;

    /// lead 发起协作式关闭，阻塞等待 teammate 响应或宽限超时。
    fn request_shutdown(
        &self,
        request: TeamShutdownRequest,
        cancel: watch::Receiver<bool>,
    ) -> TeamFuture<'_, Result<TeamShutdownOutcome, TeamError>>;

    /// teammate 响应关闭请求。
    fn respond_shutdown(
        &self,
        request: TeamShutdownResponseRequest,
    ) -> TeamFuture<'_, Result<TeamShutdownOutcome, TeamError>>;

    /// teammate 提交计划并阻塞等待 lead 审批。
    fn submit_plan(
        &self,
        request: TeamPlanSubmitRequest,
        cancel: watch::Receiver<bool>,
    ) -> TeamFuture<'_, Result<TeamPlanDecision, TeamError>>;

    /// lead 批准或拒绝计划请求。
    fn resolve_plan(
        &self,
        request: TeamPlanResolveRequest,
    ) -> TeamFuture<'_, Result<TeamPlanDecision, TeamError>>;

    /// 领取并消费当前会话的待处理邮箱消息。
    fn check_inbox(&self, session_id: &str) -> TeamFuture<'_, Result<Vec<TeamMessage>, TeamError>>;

    /// 返回当前会话所属团队的 lead 与成员快照。
    fn roster(&self, session_id: &str) -> TeamFuture<'_, Result<TeamRoster, TeamError>>;

    /// 取消指定团队的全部进程内 teammate worker（供关闭/测试使用，不发送协议消息）。
    fn shutdown_team(&self, lead_session_id: &str) -> TeamFuture<'_, Result<u64, TeamError>>;
}
