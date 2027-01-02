//! T6 会话生命周期与输入体验测试：`/cd` `/pwd` `/archive` `/delete` `/team`
//! `/stash` `/effort` 与归档/删除事件归并。

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use oc_protocol::{Session, TeamMemberDto};
use oc_tui::app::effect::Effect;
use oc_tui::app::effect_extra::EffectExt;
use oc_tui::app::event::AppEvent;
use oc_tui::app::state::{ActiveSession, AppState, ConnectionStatus, Overlay, PanelKind};
use oc_tui::app::update::update;
use oc_tui::i18n::Locale;
use oc_tui::theme::ThemeMode;

const SESSION_ID: &str = "session-1";
const EFFORT_KEY: &str = "harness.reasoning_effort";

fn session() -> Session {
    Session {
        id: SESSION_ID.to_owned(),
        project_id: "project-1".to_owned(),
        mode: "code".to_owned(),
        agent_profile: None,
        title: "生命周期会话".to_owned(),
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

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "oc-tui-t6-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|value| value.as_nanos())
            .unwrap_or_default()
    ));
    std::fs::create_dir_all(&dir).expect("创建临时目录");
    dir
}

#[test]
fn cd_command_validates_directory_prompt_and_pwd_shows_cwd() {
    let mut state = fixture();
    let effects = typed(&mut state, "/cd");
    assert!(
        effects
            .iter()
            .all(|effect| matches!(effect, Effect::Extra(EffectExt::SaveSettings(_))))
    );
    assert!(matches!(state.overlay, Some(Overlay::Prompt(_))));
    state.overlay = None;

    let effects = typed(&mut state, "/cd /definitely/not/exist/oc");
    assert!(
        effects
            .iter()
            .all(|effect| matches!(effect, Effect::Extra(EffectExt::SaveSettings(_))))
    );
    assert!(state.notice.is_some());
    state.notice = None;

    let dir = temp_dir("cd");
    let expected_name = dir
        .file_name()
        .expect("目录名")
        .to_string_lossy()
        .into_owned();
    let effects = typed(&mut state, &format!("/cd {}", dir.display()));
    assert!(matches!(
        effects.as_slice(),
        [Effect::UpdateSession { cwd: Some(path), .. }] if path.ends_with(&expected_name)
    ));
    assert!(state.notice.is_none());

    let effects = typed(&mut state, "/pwd");
    assert!(
        effects
            .iter()
            .all(|effect| matches!(effect, Effect::Extra(EffectExt::SaveSettings(_))))
    );
    let rendered = state
        .notice
        .as_ref()
        .map(|notice| notice.render(state.locale))
        .unwrap_or_default();
    assert!(
        rendered.contains("/workspace"),
        "应显示当前工作目录：{rendered}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn archive_toggles_based_on_session_state_and_updates_event() {
    let mut state = fixture();
    let effects = typed(&mut state, "/archive");
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::ArchiveSession { session_id, lease_epoch: 3, archived: true } if session_id == SESSION_ID
    )));
    update(
        &mut state,
        AppEvent::SessionArchived {
            session_id: SESSION_ID.to_owned(),
            archived: true,
        },
    );
    assert!(state.archived_sessions.contains(&SESSION_ID.to_owned()));
    let effects = typed(&mut state, "/archive");
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::ArchiveSession {
            archived: false,
            ..
        }
    )));
}

#[test]
fn delete_confirm_requires_y_and_event_clears_active_session() {
    let mut state = fixture();
    let effects = typed(&mut state, "/delete");
    assert!(
        effects
            .iter()
            .all(|effect| matches!(effect, Effect::Extra(EffectExt::SaveSettings(_))))
    );
    assert!(matches!(state.overlay, Some(Overlay::DeleteConfirm(_))));

    let effects = update(&mut state, key(KeyCode::Char('n')));
    assert!(effects.is_empty());
    assert!(state.overlay.is_none());

    typed(&mut state, "/delete");
    let effects = update(&mut state, key(KeyCode::Char('y')));
    assert!(matches!(
        effects.as_slice(),
        [Effect::DeleteSession { session_id, lease_epoch: 3 }] if session_id == SESSION_ID
    ));

    let effects = update(&mut state, AppEvent::SessionDeleted(SESSION_ID.to_owned()));
    assert!(state.active.is_none());
    assert!(state.sessions.is_empty());
    assert!(matches!(effects.as_slice(), [Effect::LoadSessions]));
}

#[test]
fn team_command_loads_roster_and_opens_team_panel() {
    let mut state = fixture();
    let effects = typed(&mut state, "/team");
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Extra(EffectExt::LoadTeam { session_id }) if session_id == SESSION_ID
    )));

    update(&mut state, AppEvent::TeamLoaded(Vec::new()));
    assert!(state.overlay.is_none());
    assert!(state.notice.is_some());
    state.notice = None;

    update(
        &mut state,
        AppEvent::TeamLoaded(vec![TeamMemberDto {
            session_id: "member-1".to_owned(),
            team_id: SESSION_ID.to_owned(),
            name: "researcher".to_owned(),
            role: "research".to_owned(),
            status: "idle".to_owned(),
            created_at_ms: 1,
            updated_at_ms: 2,
        }]),
    );
    assert!(matches!(
        state.overlay,
        Some(Overlay::Panel {
            kind: PanelKind::Team,
            selected: 0
        })
    ));
}

#[test]
fn stash_saves_restores_and_handles_named_entries() {
    let mut state = fixture();
    state.composer.set_text("待发送草稿");
    let effects = update(
        &mut state,
        AppEvent::Key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::ALT)),
    );
    assert!(matches!(
        effects.as_slice(),
        [Effect::Extra(EffectExt::SaveSettings(_))]
    ));
    assert_eq!(state.settings.stashes.len(), 1);
    assert!(state.composer.text.is_empty());

    let effects = typed(&mut state, "/stash pop");
    assert!(matches!(
        effects.as_slice(),
        [Effect::Extra(EffectExt::SaveSettings(_))]
    ));
    assert_eq!(state.composer.text, "待发送草稿");
    assert!(state.settings.stashes.is_empty());

    state
        .settings
        .stashes
        .insert("named".to_owned(), "命名草稿".to_owned());
    let effects = typed(&mut state, "/stash named");
    assert!(matches!(
        effects.as_slice(),
        [Effect::Extra(EffectExt::SaveSettings(_))]
    ));
    assert_eq!(state.composer.text, "命名草稿");

    state.notice = None;
    let effects = typed(&mut state, "/stash missing");
    assert!(effects.is_empty());
    assert!(state.notice.is_some());
}

#[test]
fn effort_command_sets_clears_and_rejects_invalid_values() {
    let mut state = fixture();
    let effects = typed(&mut state, "/effort high");
    assert!(
        effects.iter().any(|effect| matches!(
            effect,
            Effect::SetSessionConfig { key, value, .. }
                if key == EFFORT_KEY && value == "high"
        )),
        "应写入会话作用域推理强度：{effects:?}"
    );
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, Effect::Extra(EffectExt::SaveSettings(_))))
    );

    let effects = typed(&mut state, "/effort clear");
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::UnsetSessionConfig { key, .. } if key == EFFORT_KEY
    )));

    state.notice = None;
    let effects = typed(&mut state, "/effort turbo");
    assert!(effects.is_empty());
    assert!(state.notice.is_some());

    state.notice = None;
    let effects = typed(&mut state, "/effort");
    assert!(effects.is_empty());
    let rendered = state
        .notice
        .as_ref()
        .map(|notice| notice.render(state.locale))
        .unwrap_or_default();
    assert!(
        rendered.contains("推理强度"),
        "应显示当前推理强度：{rendered}"
    );
}
