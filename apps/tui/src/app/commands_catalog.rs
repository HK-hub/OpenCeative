//! T4 slash 命令：回溯、重命名、导出、工作区差异与目录浏览。

use oc_client::TranscriptItem;

use super::effect::Effect;
use super::effect_extra::EffectExt;
use super::keys_backtrack::user_messages;
use super::keys_panels::{active_session_id, lease_or_notice};
use super::modal::{CatalogKind, Overlay, PanelKind, PromptPurpose, PromptState};
use super::state::AppState;
use crate::i18n::{Text, text};

/// 尝试执行 T4 命令；未识别返回 `None`。
pub fn execute(state: &mut AppState, name: &str, args: &str) -> Option<Vec<Effect>> {
    let args = args.trim();
    let effects = match name {
        "backtrack" => open_backtrack(state),
        "rename" => open_rename(state),
        "export" => export_command(state, args),
        "diff" => load_git_diff(state, args),
        "preview" => preview_command(state, args),
        "worktrees" => super::keys_extra::open_panel(state, PanelKind::Worktrees),
        "add-dir" => add_dir_command(state, args),
        "dirs" => show_dirs(state),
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

/// `/preview [N]`：打开当前输入或历史中的图片预览。
fn preview_command(state: &mut AppState, args: &str) -> Vec<Effect> {
    let args = args.trim();
    let requested = if args.is_empty() {
        None
    } else {
        match args.parse::<usize>() {
            Ok(index) if index > 0 => Some(index),
            _ => {
                state.set_notice(Text::NoticeInvalidValue);
                return Vec::new();
            }
        }
    };
    match super::image_preview::open_preview(state, requested) {
        Ok(()) => Vec::new(),
        Err(super::image_preview::ImagePreviewError::NoImages) => {
            state.set_notice(Text::NoticeNoImagePreview);
            Vec::new()
        }
        Err(super::image_preview::ImagePreviewError::InvalidIndex) => {
            state.set_notice(Text::NoticeInvalidValue);
            Vec::new()
        }
        Err(error) => {
            state.set_notice(crate::i18n::LocalizedText::failure(
                Text::CtxPreviewImage,
                error.to_string(),
            ));
            Vec::new()
        }
    }
}

/// `/add-dir <path>`：添加一个附加授权工作目录并写回当前会话。
pub(crate) fn add_dir_command(state: &mut AppState, raw: &str) -> Vec<Effect> {
    let raw = raw.trim();
    if raw.is_empty() {
        state.overlay = Some(Overlay::Prompt(PromptState::new(
            PromptPurpose::AddDirectory,
            Text::PromptAddDirectory,
            String::new(),
        )));
        return Vec::new();
    }
    let Some(session_id) = active_session_id(state) else {
        state.set_notice(Text::NoticeNoActiveSession);
        return Vec::new();
    };
    let Some(lease_epoch) = lease_or_notice(state) else {
        return Vec::new();
    };
    let Some(path) = super::keys_settings::resolve_path(raw) else {
        state.set_notice(Text::NoticeInvalidValue);
        return Vec::new();
    };
    let main_cwd = state
        .active
        .as_ref()
        .map(|active| active.session.cwd.clone());
    if main_cwd.as_deref() == Some(path.as_str()) || state.additional_dirs.contains(&path) {
        state.set_notice(Text::NoticeDirectoryAlreadyAuthorized);
        return Vec::new();
    }
    let mut additional_dirs = state.additional_dirs.clone();
    additional_dirs.push(path);
    state.set_notice(Text::NoticeDirectoryAdded);
    vec![Effect::UpdateSession {
        session_id,
        lease_epoch,
        title: None,
        mode: None,
        agent_profile: None,
        clear_agent_profile: false,
        cwd: None,
        additional_dirs: Some(additional_dirs),
    }]
}

/// `/dirs`：只读展示主工作目录与附加授权目录。
pub(crate) fn show_dirs(state: &mut AppState) -> Vec<Effect> {
    let Some(active) = state.active.as_ref() else {
        state.set_notice(Text::NoticeNoActiveSession);
        return Vec::new();
    };
    let mut lines = vec![format!(
        "{}: {}",
        text(state.locale, Text::LabelWorkspace),
        active.session.cwd
    )];
    if state.additional_dirs.is_empty() {
        lines.push(text(state.locale, Text::NoAdditionalDirs).to_owned());
    } else {
        for dir in &state.additional_dirs {
            lines.push(format!("+ {dir}"));
        }
    }
    state.overlay = Some(Overlay::TextOutput {
        title: Text::WorkspaceDirsTitle,
        lines,
        scroll: 0,
    });
    Vec::new()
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
