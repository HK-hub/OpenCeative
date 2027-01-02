//! T8.3 `/btw` 侧问：命令、加载态、回答渲染、复制与关闭测试。

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use oc_protocol::Session;
use oc_tui::app::effect::Effect;
use oc_tui::app::effect_extra::EffectExt;
use oc_tui::app::event::AppEvent;
use oc_tui::app::modal::{Overlay, PromptPurpose};
use oc_tui::app::state::{ActiveSession, AppState, ConnectionStatus};
use oc_tui::app::update::update;
use oc_tui::i18n::Locale;
use oc_tui::theme::ThemeMode;
use ratatui::Terminal;
use ratatui::backend::TestBackend;

const SESSION_ID: &str = "session-btw";

fn session() -> Session {
    Session {
        id: SESSION_ID.to_owned(),
        project_id: "project-1".to_owned(),
        mode: "code".to_owned(),
        agent_profile: None,
        title: "BTW 测试".to_owned(),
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
fn btw_command_runs_once_and_renders_answer_with_copy() {
    let mut state = fixture();
    state.composer.set_text("/btw 项目代号是什么？");
    let effects = update(&mut state, key(KeyCode::Enter));
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Extra(EffectExt::SideQuestion { question, .. })
            if question == "项目代号是什么？"
    )));
    assert!(matches!(state.overlay, Some(Overlay::SideQuestion(_))));
    let loading = render_text(&state);
    assert!(
        loading.replace(' ', "").contains("正在生成侧问回答"),
        "渲染：{loading}"
    );

    update(
        &mut state,
        AppEvent::SideQuestionLoaded {
            question: "项目代号是什么？".to_owned(),
            answer: Ok("项目代号是 **Orion**。".to_owned()),
        },
    );
    let rendered = render_text(&state);
    assert!(rendered.contains("Orion"), "渲染：{rendered}");
    let effects = update(&mut state, key(KeyCode::Char('c')));
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Extra(EffectExt::CopyText(text)) if text.contains("Orion")
    )));
    update(&mut state, key(KeyCode::Esc));
    assert!(state.overlay.is_none());
}

#[test]
fn bare_btw_opens_question_prompt() {
    let mut state = fixture();
    state.composer.set_text("/btw");
    update(&mut state, key(KeyCode::Enter));
    let Some(Overlay::Prompt(prompt)) = state.overlay.as_ref() else {
        panic!("应打开侧问输入浮层");
    };
    assert_eq!(prompt.purpose, PromptPurpose::SideQuestion);
}
