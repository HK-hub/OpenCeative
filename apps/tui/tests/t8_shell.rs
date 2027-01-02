//! T8.2 用户 Shell 模式：输入、运行态、取消与输出浮层测试。

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use oc_protocol::{Session, SessionShellResult, SessionShellStatus};
use oc_tui::app::effect::Effect;
use oc_tui::app::effect_extra::EffectExt;
use oc_tui::app::event::AppEvent;
use oc_tui::app::state::{ActiveSession, AppState, ConnectionStatus, Overlay};
use oc_tui::app::update::update;
use oc_tui::i18n::Locale;
use oc_tui::theme::ThemeMode;
use ratatui::Terminal;
use ratatui::backend::TestBackend;

const SESSION_ID: &str = "session-shell";

fn session() -> Session {
    Session {
        id: SESSION_ID.to_owned(),
        project_id: "project-1".to_owned(),
        mode: "code".to_owned(),
        agent_profile: None,
        title: "Shell 测试".to_owned(),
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
    active.projection.session = Some(session());
    active.lease_epoch = Some(1);
    state.active = Some(active);
    state.sessions = vec![session()];
    state
}

fn key(code: KeyCode) -> AppEvent {
    AppEvent::Key(KeyEvent::new(code, KeyModifiers::NONE))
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
fn bang_command_executes_and_second_command_is_rejected_while_running() {
    let mut state = fixture();
    state.composer.set_text("!echo shell-ok");
    let effects = update(&mut state, key(KeyCode::Enter));
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Extra(EffectExt::ShellExecute { shell_id, command, .. })
            if shell_id.starts_with("sh-") && command == "echo shell-ok"
    )));
    let pending = state.active_shell.clone().expect("应记录运行中的 Shell");

    state.composer.set_text("!ls");
    let effects = update(&mut state, key(KeyCode::Enter));
    assert!(effects.is_empty(), "并发 Shell 应被拒绝");
    assert_eq!(state.composer.text, "!ls");
    assert_eq!(state.active_shell.as_ref(), Some(&pending));
}

#[test]
fn shell_output_overlay_can_scroll_copy_and_close() {
    let mut state = fixture();
    state.composer.set_text("!echo hi");
    let effects = update(&mut state, key(KeyCode::Enter));
    let shell_id = effects
        .iter()
        .find_map(|effect| match effect {
            Effect::Extra(EffectExt::ShellExecute { shell_id, .. }) => Some(shell_id.clone()),
            _ => None,
        })
        .expect("ShellExecute");
    update(
        &mut state,
        AppEvent::ShellFinished(SessionShellResult {
            shell_id,
            status: SessionShellStatus::Completed,
            output: "exit_code=0\nstdout:\nhi\nstderr:\n".to_owned(),
        }),
    );
    assert!(state.active_shell.is_none());
    assert!(matches!(state.overlay, Some(Overlay::ShellOutput(_))));
    let rendered = render_text(&state);
    assert!(
        rendered.replace(' ', "").contains("Shell输出"),
        "渲染：{rendered}"
    );
    assert!(rendered.contains("echo hi"), "渲染：{rendered}");
    assert!(rendered.contains("hi"), "渲染：{rendered}");

    let effects = update(&mut state, key(KeyCode::Char('c')));
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Extra(EffectExt::CopyText(text)) if text.contains("hi")
    )));
    update(&mut state, key(KeyCode::Esc));
    assert!(state.overlay.is_none());
}

#[test]
fn escape_cancels_running_shell() {
    let mut state = fixture();
    state.composer.set_text("!sleep 10");
    update(&mut state, key(KeyCode::Enter));
    let shell_id = state
        .active_shell
        .as_ref()
        .expect("运行中 Shell")
        .shell_id
        .clone();
    let effects = update(&mut state, key(KeyCode::Esc));
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Extra(EffectExt::ShellCancel { shell_id: target, .. })
            if target == &shell_id
    )));
}
