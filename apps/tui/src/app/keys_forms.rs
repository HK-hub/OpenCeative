//! 表单类浮层键位：工具审批与控制权冲突处理。
//!
//! 与 `keys_overlay` 分离的原因：这两类浮层需要写入租约 epoch 与审批决策，
//! 涉及只读态拒绝路径，独立文件可保证单职责与可测试性。

use crossterm::event::{KeyCode, KeyEvent};
use oc_protocol::ApprovalDecision;

use super::event::Effect;
use super::state::{AppState, Overlay};
use crate::i18n::Text;

/// 处理工具审批浮层按键。
pub(super) fn handle_approval(
    state: &mut AppState,
    key: KeyEvent,
    approval: oc_protocol::ApprovalRequest,
    explain: Option<String>,
    mut selected: usize,
) -> Vec<Effect> {
    let decision = match key.code {
        KeyCode::Esc => return Vec::new(),
        KeyCode::Up | KeyCode::Left => {
            selected = selected.saturating_sub(1);
            state.overlay = Some(Overlay::Approval {
                approval,
                explain,
                selected,
            });
            return Vec::new();
        }
        KeyCode::Down | KeyCode::Right => {
            selected = (selected + 1).min(3);
            state.overlay = Some(Overlay::Approval {
                approval,
                explain,
                selected,
            });
            return Vec::new();
        }
        KeyCode::Char('e') | KeyCode::Char('E') => {
            return explain_approval(state, approval, explain, selected);
        }
        KeyCode::Char('1') | KeyCode::Char('y') | KeyCode::Char('Y') => ApprovalDecision::Allow,
        KeyCode::Char('2') | KeyCode::Char('s') | KeyCode::Char('S') => {
            ApprovalDecision::AllowSession
        }
        KeyCode::Char('3') | KeyCode::Char('n') | KeyCode::Char('N') => ApprovalDecision::Deny,
        KeyCode::Char('4') | KeyCode::Char('a') | KeyCode::Char('A') => {
            ApprovalDecision::AllowAlways
        }
        KeyCode::Enter => match selected {
            0 => ApprovalDecision::Allow,
            1 => ApprovalDecision::AllowSession,
            2 => ApprovalDecision::Deny,
            _ => ApprovalDecision::AllowAlways,
        },
        _ => {
            state.overlay = Some(Overlay::Approval {
                approval,
                explain,
                selected,
            });
            return Vec::new();
        }
    };
    let Some(active) = state.active.as_ref() else {
        return Vec::new();
    };
    let Some(lease_epoch) = active.lease_epoch() else {
        state.set_notice(Text::NoticeReadOnlyApproval);
        return Vec::new();
    };
    vec![Effect::RespondApproval {
        session_id: active.session.id.clone(),
        approval_id: approval.id,
        lease_epoch,
        decision,
    }]
}

/// 请求解释当前审批命中的权限规则。
fn explain_approval(
    state: &mut AppState,
    approval: oc_protocol::ApprovalRequest,
    explain: Option<String>,
    selected: usize,
) -> Vec<Effect> {
    let Some(active) = state.active.as_ref() else {
        return Vec::new();
    };
    let session_id = active.session.id.clone();
    let call = active
        .projection
        .transcript
        .iter()
        .find_map(|item| match item {
            oc_client::TranscriptItem::Tool {
                call_id,
                name,
                arguments,
                ..
            } if *call_id == approval.tool_call_id => Some((name.clone(), arguments.clone())),
            _ => None,
        })
        .unwrap_or_else(|| (approval.tool_call_id.clone(), String::new()));
    state.overlay = Some(Overlay::Approval {
        approval: approval.clone(),
        explain,
        selected,
    });
    vec![Effect::Extra(
        super::effect_extra::EffectExt::ExplainApproval {
            session_id,
            approval_id: approval.id,
            tool_name: call.0,
            arguments: call.1,
        },
    )]
}

/// 处理控制权冲突浮层按键：接管、只读查看或放弃当前会话。
pub(super) fn handle_conflict(
    state: &mut AppState,
    key: KeyEvent,
    controller: oc_protocol::SessionController,
    mut selected: usize,
) -> Vec<Effect> {
    match key.code {
        KeyCode::Esc => return Vec::new(),
        KeyCode::Up => selected = selected.saturating_sub(1),
        KeyCode::Down => selected = (selected + 1).min(2),
        KeyCode::Enter => {
            let Some(active) = state.active.as_ref() else {
                return Vec::new();
            };
            let session_id = active.session.id.clone();
            return match selected {
                0 => vec![Effect::TakeoverController {
                    session_id,
                    controller,
                }],
                1 => {
                    if let Some(active) = state.active.as_mut() {
                        active.read_only = true;
                        active.lease_epoch = None;
                    }
                    state.set_notice(Text::NoticeReadOnlyChosen);
                    Vec::new()
                }
                _ => {
                    state.active = None;
                    Vec::new()
                }
            };
        }
        _ => {}
    }
    state.overlay = Some(Overlay::Conflict {
        controller,
        selected,
    });
    Vec::new()
}
