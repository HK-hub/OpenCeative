//! Agent Teams 仓储接口：团队/成员/邮箱与结构化协议请求。

use super::{RepoFuture, StoreError};
use crate::harness::team::{
    Team, TeamDraft, TeamMember, TeamMemberDraft, TeamMemberInsert, TeamMemberStatus,
    TeamMembership, TeamMessage, TeamMessageDraft, TeamRequest, TeamRequestDraft,
    TeamRequestInsert, TeamRequestResolution, TeamRequestStatus,
};

/// Agent Teams 仓储接口（s15 团队、成员与邮箱）。
pub trait TeamRepository: Send + Sync {
    /// 幂等地确保 lead 会话的团队存在；已存在时返回现有团队。
    fn ensure_team(&self, draft: TeamDraft) -> RepoFuture<'_, Result<Team, StoreError>>;
    /// 按 lead 会话标识读取团队。
    fn get_team(&self, lead_session_id: &str) -> RepoFuture<'_, Result<Option<Team>, StoreError>>;
    /// 解析会话所属团队及成员身份（lead 的 `member` 为 `None`）。
    fn find_membership(
        &self,
        session_id: &str,
    ) -> RepoFuture<'_, Result<Option<TeamMembership>, StoreError>>;
    /// 在人数上限内创建成员，并原子检查团队内名称唯一。
    fn create_member(
        &self,
        draft: TeamMemberDraft,
        max_members: usize,
    ) -> RepoFuture<'_, Result<TeamMemberInsert, StoreError>>;
    /// 按加入顺序列出团队成员。
    fn list_members(&self, team_id: &str) -> RepoFuture<'_, Result<Vec<TeamMember>, StoreError>>;
    /// 按名称读取团队成员。
    fn get_member_by_name(
        &self,
        team_id: &str,
        name: &str,
    ) -> RepoFuture<'_, Result<Option<TeamMember>, StoreError>>;
    /// 更新成员生命周期状态；成员不存在返回 `false`。
    fn update_member_status(
        &self,
        session_id: &str,
        status: TeamMemberStatus,
        now_ms: u64,
    ) -> RepoFuture<'_, Result<bool, StoreError>>;
    /// 事务内批量入队邮箱消息。
    fn enqueue_messages(
        &self,
        drafts: Vec<TeamMessageDraft>,
    ) -> RepoFuture<'_, Result<Vec<TeamMessage>, StoreError>>;
    /// 原子领取当前最高优先级层的待处理消息并标记投递时间。
    fn claim_pending_messages(
        &self,
        recipient_session_id: &str,
        limit: u32,
        now_ms: u64,
    ) -> RepoFuture<'_, Result<Vec<TeamMessage>, StoreError>>;
    /// 按入队顺序列出一个团队的邮箱消息（审计/测试）。
    fn list_messages(
        &self,
        team_id: &str,
        limit: u32,
    ) -> RepoFuture<'_, Result<Vec<TeamMessage>, StoreError>>;
}

/// Agent Teams 结构化协议请求仓储接口（s16 shutdown/plan approval）。
pub trait TeamRequestRepository: Send + Sync {
    /// 事务内创建请求：校验团队/发起方/目标归属，并拒绝同目标同类别重复 pending。
    fn create_request(
        &self,
        draft: TeamRequestDraft,
    ) -> RepoFuture<'_, Result<TeamRequestInsert, StoreError>>;
    /// 按请求标识读取请求。
    fn get_request(&self, id: &str) -> RepoFuture<'_, Result<Option<TeamRequest>, StoreError>>;
    /// 原子解析请求；终态不可覆盖，过期请求按 fail closed 处理。
    fn resolve_request(
        &self,
        id: &str,
        status: TeamRequestStatus,
        resolution: Option<String>,
        now_ms: u64,
    ) -> RepoFuture<'_, Result<TeamRequestResolution, StoreError>>;
    /// 按创建顺序列出团队协议请求。
    fn list_requests(
        &self,
        team_id: &str,
        limit: u32,
    ) -> RepoFuture<'_, Result<Vec<TeamRequest>, StoreError>>;
    /// 取消团队全部 pending 请求（强停团队时使用）。
    fn cancel_pending_requests(
        &self,
        team_id: &str,
        reason: &str,
        now_ms: u64,
    ) -> RepoFuture<'_, Result<u64, StoreError>>;
}
