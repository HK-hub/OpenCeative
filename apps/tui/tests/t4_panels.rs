//! T4 面板与命令测试：回溯分叉、重命名、导出、目录浏览、审批增强与会话过滤。

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use oc_client::{ToolCallStatus, TranscriptItem};
use oc_protocol::{ApprovalDecision, ApprovalRequest, ApprovalRisk, Session};
use oc_tui::app::effect::Effect;
use oc_tui::app::effect_extra::EffectExt;
use oc_tui::app::event::AppEvent;
use oc_tui::app::state::{ActiveSession, AppState, CatalogKind, ConnectionStatus, Overlay};
use oc_tui::app::update::update;
use oc_tui::i18n::Locale;
use oc_tui::theme::ThemeMode;

const SESSION_ID: &str = "session-1";

fn session() -> Session {
    Session {
        id: SESSION_ID.to_owned(),
        project_id: "project-1".to_owned(),
        mode: "code".to_owned(),
        agent_profile: None,
        title: "T4 面板会话".to_owned(),
        cwd: "/workspace".to_owned(),
        additional_dirs: Vec::new(),
        worktree: None,
        parent_session_id: None,
        delegation_depth: 0,
        controller: None,
        forked_from_session_id: None,
        forked_from_message_id: None,
        forked_at_ms: None,
        created_at_ms: 1,
        updated_at_ms: 1,
    }
}

fn fixture() -> AppState {
    let mut state = AppState::new(Locale::ZhCn, ThemeMode::Dark, "tui-test".to_owned());
    state.connection = ConnectionStatus::Connected;
    let mut active = ActiveSession::new(session());
    active.lease_epoch = Some(3);
    active.projection.session = Some(session());
    active.projection.transcript = vec![
        TranscriptItem::User {
            id: "m1".to_owned(),
            content: "第一条用户消息".to_owned(),
            attachments: Vec::new(),
        },
        TranscriptItem::Assistant {
            id: "m2".to_owned(),
            content: "助手答复".to_owned(),
        },
        TranscriptItem::Tool {
            call_id: "call-1".to_owned(),
            name: "write_file".to_owned(),
            arguments: "{\"path\":\"src/main.rs\"}".to_owned(),
            result: None,
            status: ToolCallStatus::Running,
        },
        TranscriptItem::User {
            id: "m3".to_owned(),
            content: "第二条用户消息".to_owned(),
            attachments: Vec::new(),
        },
    ];
    state.active = Some(active);
    state.sessions = vec![session()];
    state
}

fn key(code: KeyCode) -> AppEvent {
    AppEvent::Key(KeyEvent::new(code, KeyModifiers::NONE))
}

fn typed(state: &mut AppState, text: &str) -> Vec<Effect> {
    state.composer.set_text(text);
    update(state, key(KeyCode::Enter))
}

fn approval() -> ApprovalRequest {
    ApprovalRequest {
        id: "approval-1".to_owned(),
        tool_call_id: "call-1".to_owned(),
        risk: ApprovalRisk::Medium,
        summary: "写入 src/main.rs".to_owned(),
        expires_at_ms: None,
        decision: None,
    }
}

fn memory() -> oc_protocol::MemoryEntryDto {
    serde_json::from_value(serde_json::json!({
        "id": "mem-1",
        "scope": "session",
        "scope_id": SESSION_ID,
        "kind": "fact",
        "content": "偏好中文注释",
        "importance": 4,
        "pinned": true,
        "trust": "user",
        "use_count": 0,
        "updated_at_ms": 1
    }))
    .expect("记忆 DTO")
}

#[test]
fn backtrack_forks_from_selected_user_message() {
    let mut state = fixture();
    assert!(
        typed(&mut state, "/backtrack")
            .iter()
            .all(|effect| matches!(effect, Effect::Extra(EffectExt::SaveSettings(_))))
    );
    assert!(matches!(
        state.overlay,
        Some(Overlay::Backtrack { selected: 0 })
    ));

    update(&mut state, key(KeyCode::Down));
    let effects = update(&mut state, key(KeyCode::Enter));
    assert!(state.overlay.is_none());
    assert_eq!(state.composer.text, "第二条用户消息");
    assert!(matches!(
        effects.as_slice(),
        [Effect::Extra(EffectExt::ForkAtMessage {
            message_id,
            restore_files: false,
            ..
        })] if message_id == "m3"
    ));
}

#[test]
fn backtrack_without_user_messages_reports_empty() {
    let mut state = fixture();
    state
        .active
        .as_mut()
        .expect("活动会话")
        .projection
        .transcript
        .retain(|item| !matches!(item, TranscriptItem::User { .. }));
    let effects = typed(&mut state, "/backtrack");
    assert!(
        effects
            .iter()
            .all(|effect| matches!(effect, Effect::Extra(EffectExt::SaveSettings(_))))
    );
    assert!(state.overlay.is_none());
    assert!(state.notice.is_some());
}

#[test]
fn backtrack_with_files_opens_checkpoints_after_fork() {
    let mut state = fixture();
    typed(&mut state, "/backtrack");
    let effects = update(&mut state, key(KeyCode::Char('f')));
    assert!(matches!(
        effects.as_slice(),
        [Effect::Extra(EffectExt::ForkAtMessage {
            restore_files: true,
            ..
        })]
    ));

    let effects = update(
        &mut state,
        AppEvent::BacktrackForked {
            session: session(),
            restore_files: true,
        },
    );
    assert!(state.pending_rewind);
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, Effect::OpenSession { .. }))
    );

    let effects = update(
        &mut state,
        AppEvent::SessionLoaded {
            session: session(),
            messages: Vec::new(),
            approvals: Vec::new(),
            questions: Vec::new(),
            last_seq: 0,
            summary: None,
        },
    );
    assert!(!state.pending_rewind);
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, Effect::Extra(EffectExt::LoadCheckpoints(_))))
    );
}

#[test]
fn rename_prompt_submits_session_update() {
    let mut state = fixture();
    typed(&mut state, "/rename");
    assert!(matches!(state.overlay, Some(Overlay::Prompt(_))));
    let effects = update(&mut state, key(KeyCode::Enter));
    assert!(matches!(
        effects.as_slice(),
        [Effect::UpdateSession { title: Some(title), .. }] if title == "T4 面板会话"
    ));
}

#[test]
fn export_writes_file_or_copies_markdown() {
    let mut state = fixture();
    let effects = typed(&mut state, "/export out.md");
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Extra(EffectExt::ExportFile { path, content })
            if path == "out.md" && content.contains("## Assistant")
    )));

    typed(&mut state, "/export");
    assert!(matches!(state.overlay, Some(Overlay::Prompt(_))));
    let effects = update(&mut state, key(KeyCode::Enter));
    assert!(matches!(
        effects.as_slice(),
        [Effect::Extra(EffectExt::CopyText(text))] if text.starts_with("# ")
    ));
}

#[test]
fn copy_all_and_diff_commands() {
    let mut state = fixture();
    let effects = typed(&mut state, "/copy all");
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Extra(EffectExt::CopyText(text)) if text.contains("第一条用户消息")
    )));

    let effects = typed(&mut state, "/diff src/main.rs");
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Extra(EffectExt::LoadGitDiff { session_id, path: Some(path) })
            if session_id == SESSION_ID && path == "src/main.rs"
    )));
}

#[test]
fn catalog_commands_open_panels_with_refresh_effects() {
    let mut state = fixture();
    let effects = typed(&mut state, "/memory");
    assert!(matches!(
        state.overlay,
        Some(Overlay::Catalog {
            kind: CatalogKind::Memory,
            ..
        })
    ));
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, Effect::Extra(EffectExt::LoadCatalog { .. })))
    );

    update(&mut state, key(KeyCode::Esc));
    let effects = typed(&mut state, "/prompts");
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, Effect::Extra(EffectExt::LoadPrompts)))
    );

    update(&mut state, key(KeyCode::Esc));
    let effects = typed(&mut state, "/mcp");
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, Effect::Extra(EffectExt::LoadMcpElicitations)))
    );

    update(&mut state, key(KeyCode::Esc));
    let effects = typed(&mut state, "/tools");
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, Effect::LoadModes))
    );
}

#[test]
fn catalog_memory_delete_and_detail_view() {
    let mut state = fixture();
    state.catalog.memories = vec![memory()];
    typed(&mut state, "/memory");
    let effects = update(&mut state, key(KeyCode::Char('d')));
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Extra(EffectExt::DeleteMemory { id }) if id == "mem-1"
    )));

    let effects = update(
        &mut state,
        AppEvent::CatalogDetail {
            title: oc_tui::i18n::Text::CatalogSkillBody,
            lines: vec!["# demo".to_owned()],
        },
    );
    assert!(effects.is_empty());
    assert!(matches!(state.overlay, Some(Overlay::TextOutput { .. })));
}

#[test]
fn approval_supports_always_allow_and_explain() {
    let mut state = fixture();
    state.overlay = Some(Overlay::Approval {
        approval: approval(),
        explain: None,
        selected: 0,
    });
    let effects = update(&mut state, key(KeyCode::Char('e')));
    assert!(matches!(
        effects.as_slice(),
        [Effect::Extra(EffectExt::ExplainApproval { tool_name, .. })]
            if tool_name == "write_file"
    ));

    let effects = update(
        &mut state,
        AppEvent::ApprovalExplained {
            approval_id: "approval-1".to_owned(),
            explain: "命中写文件规则".to_owned(),
        },
    );
    assert!(effects.is_empty());
    assert!(matches!(
        state.overlay,
        Some(Overlay::Approval {
            explain: Some(_),
            ..
        })
    ));

    let effects = update(&mut state, key(KeyCode::Char('4')));
    assert!(matches!(
        effects.as_slice(),
        [Effect::RespondApproval { decision, .. }] if *decision == ApprovalDecision::AllowAlways
    ));
}

#[test]
fn session_picker_filters_by_typed_query() {
    let mut state = fixture();
    let mut other = session();
    other.id = "session-2".to_owned();
    other.title = "另一个会话".to_owned();
    state.sessions.push(other);

    typed(&mut state, "/sessions");
    update(&mut state, key(KeyCode::Char('另')));
    let filtered = oc_tui::app::keys_overlay::filtered_sessions(&state, "另");
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].id, "session-2");

    let effects = update(&mut state, key(KeyCode::Enter));
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, Effect::OpenSession { session_id, .. } if session_id == "session-2"))
    );
}
