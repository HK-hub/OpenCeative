//! T4 slash 命令：回溯、重命名、导出、工作区差异与目录浏览。

use oc_client::TranscriptItem;

use super::effect::Effect;
use super::effect_extra::EffectExt;
use super::keys_backtrack::user_messages;
use super::modal::{CatalogKind, Overlay, PanelKind, PromptPurpose, PromptState};
use super::state::AppState;
use crate::i18n::Text;

/// 尝试执行 T4 命令；未识别返回 `None`。
pub fn execute(state: &mut AppState, name: &str, args: &str) -> Option<Vec<Effect>> {
    let args = args.trim();
    let effects = match name {
        "backtrack" => open_backtrack(state),
        "rename" => open_rename(state),
        "export" => export_command(state, args),
        "diff" => load_git_diff(state, args),
        "worktrees" => super::keys_extra::open_panel(state, PanelKind::Worktrees),
        "prompts" => open_catalog(state, CatalogKind::Prompts),
        "skills" => open_catalog(state, CatalogKind::Skills),
        "memory" => open_catalog(state, CatalogKind::Memory),
        "triggers" => open_catalog(state, CatalogKind::Triggers),
        "mcp" => open_catalog(state, CatalogKind::Mcp),
        "tools" => open_catalog(state, CatalogKind::Tools),
        other => return super::commands_ops::execute(state, other, args),
    };
    Some(effects)
}

fn open_backtrack(state: &mut AppState) -> Vec<Effect> {
    if user_messages(state).is_empty() {
        state.set_notice(Text::BacktrackEmpty);
        return Vec::new();
    }
    state.overlay = Some(Overlay::Backtrack { selected: 0 });
    Vec::new()
}

fn load_git_diff(state: &mut AppState, args: &str) -> Vec<Effect> {
    let Some(active) = state.active.as_ref() else {
        state.set_notice(Text::NoticeNoActiveSession);
        return Vec::new();
    };
    let path = (!args.is_empty()).then(|| args.to_owned());
    vec![Effect::Extra(EffectExt::LoadGitDiff {
        session_id: active.session.id.clone(),
        path,
    })]
}

fn open_rename(state: &mut AppState) -> Vec<Effect> {
    let Some(active) = state.active.as_ref() else {
        state.set_notice(Text::NoticeNoActiveSession);
        return Vec::new();
    };
    let title = active.session.title.clone();
    state.overlay = Some(Overlay::Prompt(PromptState::new(
        PromptPurpose::RenameSession,
        Text::PromptRename,
        title,
    )));
    Vec::new()
}

fn open_catalog(state: &mut AppState, kind: CatalogKind) -> Vec<Effect> {
    super::keys_catalog::refresh_effects(state, kind)
}

/// `/export [path]`：有路径写文件，无路径复制到剪贴板。
fn export_command(state: &mut AppState, args: &str) -> Vec<Effect> {
    let Some(content) = transcript_markdown(state) else {
        state.set_notice(Text::NoticeNothingToCopy);
        return Vec::new();
    };
    if args.is_empty() {
        state.overlay = Some(Overlay::Prompt(PromptState::new(
            PromptPurpose::ExportPath,
            Text::PromptExportPath,
            String::new(),
        )));
        return Vec::new();
    }
    state.set_notice(Text::NoticeExported);
    vec![Effect::Extra(EffectExt::ExportFile {
        path: args.to_owned(),
        content,
    })]
}

/// 把当前转录渲染为 Markdown（工具结果只保留摘要，避免导出敏感大段输出）。
pub fn transcript_markdown(state: &AppState) -> Option<String> {
    let active = state.active.as_ref()?;
    if active.projection.transcript.is_empty() {
        return None;
    }
    let mut out = format!("# {}\n\n", active.session.title);
    for item in &active.projection.transcript {
        match item {
            TranscriptItem::User { content, .. } => {
                out.push_str("## User\n\n");
                out.push_str(content);
                out.push_str("\n\n");
            }
            TranscriptItem::Assistant { content, .. } => {
                out.push_str("## Assistant\n\n");
                out.push_str(content);
                out.push_str("\n\n");
            }
            TranscriptItem::Tool { name, status, .. } => {
                out.push_str(&format!("## Tool {name} ({status:?})\n\n"));
            }
            TranscriptItem::Notice { text } | TranscriptItem::Error { text } => {
                out.push_str(&format!("> {text}\n\n"));
            }
        }
    }
    Some(out)
}

/// 导出路径提交：写文件（空路径回落剪贴板）。
pub fn submit_export(state: &mut AppState, path: String) -> Vec<Effect> {
    let Some(content) = transcript_markdown(state) else {
        state.set_notice(Text::NoticeNothingToCopy);
        return Vec::new();
    };
    let path = path.trim().to_owned();
    if path.is_empty() {
        state.set_notice(Text::NoticeCopied);
        return vec![Effect::Extra(EffectExt::CopyText(content))];
    }
    state.set_notice(Text::NoticeExported);
    vec![Effect::Extra(EffectExt::ExportFile { path, content })]
}
