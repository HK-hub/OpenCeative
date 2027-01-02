//! 团队 Tab 只读查询协议 DTO。

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `team.roster` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TeamRosterParams {
    /// 目标顶层会话（lead 会话标识）。
    pub session_id: String,
}

/// 团队成员快照。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TeamMemberDto {
    /// 成员会话标识。
    pub session_id: String,
    /// 所属团队（lead 会话标识）。
    pub team_id: String,
    /// 团队内唯一名称。
    pub name: String,
    /// 角色描述。
    pub role: String,
    /// 生命周期状态（`running` / `idle` / `failed` / `cancelled` / `stopped`）。
    pub status: String,
    /// 加入时间，UTC Unix 毫秒。
    pub created_at_ms: u64,
    /// 最近状态更新时间，UTC Unix 毫秒。
    pub updated_at_ms: u64,
}

/// `team.roster` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TeamRosterResult {
    /// 团队名称（lead 会话标题）。
    pub name: String,
    /// lead 会话标识。
    pub lead_session_id: String,
    /// 全部 teammate 成员快照。
    pub members: Vec<TeamMemberDto>,
}
