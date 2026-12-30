//! 分叉边界解析与前缀工具配对校验。

use oc_protocol::{MessageNode, SessionForkBoundary};

use super::error::ForkError;
use super::types::{BoundaryPlan, validate_boundary_tools};

pub(super) const BOUNDARY_END: &str = "end";
pub(super) const BOUNDARY_BEFORE: &str = "before_message";
pub(super) const BOUNDARY_THROUGH: &str = "through_message";

pub(super) fn plan_boundary(
    messages: Vec<MessageNode>,
    boundary: &SessionForkBoundary,
) -> Result<BoundaryPlan, ForkError> {
    let (prefix, boundary_head_message_id, boundary_kind) = match boundary {
        SessionForkBoundary::End => {
            let head = messages.last().map(|message| message.id.clone());
            (messages, head, BOUNDARY_END)
        }
        SessionForkBoundary::BeforeMessage { message_id } => {
            let index = locate(&messages, message_id)?;
            let prefix = messages[..index].to_vec();
            let head = prefix.last().map(|message| message.id.clone());
            (prefix, head, BOUNDARY_BEFORE)
        }
        SessionForkBoundary::ThroughMessage { message_id } => {
            let index = locate(&messages, message_id)?;
            let prefix = messages[..=index].to_vec();
            (prefix, Some(message_id.clone()), BOUNDARY_THROUGH)
        }
    };
    validate_boundary_tools(&prefix)?;
    Ok(BoundaryPlan {
        prefix,
        boundary_head_message_id,
        boundary_kind,
    })
}

fn locate(messages: &[MessageNode], message_id: &str) -> Result<usize, ForkError> {
    messages
        .iter()
        .position(|message| message.id == message_id)
        .ok_or_else(|| {
            ForkError::InvalidBoundary(format!("边界消息不在源会话当前活动链：{message_id}"))
        })
}
