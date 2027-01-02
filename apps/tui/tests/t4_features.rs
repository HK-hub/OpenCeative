//! T4 功能测试：输入框编辑（撤销 / kill-ring / 按词移动）、模糊补全排序、
//! 可配置状态栏、目录缓存与回合通知。

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use oc_client::ClientEvent;
use oc_protocol::{Event, EventKind, Session};
use oc_tui::app::composer::ComposerState;
use oc_tui::app::effect::Effect;
use oc_tui::app::effect_extra::EffectExt;
use oc_tui::app::event::AppEvent;
use oc_tui::app::fuzzy::{fuzzy_filter, fuzzy_match};
use oc_tui::app::state::{ActiveSession, AppState, ConnectionStatus, Overlay};
use oc_tui::app::status_line::{StatusItem, default_items, parse_items, resolve_items};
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
        title: "T4 会话".to_owned(),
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
    active.model = "gpt-5".to_owned();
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

fn render(state: &AppState) -> String {
    let backend = TestBackend::new(100, 28);
    let mut terminal = Terminal::new(backend).expect("终端");
    terminal
        .draw(|frame| oc_tui::ui::draw(frame, state))
        .expect("绘制");
    format!("{}", terminal.backend())
}

fn persistent(kind: EventKind) -> ClientEvent {
    ClientEvent::Persistent(Event {
        seq: 1,
        session_id: SESSION_ID.to_owned(),
        kind,
        payload: serde_json::json!({}),
        created_at_ms: 1,
    })
}

fn statusline_items(state: &AppState) -> Vec<StatusItem> {
    match state.overlay.as_ref() {
        Some(Overlay::Statusline { items, .. }) => items.clone(),
        other => panic!("期望状态栏选择器，实际：{other:?}"),
    }
}

#[test]
fn composer_undo_merges_continuous_typing() {
    let mut composer = ComposerState::default();
    composer.set_text("base");
    composer.insert_str("a");
    composer.insert_str("b");
    assert_eq!(composer.text, "baseab");
    assert!(composer.undo());
    assert_eq!(composer.text, "base");
    assert!(composer.undo());
    assert_eq!(composer.text, "");
    assert!(!composer.undo());
}

#[test]
fn composer_kill_ring_yank_and_word_moves() {
    let mut composer = ComposerState::default();
    composer.set_text("one two");
    composer.move_home();
    assert!(composer.kill_to_line_end());
    assert_eq!(composer.text, "");
    assert!(composer.yank());
    assert_eq!(composer.text, "one two");

    composer.set_text("foo bar baz");
    composer.move_home();
    composer.move_word_forward();
    assert_eq!(composer.cursor, 4);
    composer.move_word_forward();
    assert_eq!(composer.cursor, 8);
    composer.move_word_backward();
    assert_eq!(composer.cursor, 4);
    assert!(composer.kill_word_backward());
    assert_eq!(composer.text, "bar baz");
    assert_eq!(composer.cursor, 0);
}

#[test]
fn composer_edits_are_cjk_safe() {
    let mut composer = ComposerState::default();
    composer.set_text("中文测试");
    composer.backspace();
    assert_eq!(composer.text, "中文测");
    assert_eq!(composer.cursor, 3);
    composer.move_left();
    composer.delete();
    assert_eq!(composer.text, "中文");
    assert_eq!(composer.cursor, 2);
}

#[test]
fn fuzzy_filter_ranks_exact_before_prefix_and_drops_non_match() {
    let items = vec!["settings".to_owned(), "set".to_owned(), "status".to_owned()];
    let ranked = fuzzy_filter("set", &items, |item| item.clone());
    let names: Vec<&str> = ranked.iter().map(|item| item.as_str()).collect();
    assert_eq!(names, vec!["set", "settings"]);
    assert!(!fuzzy_match("abc", "xyz").matches);
    assert!(fuzzy_match("", "任意文本").matches);
}

#[test]
fn statusline_selector_toggles_reorders_and_persists() {
    let mut state = fixture();
    assert!(
        typed(&mut state, "/statusline")
            .iter()
            .all(|effect| matches!(effect, Effect::Extra(EffectExt::SaveSettings(_))))
    );
    assert_eq!(statusline_items(&state), default_items());

    update(&mut state, key(KeyCode::Char(' ')));
    assert!(!statusline_items(&state).contains(&StatusItem::Connection));

    update(&mut state, key(KeyCode::Char('d')));
    assert_eq!(statusline_items(&state), default_items());

    update(&mut state, key(KeyCode::Char('J')));
    let items = statusline_items(&state);
    assert_eq!(items[0], StatusItem::Model);
    assert_eq!(items[1], StatusItem::Connection);

    let effects = update(&mut state, key(KeyCode::Enter));
    assert!(state.overlay.is_none());
    assert!(matches!(
        effects.as_slice(),
        [Effect::Extra(EffectExt::SaveSettings(_))]
    ));
    assert_eq!(
        state.settings.status_line.first().map(String::as_str),
        Some("model")
    );
}

#[test]
fn statusline_escape_closes_without_saving() {
    let mut state = fixture();
    typed(&mut state, "/statusline");
    let effects = update(&mut state, key(KeyCode::Esc));
    assert!(effects.is_empty());
    assert!(state.overlay.is_none());
    assert!(state.settings.status_line.is_empty());
}

#[test]
fn statusline_config_parsing_and_fallback() {
    assert_eq!(resolve_items(&[]), default_items());
    assert_eq!(resolve_items(&["unknown".to_owned()]), default_items());
    assert_eq!(
        parse_items(&["model".to_owned(), "model".to_owned(), "status".to_owned()]),
        vec![StatusItem::Model, StatusItem::Connection]
    );
    assert_eq!(
        StatusItem::parse("permission-mode"),
        Some(StatusItem::Permission)
    );
    assert_eq!(StatusItem::parse("nope"), None);
}

#[test]
fn status_bar_renders_only_configured_items() {
    let mut state = fixture();
    state.settings.status_line = vec!["connection".to_owned(), "model".to_owned()];
    let output = render(&state);
    assert!(output.contains("已连接"));
    assert!(output.contains("模型"));
    assert!(!output.contains("权限"));
}

#[test]
fn catalog_loaded_updates_status_counts() {
    let mut state = fixture();
    let memory: oc_protocol::MemoryEntryDto = serde_json::from_value(serde_json::json!({
        "id": "m1",
        "scope": "session",
        "scope_id": SESSION_ID,
        "kind": "fact",
        "content": "偏好使用中文注释",
        "importance": 3,
        "pinned": true,
        "trust": "user",
        "use_count": 0,
        "updated_at_ms": 1
    }))
    .expect("记忆 DTO");
    let enabled: oc_protocol::EventTriggerDto = serde_json::from_value(serde_json::json!({
        "id": "t1",
        "session_id": SESSION_ID,
        "name": "停止后总结",
        "event_name": "Stop",
        "prompt": "总结本轮改动",
        "cooldown_ms": 1000,
        "enabled": true,
        "last_fired_at_ms": null,
        "created_at_ms": 1,
        "updated_at_ms": 1
    }))
    .expect("触发器 DTO");
    let disabled: oc_protocol::EventTriggerDto = serde_json::from_value(serde_json::json!({
        "id": "t2",
        "session_id": SESSION_ID,
        "name": "工具失败提醒",
        "event_name": "PostToolUseFailure",
        "prompt": "检查失败原因",
        "cooldown_ms": 1000,
        "enabled": false,
        "last_fired_at_ms": null,
        "created_at_ms": 1,
        "updated_at_ms": 1
    }))
    .expect("触发器 DTO");

    let effects = update(
        &mut state,
        AppEvent::CatalogLoaded {
            memories: vec![memory],
            triggers: vec![enabled, disabled],
        },
    );
    assert!(effects.is_empty());
    assert_eq!(state.catalog.memories.len(), 1);
    assert_eq!(state.catalog.enabled_triggers(), 1);
}

#[test]
fn turn_notifications_respect_local_switch() {
    let mut state = fixture();
    state.settings.notifications = true;
    let effects = update(
        &mut state,
        AppEvent::ClientEvent(persistent(EventKind::TurnCompleted)),
    );
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, Effect::Extra(EffectExt::Notify { .. })))
    );

    state.settings.notifications = false;
    let effects = update(
        &mut state,
        AppEvent::ClientEvent(persistent(EventKind::TurnFailed)),
    );
    assert!(
        !effects
            .iter()
            .any(|effect| matches!(effect, Effect::Extra(EffectExt::Notify { .. })))
    );
}
