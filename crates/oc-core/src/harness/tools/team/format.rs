//! 团队工具输出格式化。

use crate::harness::team::{
    TeamMember, TeamMessage, TeamPlanDecision, TeamRoster, TeamSendReceipt, TeamShutdownOutcome,
};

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

pub(super) fn render_shutdown_outcome(target: &str, outcome: &TeamShutdownOutcome) -> String {
    match outcome {
        TeamShutdownOutcome::Approved => {
            format!("已关闭 teammate {target}：对方批准并优雅停止")
        }
        TeamShutdownOutcome::Rejected { reason } => {
            format!("teammate {target} 拒绝关闭并继续工作：{reason}")
        }
        TeamShutdownOutcome::Expired => {
            format!("teammate {target} 未在宽限期内响应，已强制停止")
        }
        TeamShutdownOutcome::Cancelled => "关闭请求已取消".to_owned(),
    }
}

pub(super) fn render_shutdown_response(outcome: &TeamShutdownOutcome) -> String {
    match outcome {
        TeamShutdownOutcome::Approved => "已批准关闭请求，将在本轮结束后退出".to_owned(),
        TeamShutdownOutcome::Rejected { reason } => {
            format!("已拒绝关闭请求并继续工作：{reason}")
        }
        TeamShutdownOutcome::Expired => "关闭请求已过期".to_owned(),
        TeamShutdownOutcome::Cancelled => "关闭请求已取消".to_owned(),
    }
}

pub(super) fn render_plan_decision(decision: &TeamPlanDecision, as_approver: bool) -> String {
    let feedback = decision
        .feedback
        .as_deref()
        .map(sanitize_display)
        .filter(|text| !text.is_empty());
    let suffix = feedback
        .map(|text| format!("；反馈：{text}"))
        .unwrap_or_default();
    if as_approver {
        let action = if decision.approved {
            "已批准"
        } else {
            "已拒绝"
        };
        format!("{action}计划请求 {}{suffix}", decision.request_id)
    } else if decision.approved {
        format!(
            "计划请求 {} 已获 lead 批准，可以继续执行{suffix}",
            decision.request_id
        )
    } else {
        let reason = decision
            .feedback
            .as_deref()
            .map(sanitize_display)
            .filter(|text| !text.is_empty())
            .unwrap_or_else(|| "未提供反馈".to_owned());
        format!(
            "计划请求 {} 被 lead 拒绝：{reason}；请修改后重新调用 submit_plan",
            decision.request_id
        )
    }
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
