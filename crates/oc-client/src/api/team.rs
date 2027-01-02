//! 团队花名册只读查询的类型化方法。

use oc_protocol::{TeamRosterParams, TeamRosterResult, methods};

use crate::client::CoreClient;
use crate::error::ClientError;

impl CoreClient {
    /// 查询顶层会话所属团队的花名册（含成员状态）。
    pub async fn team_roster(&self, session_id: &str) -> Result<TeamRosterResult, ClientError> {
        self.call(
            methods::TEAM_ROSTER,
            &TeamRosterParams {
                session_id: session_id.to_owned(),
            },
        )
        .await
    }
}
