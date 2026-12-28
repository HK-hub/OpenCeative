//! 团队请求校验：成员名、角色、提示词、消息内容与团队名称派生。

use super::error::TeamError;
use super::types::{
    MAX_TEAM_MEMBER_NAME_CHARS, MAX_TEAM_PROMPT_CHARS, MAX_TEAM_ROLE_CHARS, TEAM_BROADCAST_TARGET,
    TEAM_LEAD_ALIAS, TEAM_LEAD_NAME, TeamSpawnRequest,
};

const DEFAULT_TEAM_NAME: &str = "team";
const MAX_TEAM_NAME_CHARS: usize = 120;

/// 校验后的创建 teammate 参数。
pub(super) struct PreparedSpawn {
    pub(super) lead_session_id: String,
    pub(super) name: String,
    pub(super) role: String,
    pub(super) prompt: String,
}

/// 校验并规范化创建 teammate 请求。
pub(super) fn validate_spawn(request: TeamSpawnRequest) -> Result<PreparedSpawn, TeamError> {
    if request.lead_session_id.trim().is_empty() {
        return Err(TeamError::InvalidRequest(
            "lead_session_id 不能为空".to_owned(),
        ));
    }
    let name = request.name.trim().to_owned();
    validate_member_name(&name)?;
    let role = request.role.trim().to_owned();
    if role.is_empty() {
        return Err(TeamError::InvalidRequest("角色 role 不能为空".to_owned()));
    }
    if role.chars().count() > MAX_TEAM_ROLE_CHARS {
        return Err(TeamError::InvalidRequest(format!(
            "角色 role 不能超过 {MAX_TEAM_ROLE_CHARS} 个字符"
        )));
    }
    if role.chars().any(char::is_control) {
        return Err(TeamError::InvalidRequest(
            "角色 role 不能包含控制字符".to_owned(),
        ));
    }
    if request.prompt.trim().is_empty() {
        return Err(TeamError::InvalidRequest(
            "初始任务 prompt 不能为空".to_owned(),
        ));
    }
    if request.prompt.chars().count() > MAX_TEAM_PROMPT_CHARS {
        return Err(TeamError::InvalidRequest(format!(
            "初始任务 prompt 不能超过 {MAX_TEAM_PROMPT_CHARS} 个字符"
        )));
    }
    if request.prompt.contains('\0') {
        return Err(TeamError::InvalidRequest(
            "初始任务 prompt 不能包含 NUL 字符".to_owned(),
        ));
    }
    Ok(PreparedSpawn {
        lead_session_id: request.lead_session_id.trim().to_owned(),
        name,
        role,
        prompt: request.prompt,
    })
}

fn validate_member_name(name: &str) -> Result<(), TeamError> {
    if name.is_empty() {
        return Err(TeamError::InvalidRequest(
            "成员名称 name 不能为空".to_owned(),
        ));
    }
    if name.chars().count() > MAX_TEAM_MEMBER_NAME_CHARS {
        return Err(TeamError::InvalidRequest(format!(
            "成员名称 name 不能超过 {MAX_TEAM_MEMBER_NAME_CHARS} 个字符"
        )));
    }
    let reserved = name.eq_ignore_ascii_case(TEAM_LEAD_NAME)
        || name.eq_ignore_ascii_case(TEAM_LEAD_ALIAS)
        || name == TEAM_BROADCAST_TARGET;
    if reserved {
        return Err(TeamError::ReservedName(name.to_owned()));
    }
    if !name
        .chars()
        .all(|ch| ch.is_alphanumeric() || matches!(ch, '-' | '_'))
    {
        return Err(TeamError::InvalidRequest(
            "成员名称 name 只能包含字母、数字、- 和 _".to_owned(),
        ));
    }
    Ok(())
}

/// 校验并返回待入队消息正文。
pub(super) fn validate_message_content(
    content: &str,
    max_chars: usize,
) -> Result<String, TeamError> {
    if content.trim().is_empty() {
        return Err(TeamError::InvalidRequest(
            "消息内容 content 不能为空".to_owned(),
        ));
    }
    if content.contains('\0') {
        return Err(TeamError::InvalidRequest(
            "消息内容 content 不能包含 NUL 字符".to_owned(),
        ));
    }
    if content.chars().count() > max_chars {
        return Err(TeamError::InvalidRequest(format!(
            "消息内容 content 不能超过 {max_chars} 个字符"
        )));
    }
    Ok(content.to_owned())
}

/// 校验可选文本参数（关闭原因、计划摘要/反馈）；空白归一化为 `None`。
pub(super) fn validate_optional_text(
    value: Option<String>,
    max_chars: usize,
    label: &str,
) -> Result<Option<String>, TeamError> {
    let Some(raw) = value else {
        return Ok(None);
    };
    let text = raw.trim().to_owned();
    if text.is_empty() {
        return Ok(None);
    }
    if text.contains('\0') {
        return Err(TeamError::InvalidRequest(format!(
            "{label}不能包含 NUL 字符"
        )));
    }
    if text.chars().count() > max_chars {
        return Err(TeamError::InvalidRequest(format!(
            "{label}不能超过 {max_chars} 个字符"
        )));
    }
    Ok(Some(text))
}

/// 从 lead 会话标题派生团队名称。
pub(super) fn derive_team_name(title: &str) -> String {
    let cleaned: String = title
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return DEFAULT_TEAM_NAME.to_owned();
    }
    trimmed.chars().take(MAX_TEAM_NAME_CHARS).collect()
}
