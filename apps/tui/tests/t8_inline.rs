//! T8.5 内联 scrollback：稳定前缀提交、运行中工具阻塞与视口高度测试。

use oc_client::{ToolCallStatus, TranscriptItem};
use oc_protocol::Session;
use oc_tui::app::inline::{flush_inline_history, viewport_height};
use oc_tui::app::state::{ActiveSession, AppState, ConnectionStatus};
use oc_tui::i18n::Locale;
use oc_tui::theme::ThemeMode;
use ratatui::backend::TestBackend;
use ratatui::{Terminal, TerminalOptions, Viewport};

const SESSION_ID: &str = "session-inline";

fn session() -> Session {
    Session {
        id: SESSION_ID.to_owned(),
        project_id: "project-1".to_owned(),
        mode: "code".to_owned(),
        agent_profile: None,
        title: "内联测试".to_owned(),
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
    state.inline_mode = true;
    let mut active = ActiveSession::new(session());
    active.projection.session = Some(session());
    active.projection.transcript.push(TranscriptItem::User {
        id: "m1".to_owned(),
        content: "你好".to_owned(),
        attachments: Vec::new(),
    });
    active
        .projection
        .transcript
        .push(TranscriptItem::Assistant {
            id: "m2".to_owned(),
            content: "已完成".to_owned(),
        });
    active.projection.transcript.push(TranscriptItem::Tool {
        call_id: "call-1".to_owned(),
        name: "run_command".to_owned(),
        arguments: "{}".to_owned(),
        result: None,
        status: ToolCallStatus::Running,
    });
    state.active = Some(active);
    state.sessions = vec![session()];
    state
}

#[test]
fn flush_commits_stable_prefix_and_stops_at_running_tool() {
    let mut state = fixture();
    let backend = TestBackend::new(80, 24);
    let mut terminal = Terminal::with_options(
        backend,
        TerminalOptions {
            viewport: Viewport::Inline(12),
        },
    )
    .expect("内联终端");
    flush_inline_history(&mut terminal, &mut state, 80).expect("提交历史");
    assert_eq!(state.inline_committed_items, 2);

    state.active.as_mut().expect("会话").projection.transcript[2] = TranscriptItem::Tool {
        call_id: "call-1".to_owned(),
        name: "run_command".to_owned(),
        arguments: "{}".to_owned(),
        result: Some("ok".to_owned()),
        status: ToolCallStatus::Completed,
    };
    flush_inline_history(&mut terminal, &mut state, 80).expect("提交完成工具");
    assert_eq!(state.inline_committed_items, 3);
}

#[test]
fn clear_transcript_advances_cursor_without_replaying_and_height_is_bounded() {
    let mut state = fixture();
    state.clear_transcript = true;
    let backend = TestBackend::new(80, 24);
    let mut terminal = Terminal::with_options(
        backend,
        TerminalOptions {
            viewport: Viewport::Inline(12),
        },
    )
    .expect("内联终端");
    flush_inline_history(&mut terminal, &mut state, 80).expect("清空视图");
    assert_eq!(state.inline_committed_items, 3);
    assert_eq!(viewport_height(40), 24);
    assert_eq!(viewport_height(8), 8);
    assert_eq!(viewport_height(0), 1);
}
