//! T7.4 会话标签、草稿恢复、/keymap、/raw、/ps 与 /stop 测试。

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use oc_client::TranscriptItem;
use oc_protocol::{BackgroundTaskDto, Session};
use oc_tui::app::effect::Effect;
use oc_tui::app::effect_extra::EffectExt;
use oc_tui::app::event::AppEvent;
use oc_tui::app::modal::SettingsTab;
use oc_tui::app::state::{ActiveSession, AppState, ConnectionStatus, Overlay, PanelKind};
use oc_tui::app::update::update;
use oc_tui::i18n::Locale;
use oc_tui::theme::ThemeMode;
use ratatui::Terminal;
use ratatui::backend::TestBackend;

const SESSION_ONE: &str = "session-1";
const SESSION_TWO: &str = "session-2";

fn session(id: &str, title: &str) -> Session {
    Session {
        id: id.to_owned(),
        project_id: "project-1".to_owned(),
        mode: "code".to_owned(),
        agent_profile: None,
        title: title.to_owned(),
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
    let first = session(SESSION_ONE, "one");
    let second = session(SESSION_TWO, "two");
    let mut active = ActiveSession::new(first.clone());
    active.lease_epoch = Some(3);
    active.projection.session = Some(first.clone());
    state.active = Some(active);
    state.sessions = vec![first, second];
    state.tabs = vec![SESSION_ONE.to_owned(), SESSION_TWO.to_owned()];
    state
}

fn key(code: KeyCode, modifiers: KeyModifiers) -> AppEvent {
    AppEvent::Key(KeyEvent::new(code, modifiers))
}

fn typed(state: &mut AppState, text: &str) -> Vec<Effect> {
    state.composer.set_text(text);
    update(state, key(KeyCode::Enter, KeyModifiers::NONE))
}

fn background_task(id: &str) -> BackgroundTaskDto {
    BackgroundTaskDto {
        id: id.to_owned(),
        session_id: SESSION_ONE.to_owned(),
        command: "sleep 10".to_owned(),
        status: "running".to_owned(),
        exit_code: None,
        started_at_ms: 1,
        finished_at_ms: None,
        total_bytes: 0,
        output_truncated: false,
    }
}

#[test]
fn ctrl_page_down_switches_tab_and_saves_draft() {
    let mut state = fixture();
    state.composer.set_text("draft one");
    let effects = update(&mut state, key(KeyCode::PageDown, KeyModifiers::CONTROL));
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::ReleaseController { session_id, .. } if session_id == SESSION_ONE
    )));
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::OpenSession { session_id, .. } if session_id == SESSION_TWO
    )));
    assert!(state.composer.text.is_empty());
    assert_eq!(
        state
            .settings
            .session_drafts
            .get(SESSION_ONE)
            .map(String::as_str),
        Some("draft one")
    );
}

#[test]
fn session_loaded_restores_draft_and_registers_tab() {
    let mut state = AppState::new(Locale::ZhCn, ThemeMode::Dark, "tui-test".to_owned());
    state.sessions = vec![session(SESSION_ONE, "one"), session(SESSION_TWO, "two")];
    state
        .settings
        .session_drafts
        .insert(SESSION_TWO.to_owned(), "restored draft".to_owned());
    update(
        &mut state,
        AppEvent::SessionLoaded {
            session: session(SESSION_TWO, "two"),
            messages: Vec::new(),
            approvals: Vec::new(),
            questions: Vec::new(),
            last_seq: 0,
            summary: None,
        },
    );
    assert!(state.tabs.contains(&SESSION_TWO.to_owned()));
    assert_eq!(state.composer.text, "restored draft");
}

#[test]
fn tab_list_and_raw_keymap_ps_commands_route_to_overlays() {
    let mut state = fixture();
    let _effects = typed(&mut state, "/tab list");
    assert!(matches!(state.overlay, Some(Overlay::TextOutput { .. })));
    state.overlay = None;

    state.active.as_mut().expect("active").projection.transcript = vec![TranscriptItem::User {
        id: "u1".to_owned(),
        content: "raw content".to_owned(),
        attachments: Vec::new(),
    }];
    typed(&mut state, "/raw");
    assert!(matches!(state.overlay, Some(Overlay::RawTranscript { .. })));
    let backend = TestBackend::new(100, 30);
    let mut terminal = Terminal::new(backend).expect("终端");
    terminal
        .draw(|frame| oc_tui::ui::draw(frame, &state))
        .expect("绘制");
    let rendered: String = terminal
        .backend()
        .buffer()
        .content
        .iter()
        .map(|cell| cell.symbol())
        .collect();
    assert!(rendered.replace(' ', "").contains("rawcontent"));

    state.overlay = None;
    typed(&mut state, "/keymap");
    assert!(matches!(
        state.overlay,
        Some(Overlay::Settings {
            tab: SettingsTab::Keymap,
            ..
        })
    ));
    state.overlay = None;
    let effects = typed(&mut state, "/ps");
    assert!(matches!(
        state.overlay,
        Some(Overlay::Panel {
            kind: PanelKind::Background,
            ..
        })
    ));
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, Effect::Extra(EffectExt::LoadPanels(_))))
    );
}

#[test]
fn stop_command_confirms_before_killing_session_tasks() {
    let mut state = fixture();
    state.panels.background = vec![background_task("bg-1")];
    let effects = typed(&mut state, "/stop");
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::PrepareStopSessionTasks { session_id } if session_id == SESSION_ONE
    )));
    update(
        &mut state,
        AppEvent::StopTasksReady {
            session_id: SESSION_ONE.to_owned(),
            background_ids: vec!["bg-1".to_owned()],
            terminal_ids: Vec::new(),
        },
    );
    assert!(matches!(state.overlay, Some(Overlay::StopConfirm(_))));
    let effects = update(&mut state, key(KeyCode::Char('y'), KeyModifiers::NONE));
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Extra(EffectExt::BackgroundKill { task_id }) if task_id == "bg-1"
    )));
    assert!(state.overlay.is_none());
}

#[test]
fn tab_bar_renders_when_multiple_sessions_are_open() {
    let state = fixture();
    let backend = TestBackend::new(100, 30);
    let mut terminal = Terminal::new(backend).expect("终端");
    terminal
        .draw(|frame| oc_tui::ui::draw(frame, &state))
        .expect("绘制");
    let rendered: String = terminal
        .backend()
        .buffer()
        .content
        .iter()
        .map(|cell| cell.symbol())
        .collect();
    assert!(rendered.contains("one"));
    assert!(rendered.contains("two"));
}

#[test]
fn tick_autosaves_draft_and_submit_clears_it() {
    let mut state = fixture();
    state.composer.set_text("auto draft");
    for _ in 0..8 {
        update(&mut state, AppEvent::Tick);
    }
    assert_eq!(
        state
            .settings
            .session_drafts
            .get(SESSION_ONE)
            .map(String::as_str),
        Some("auto draft")
    );
    state.composer.set_text("hello");
    let effects = update(&mut state, key(KeyCode::Enter, KeyModifiers::NONE));
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, Effect::SubmitTurn { .. }))
    );
    assert!(
        !state.settings.session_drafts.contains_key(SESSION_ONE),
        "提交后应删除自动恢复草稿"
    );
}
