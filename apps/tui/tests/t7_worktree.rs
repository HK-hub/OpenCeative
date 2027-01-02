//! T7.2 Worktree 浏览器 reducer、刷新、只读保护与 cwd 切换测试。

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use oc_protocol::{Session, WorktreeDto};
use oc_tui::app::effect::Effect;
use oc_tui::app::effect_extra::EffectExt;
use oc_tui::app::event::AppEvent;
use oc_tui::app::state::{ActiveSession, AppState, ConnectionStatus, Overlay, PanelKind};
use oc_tui::app::update::update;
use oc_tui::i18n::Locale;
use oc_tui::theme::ThemeMode;
use ratatui::Terminal;
use ratatui::backend::TestBackend;

const SESSION_ID: &str = "session-1";

fn session() -> Session {
    Session {
        id: SESSION_ID.to_owned(),
        project_id: "project-1".to_owned(),
        mode: "code".to_owned(),
        agent_profile: None,
        title: "T7 Worktree 会话".to_owned(),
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

fn worktree(name: &str, path: &str) -> WorktreeDto {
    WorktreeDto {
        id: format!("wt-{name}"),
        name: name.to_owned(),
        repo_root: "/workspace".to_owned(),
        path: path.to_owned(),
        branch: format!("oc-wt/{name}"),
        base_branch: "HEAD".to_owned(),
        task_id: None,
        status: "active".to_owned(),
        created_at_ms: 1,
        updated_at_ms: 2,
    }
}

fn render_text(state: &AppState) -> String {
    let backend = TestBackend::new(100, 30);
    let mut terminal = Terminal::new(backend).expect("终端");
    terminal
        .draw(|frame| oc_tui::ui::draw(frame, state))
        .expect("绘制");
    terminal
        .backend()
        .buffer()
        .content
        .iter()
        .map(|cell| cell.symbol())
        .collect()
}

#[test]
fn worktrees_command_loads_and_renders_records() {
    let mut state = fixture();
    let effects = typed(&mut state, "/worktrees");
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Extra(EffectExt::LoadWorktrees { session_id }) if session_id == SESSION_ID
    )));
    assert!(matches!(
        state.overlay,
        Some(Overlay::Panel {
            kind: PanelKind::Worktrees,
            selected: 0
        })
    ));

    update(
        &mut state,
        AppEvent::WorktreesLoaded(vec![
            worktree("auth", "/tmp/auth"),
            worktree("docs", "/tmp/docs"),
        ]),
    );
    assert_eq!(state.panels.worktrees.len(), 2);
    let rendered = render_text(&state);
    assert!(rendered.contains("auth"));
    assert!(rendered.contains("oc-wt/auth"));
    assert!(rendered.contains("/tmp/auth"));

    update(&mut state, key(KeyCode::Down));
    let effects = update(&mut state, key(KeyCode::Char('r')));
    assert!(matches!(
        effects.as_slice(),
        [Effect::Extra(EffectExt::LoadWorktrees { session_id })] if session_id == SESSION_ID
    ));
    assert!(matches!(
        state.overlay,
        Some(Overlay::Panel {
            kind: PanelKind::Worktrees,
            selected: 1
        })
    ));
}

#[test]
fn worktree_enter_switches_session_cwd() {
    let temp = std::env::temp_dir().canonicalize().expect("临时目录");
    let path = temp.to_string_lossy().into_owned();
    let mut state = fixture();
    typed(&mut state, "/worktrees");
    update(
        &mut state,
        AppEvent::WorktreesLoaded(vec![worktree("docs", &path)]),
    );
    let effects = update(&mut state, key(KeyCode::Enter));
    assert!(matches!(
        effects.as_slice(),
        [Effect::UpdateSession { cwd: Some(target), .. }] if target == &path
    ));
    assert!(state.overlay.is_none());
}

#[test]
fn worktree_enter_in_read_only_mode_reports_notice() {
    let path = std::env::temp_dir().to_string_lossy().into_owned();
    let mut state = fixture();
    typed(&mut state, "/worktrees");
    update(
        &mut state,
        AppEvent::WorktreesLoaded(vec![worktree("docs", &path)]),
    );
    if let Some(active) = state.active.as_mut() {
        active.lease_epoch = None;
        active.read_only = true;
    }
    let effects = update(&mut state, key(KeyCode::Enter));
    assert!(effects.is_empty());
    assert!(state.notice.is_some());
    assert!(matches!(
        state.overlay,
        Some(Overlay::Panel {
            kind: PanelKind::Worktrees,
            ..
        })
    ));
}
