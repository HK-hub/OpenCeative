//! 团队工具输出格式化。

use crate::harness::team::{TeamMember, TeamMessage, TeamRoster, TeamSendReceipt};

const EMPTY_INBOX: &str = "收件箱为空";
const TEAM_LEAD_ROLE: &str = "lead";

pub(super) fn render_spawned(member: &TeamMember) -> String {
    format!(
        "已创建队友：name={} role=\"{}\" session_id={} team_id={} status={}",
        member.name,
        sanitize_display(&member.role),
        member.session_id,
        member.team_id,
        member.status.as_str(),
    )
}

pub(super) fn render_send_receipt(receipt: &TeamSendReceipt) -> String {
    format!(
        "已发送消息：to={} count={}",
        receipt.recipients.join(","),
        receipt.recipients.len()
    )
}

pub(super) fn render_inbox(messages: &[TeamMessage]) -> String {
    if messages.is_empty() {
        return EMPTY_INBOX.to_owned();
    }
    let mut rendered = format!("收件箱消息（{} 条）：", messages.len());
    for message in messages {
        rendered.push_str(&format!(
            "\n--- from={} kind={} id={} ---\n{}",
            message.sender_name,
            message.kind.as_str(),
            message.id,
            message.content
        ));
    }
    rendered
}

pub(super) fn render_roster(roster: &TeamRoster, self_session_id: &str) -> String {
    let mut rendered = format!(
        "团队 \"{}\"（lead={}）成员（{} 个）：\n- {TEAM_LEAD_ROLE} | role={TEAM_LEAD_ROLE} | status=active | session_id={}",
        sanitize_display(&roster.team.name),
        roster.team.lead_session_id,
        roster.members.len(),
        roster.team.lead_session_id,
    );
    for member in &roster.members {
        let self_marker = if member.session_id == self_session_id {
            " | self=true"
        } else {
            ""
        };
        rendered.push_str(&format!(
            "\n- {} | role={} | status={} | session_id={}{self_marker}",
            member.name,
            sanitize_display(&member.role),
            member.status.as_str(),
            member.session_id,
        ));
    }
    rendered
}

fn sanitize_display(value: &str) -> String {
    value
        .chars()
        .map(|ch| match ch {
            '\r' | '\n' | '\t' | '"' => ' ',
            other => other,
        })
        .collect::<String>()
        .trim()
        .to_owned()
}
