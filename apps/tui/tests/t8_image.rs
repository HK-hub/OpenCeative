//! T8.4 终端图片预览：附件收集、默认最近图片、左右切换与关闭测试。

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use oc_protocol::{MessageAttachment, MessageAttachmentKind, Session};
use oc_tui::app::event::AppEvent;
use oc_tui::app::modal::Overlay;
use oc_tui::app::state::{ActiveSession, AppState, ConnectionStatus};
use oc_tui::app::update::update;
use oc_tui::i18n::Locale;
use oc_tui::theme::ThemeMode;
use ratatui::Terminal;
use ratatui::backend::TestBackend;

const SESSION_ID: &str = "session-image";
const PNG_BASE64: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";

fn session() -> Session {
    Session {
        id: SESSION_ID.to_owned(),
        project_id: "project-1".to_owned(),
        mode: "code".to_owned(),
        agent_profile: None,
        title: "图片测试".to_owned(),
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

fn image(name: &str, data_base64: &str) -> MessageAttachment {
    MessageAttachment {
        kind: MessageAttachmentKind::Image,
        name: Some(name.to_owned()),
        mime_type: "image/png".to_owned(),
        data_base64: Some(data_base64.to_owned()),
        url: None,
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
fn preview_switches_multiple_images_and_closes() {
    let mut state = fixture();
    state
        .composer
        .attachments
        .push(image("one.png", PNG_BASE64));
    state
        .composer
        .attachments
        .push(image("two.png", PNG_BASE64));
    state.composer.set_text("/preview");
    update(&mut state, key(KeyCode::Enter));
    assert!(matches!(state.overlay, Some(Overlay::ImagePreview)));
    let Some(preview) = state.image_preview.as_ref() else {
        panic!("应创建图片预览状态");
    };
    assert_eq!(preview.index, 1, "默认预览最近一张");
    assert_eq!(preview.targets.len(), 2);
    let rendered = render_text(&state);
    let compact = rendered.replace(' ', "");
    assert!(compact.contains("图片预览"), "渲染：{rendered}");
    assert!(compact.contains("2/2"), "渲染：{rendered}");

    update(&mut state, key(KeyCode::Char('h')));
    assert_eq!(state.image_preview.as_ref().expect("预览").index, 0);
    update(&mut state, key(KeyCode::Char('l')));
    assert_eq!(state.image_preview.as_ref().expect("预览").index, 1);
    update(&mut state, key(KeyCode::Esc));
    assert!(state.overlay.is_none());
    assert!(state.image_preview.is_none());
}

#[test]
fn preview_reports_missing_and_invalid_images_without_opening_overlay() {
    let mut state = fixture();
    state.composer.set_text("/preview");
    update(&mut state, key(KeyCode::Enter));
    assert!(state.overlay.is_none());
    assert!(state.notice.is_some());

    state
        .composer
        .attachments
        .push(image("broken.png", "not-base64"));
    state.composer.set_text("/preview 1");
    update(&mut state, key(KeyCode::Enter));
    assert!(state.overlay.is_none());
    assert!(state.image_preview.is_none());
    assert!(state.notice.is_some());
}
