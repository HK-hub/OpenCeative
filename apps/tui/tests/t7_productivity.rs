//! T7.4 效率体验测试：历史搜索、命令 MRU/分类与文件 frecency。

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use oc_protocol::{Session, WorkspaceFileMatch};
use oc_tui::app::command_categories::{CommandCategory, palette_matches};
use oc_tui::app::commands::COMMANDS;
use oc_tui::app::effect::Effect;
use oc_tui::app::event::AppEvent;
use oc_tui::app::frecency;
use oc_tui::app::state::{ActiveSession, AppState, ConnectionStatus, Overlay};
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
        title: "T7 效率会话".to_owned(),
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

fn key(code: KeyCode, modifiers: KeyModifiers) -> AppEvent {
    AppEvent::Key(KeyEvent::new(code, modifiers))
}

fn typed(state: &mut AppState, text: &str) -> Vec<Effect> {
    state.composer.set_text(text);
    update(state, key(KeyCode::Enter, KeyModifiers::NONE))
}

#[test]
fn ctrl_r_history_search_filters_and_fills_composer() {
    let mut state = fixture();
    state.composer.history = vec!["first prompt".to_owned(), "second prompt".to_owned()];
    update(&mut state, key(KeyCode::Char('r'), KeyModifiers::CONTROL));
    assert!(matches!(state.overlay, Some(Overlay::HistorySearch { .. })));
    for character in "first".chars() {
        update(
            &mut state,
            key(KeyCode::Char(character), KeyModifiers::NONE),
        );
    }
    update(&mut state, key(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(state.composer.text, "first prompt");
    assert!(state.overlay.is_none());
}

#[test]
fn command_palette_groups_categories_and_prioritizes_recent() {
    let recent = vec!["theme".to_owned()];
    let matches = palette_matches("", &recent);
    assert_eq!(matches.first().map(|command| command.name), Some("theme"));
    assert_eq!(
        matches.first().map(|command| command.category()),
        Some(CommandCategory::Session)
    );
    assert!(
        COMMANDS
            .iter()
            .all(|command| command.category() != CommandCategory::Other),
        "所有内置命令都必须归入明确分类"
    );
    assert_eq!(
        palette_matches("raw", &[])
            .first()
            .map(|command| command.name),
        Some("raw")
    );

    let mut state = fixture();
    typed(&mut state, "/theme");
    assert_eq!(
        state.settings.recent_commands.first().map(String::as_str),
        Some("theme")
    );
}

#[test]
fn file_completion_uses_frecency_as_weighted_boost() {
    let mut state = fixture();
    state.file_search.files = vec![
        WorkspaceFileMatch {
            path: "src/lib.rs".to_owned(),
            name: "lib.rs".to_owned(),
            score: 10,
        },
        WorkspaceFileMatch {
            path: "src/main.rs".to_owned(),
            name: "main.rs".to_owned(),
            score: 9,
        },
    ];
    let before = frecency::file_completion_items(&state, "src/");
    assert_eq!(
        before.first().map(|item| item.insert.as_str()),
        Some("@src/lib.rs")
    );
    for _ in 0..10 {
        assert!(frecency::record_accepted_file(&mut state, "@src/main.rs"));
    }
    let after = frecency::file_completion_items(&state, "src/");
    assert_eq!(
        after.first().map(|item| item.insert.as_str()),
        Some("@src/main.rs")
    );
}
