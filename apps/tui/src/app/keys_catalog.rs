//! 目录浏览面板键位：提示词、技能、记忆、事件触发、MCP elicitation 与工具。

use crossterm::event::{KeyCode, KeyEvent};
use oc_protocol::McpElicitationActionDto;

use super::effect::Effect;
use super::effect_extra::EffectExt;
use super::keys_panels::active_session_id;
use super::overlay_state::{CatalogKind, Overlay};
use super::state::AppState;

/// 目录条目（标题 + 详情）。
pub fn catalog_entries(state: &AppState, kind: CatalogKind) -> Vec<(String, String)> {
    match kind {
        CatalogKind::Prompts => state
            .catalog
            .prompts
            .iter()
            .map(|template| {
                (
                    template.id.clone(),
                    format!("{} · {}", template.name, template.category),
                )
            })
            .collect(),
        CatalogKind::Skills => state
            .active
            .as_ref()
            .map(|active| {
                active
                    .skills
                    .iter()
                    .map(|skill| (skill.name.clone(), skill.description.clone()))
                    .collect()
            })
            .unwrap_or_default(),
        CatalogKind::Memory => state
            .catalog
            .memories
            .iter()
            .map(|entry| {
                (
                    entry.content.clone(),
                    format!("{} · {} · {}", entry.scope, entry.kind, entry.importance),
                )
            })
            .collect(),
        CatalogKind::Triggers => state
            .catalog
            .triggers
            .iter()
            .map(|trigger| {
                (
                    trigger.name.clone(),
                    format!("{} · enabled={}", trigger.event_name, trigger.enabled),
                )
            })
            .collect(),
        CatalogKind::Mcp => state
            .catalog
            .elicitations
            .iter()
            .map(|pending| (pending.message.clone(), pending.id.clone()))
            .collect(),
        CatalogKind::Tools => tool_names(state)
            .into_iter()
            .map(|name| (name, String::new()))
            .collect(),
    }
}

/// 当前会话模式能力包暴露的工具名（去重且顺序稳定）。
pub fn tool_names(state: &AppState) -> Vec<String> {
    let Some(active) = state.active.as_ref() else {
        return Vec::new();
    };
    let mut names: Vec<String> = Vec::new();
    for mode in &active.modes {
        if mode.id != active.session.mode {
            continue;
        }
        for name in &mode.tool_names {
            if !names.contains(name) {
                names.push(name.clone());
            }
        }
    }
    names
}

/// 处理目录面板按键。
pub fn handle_catalog(
    state: &mut AppState,
    key: KeyEvent,
    kind: CatalogKind,
    mut selected: usize,
) -> Vec<Effect> {
    let count = catalog_entries(state, kind).len();
    match key.code {
        KeyCode::Esc => return Vec::new(),
        KeyCode::Up => selected = selected.saturating_sub(1),
        KeyCode::Down => selected = (selected + 1).min(count.saturating_sub(1)),
        KeyCode::Enter => {
            if let Some(effects) = catalog_enter(state, kind, selected) {
                return effects;
            }
        }
        KeyCode::Char('d') | KeyCode::Delete => {
            if let Some(effects) = catalog_delete(state, kind, selected) {
                return effects;
            }
        }
        KeyCode::Char('a') => return mcp_respond(state, selected, McpElicitationActionDto::Accept),
        KeyCode::Char('x') => {
            return mcp_respond(state, selected, McpElicitationActionDto::Decline);
        }
        KeyCode::Char('c') => return mcp_respond(state, selected, McpElicitationActionDto::Cancel),
        KeyCode::Char('r') => return refresh_effects(state, kind),
        _ => {}
    }
    state.overlay = Some(Overlay::Catalog { kind, selected });
    Vec::new()
}

fn catalog_enter(state: &mut AppState, kind: CatalogKind, selected: usize) -> Option<Vec<Effect>> {
    match kind {
        CatalogKind::Prompts => {
            let template_id = state.catalog.prompts.get(selected)?.id.clone();
            let active = state.active.as_ref()?;
            Some(vec![Effect::Extra(EffectExt::PreviewPrompt {
                template_id,
                workspace: active.session.cwd.clone(),
                mode: active.session.mode.clone(),
            })])
        }
        CatalogKind::Skills => {
            let active = state.active.as_ref()?;
            let name = active.skills.get(selected)?.name.clone();
            Some(vec![Effect::Extra(EffectExt::LoadSkillBody {
                project_id: active.session.project_id.clone(),
                name,
            })])
        }
        CatalogKind::Tools => {
            let tool_name = tool_names(state).into_iter().nth(selected)?;
            let session_id = active_session_id(state)?;
            Some(vec![Effect::Extra(EffectExt::ExplainTool {
                session_id,
                tool_name,
            })])
        }
        _ => None,
    }
}

fn catalog_delete(state: &mut AppState, kind: CatalogKind, selected: usize) -> Option<Vec<Effect>> {
    match kind {
        CatalogKind::Memory => {
            let id = state.catalog.memories.get(selected)?.id.clone();
            let session_id = active_session_id(state)?;
            Some(vec![
                Effect::Extra(EffectExt::DeleteMemory { id }),
                Effect::Extra(EffectExt::LoadCatalog { session_id }),
            ])
        }
        CatalogKind::Triggers => {
            let trigger_id = state.catalog.triggers.get(selected)?.id.clone();
            let session_id = active_session_id(state)?;
            Some(vec![
                Effect::Extra(EffectExt::DeleteTrigger {
                    session_id: session_id.clone(),
                    trigger_id,
                }),
                Effect::Extra(EffectExt::LoadCatalog { session_id }),
            ])
        }
        _ => None,
    }
}

fn mcp_respond(
    state: &mut AppState,
    selected: usize,
    action: McpElicitationActionDto,
) -> Vec<Effect> {
    let Some(pending) = state.catalog.elicitations.get(selected) else {
        state.overlay = Some(Overlay::Catalog {
            kind: CatalogKind::Mcp,
            selected,
        });
        return Vec::new();
    };
    let id = pending.id.clone();
    state.overlay = Some(Overlay::Catalog {
        kind: CatalogKind::Mcp,
        selected,
    });
    vec![Effect::Extra(EffectExt::RespondMcp { id, action })]
}

/// 刷新指定目录面板的数据。
pub fn refresh_effects(state: &mut AppState, kind: CatalogKind) -> Vec<Effect> {
    state.overlay = Some(Overlay::Catalog { kind, selected: 0 });
    match kind {
        CatalogKind::Prompts => vec![Effect::Extra(EffectExt::LoadPrompts)],
        CatalogKind::Skills => state
            .active
            .as_ref()
            .map(|active| vec![Effect::LoadSkills(active.session.project_id.clone())])
            .unwrap_or_default(),
        CatalogKind::Memory | CatalogKind::Triggers => active_session_id(state)
            .map(|session_id| vec![Effect::Extra(EffectExt::LoadCatalog { session_id })])
            .unwrap_or_default(),
        CatalogKind::Mcp => vec![Effect::Extra(EffectExt::LoadMcpElicitations)],
        CatalogKind::Tools => vec![Effect::LoadModes],
    }
}
