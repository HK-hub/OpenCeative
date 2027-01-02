//! T7.3 多根工作区 TUI 测试：`--add-dir`、`/add-dir`、`/dirs` 与会话合并。

use clap::Parser;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use oc_client::ControllerStatus;
use oc_protocol::Session;
use oc_tui::app::effect::Effect;
use oc_tui::app::effect_extra::EffectExt;
use oc_tui::app::event::AppEvent;
use oc_tui::app::state::{ActiveSession, AppState, ConnectionStatus, Overlay};
use oc_tui::app::update::update;
use oc_tui::{CliArgs, i18n::Locale, theme::ThemeMode};

const SESSION_ID: &str = "session-1";

fn session() -> Session {
    Session {
        id: SESSION_ID.to_owned(),
        project_id: "project-1".to_owned(),
        mode: "code".to_owned(),
        agent_profile: None,
        title: "T7 多根会话".to_owned(),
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

fn extra_dir() -> String {
    std::env::temp_dir()
        .canonicalize()
        .expect("规范化临时目录")
        .to_string_lossy()
        .into_owned()
}

#[test]
fn cli_accepts_repeatable_add_dir() {
    let args = CliArgs::try_parse_from([
        "opencreative-tui",
        "--add-dir",
        "C:/workspace/extra-a",
        "--add-dir",
        "C:/workspace/extra-b",
    ])
    .expect("解析 CLI 参数");
    assert_eq!(args.additional_dirs.len(), 2);
}

#[test]
fn add_dir_updates_session_and_dirs_displays_roots() {
    let path = extra_dir();
    let mut state = fixture();
    let effects = typed(&mut state, &format!("/add-dir {path}"));
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::UpdateSession {
            additional_dirs: Some(dirs),
            ..
        } if dirs == &vec![path.clone()]
    )));
    let mut updated = session();
    updated.additional_dirs = vec![path.clone()];
    update(&mut state, AppEvent::SessionUpdated(updated));
    assert_eq!(state.additional_dirs, vec![path.clone()]);

    let effects = typed(&mut state, &format!("/add-dir {path}"));
    assert!(
        effects
            .iter()
            .all(|effect| matches!(effect, Effect::Extra(EffectExt::SaveSettings(_))))
    );
    assert!(state.notice.is_some());

    let effects = typed(&mut state, "/dirs");
    assert!(
        effects
            .iter()
            .all(|effect| matches!(effect, Effect::Extra(EffectExt::SaveSettings(_))))
    );
    let Some(Overlay::TextOutput { lines, .. }) = state.overlay.as_ref() else {
        panic!("应打开目录列表浮层");
    };
    assert!(lines.iter().any(|line| line.contains(&path)));
}

#[test]
fn session_loaded_cli_dirs_merge_after_controller_claim() {
    let extra = "C:/workspace/cli-extra".to_owned();
    let mut state = fixture();
    state.cli_add_dirs = vec![extra.clone()];
    update(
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
    assert!(state.pending_cli_merge);

    let effects = update(
        &mut state,
        AppEvent::ControllerChecked {
            session_id: SESSION_ID.to_owned(),
            result: Ok(ControllerStatus::Leased { lease_epoch: 3 }),
        },
    );
    assert!(matches!(
        effects.as_slice(),
        [Effect::UpdateSession {
            additional_dirs: Some(dirs),
            ..
        }] if dirs == &vec![extra.clone()]
    ));
    assert_eq!(state.additional_dirs, vec![extra]);
    assert!(!state.pending_cli_merge);
}

#[test]
fn new_session_carries_current_additional_dirs() {
    let mut state = fixture();
    state.additional_dirs = vec!["C:/workspace/extra".to_owned()];
    let effects = typed(&mut state, "/new");
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::CreateSession { additional_dirs, .. }
            if additional_dirs == &vec!["C:/workspace/extra".to_owned()]
    )));
}
