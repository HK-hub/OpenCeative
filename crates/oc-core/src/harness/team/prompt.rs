//! teammate 系统提示词、工具白名单与预算收敛。

use oc_protocol::tools as tool_names;

use crate::harness::settings::{HarnessSettings, SettingsProvider, TransformedSettings};
use std::sync::Arc;

use super::types::{TEAM_LEAD_NAME, TeamMember};

const TEAMMATE_ADDENDUM: &str = "\n\n## 团队协作\n- 你是团队 \"{team}\" 的成员 \"{name}\"，角色：{role}；团队 lead 的收件人名称是 \"lead\"。\n- 你与其他成员共享同一工作目录与文件系统，编辑会立即互相可见；并行修改前先用 send_message 与相关成员协商范围，避免覆盖。\n- 普通文本回复只会作为本轮结果由系统自动回传 lead；要与其他成员直接沟通必须调用 send_message。\n- send_message 的 to 可以是成员名、\"lead\" 或 \"*\"（广播，慎用）；check_inbox 可读取尚未自动注入的待处理消息；team_list 可查看成员与状态。\n- 任务板：空闲时会自动扫描并认领共享任务板中 pending、无 owner 且依赖已完成的任务；认领后按任务内容工作，完成后调用 task_update（携带 expected_revision，status=completed），无法完成时保持 in_progress 并说明原因。可用 task_list/task_get 查看任务与 revision，或用 task_claim 主动认领。\n- 收到 shutdown_request 时必须调用 shutdown_response（携带对应 request_id）：批准会结束你的会话，拒绝必须说明原因并继续工作。\n- 需要 lead 审查计划时调用 submit_plan；该工具会阻塞直到 lead 批准或拒绝，未获批准前不要执行计划中的修改。\n- 你不能再创建队友、审批计划或发起关闭请求；需要额外协助时发送消息给 lead。\n- 收到新消息后继续工作并给出简洁结果；不要空转或重复执行已完成的工作。\n";
const ROSTER_HEADER: &str = "\n当前团队成员：\n";

/// 渲染 teammate 系统提示词：基础模板 + 团队协作约束 + 当前 roster。
pub(crate) fn render_teammate_system_prompt(
    settings: &HarnessSettings,
    cwd: &str,
    team_name: &str,
    name: &str,
    role: &str,
    members: &[TeamMember],
    self_session_id: &str,
) -> String {
    let mut prompt = settings.render_system_prompt(cwd);
    prompt.push_str(
        &TEAMMATE_ADDENDUM
            .replace("{team}", &single_line(team_name))
            .replace("{name}", &single_line(name))
            .replace("{role}", &single_line(role)),
    );
    prompt.push_str(ROSTER_HEADER);
    prompt.push_str(&format!("- {TEAM_LEAD_NAME}（lead）\n"));
    for member in members {
        let marker = if member.session_id == self_session_id {
            "（你）"
        } else {
            ""
        };
        prompt.push_str(&format!(
            "- {}（{}，{}{}）\n",
            single_line(&member.name),
            single_line(&member.role),
            member.status.as_str(),
            marker,
        ));
    }
    prompt
}

/// teammate 可用工具：保留通用工具与团队消息/共享任务工具，移除团队创建、子代理与 cron。
pub(crate) fn teammate_allowed_tools(all_names: &[String]) -> Vec<String> {
    all_names
        .iter()
        .filter(|name| !is_disallowed_tool(name))
        .cloned()
        .collect()
}

/// 收敛 teammate 每轮预算：取 `min(agent.max_model_calls, team.max_model_calls)`。
pub(crate) fn teammate_settings(base: &HarnessSettings) -> HarnessSettings {
    let mut settings = base.clone();
    settings.agent.max_model_calls = settings
        .agent
        .max_model_calls
        .min(base.team.max_model_calls)
        .max(1);
    settings.prompt_override = None;
    settings
}

/// 构造 teammate 实时设置视图：模型调用预算上限在每次读取时收敛。
pub(crate) fn teammate_settings_provider(
    base: Arc<dyn SettingsProvider>,
) -> Arc<dyn SettingsProvider> {
    Arc::new(TransformedSettings::new(base, |settings| {
        *settings = teammate_settings(settings);
    }))
}

fn is_disallowed_tool(name: &str) -> bool {
    matches!(
        name,
        tool_names::ASK_USER_QUESTION
            | tool_names::SPAWN_TEAMMATE
            | tool_names::SHUTDOWN_TEAMMATE
            | tool_names::PLAN_APPROVAL_RESPONSE
            | tool_names::SUBAGENT
            | tool_names::SUBAGENT_LIST
            | tool_names::SUBAGENT_WAIT
            | tool_names::SUBAGENT_KILL
            | tool_names::SUBAGENT_RESUME
            | tool_names::CRON_CREATE
            | tool_names::CRON_LIST
            | tool_names::CRON_DELETE
            | tool_names::CREATE_WORKTREE
            | tool_names::REMOVE_WORKTREE
            | tool_names::KEEP_WORKTREE
    )
}

fn single_line(value: &str) -> String {
    value
        .chars()
        .map(|ch| match ch {
            '\r' | '\n' | '\t' => ' ',
            other => other,
        })
        .collect()
}
