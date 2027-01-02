//! T7.2 Diff 2.0：staged/unstaged/untracked 分面、文件跳转与渲染测试。

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use oc_protocol::{
    Session, WorkspaceGitDiffResult, WorkspaceRepositoryDiff, WorkspaceRepositoryDiffSkip,
};
use oc_tui::app::effect::Effect;
use oc_tui::app::effect_extra::EffectExt;
use oc_tui::app::event::AppEvent;
use oc_tui::app::modal::{DiffTab, DiffView};
use oc_tui::app::state::{ActiveSession, AppState, ConnectionStatus, Overlay};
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
        title: "T7 Diff 会话".to_owned(),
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

fn sample_diff() -> WorkspaceGitDiffResult {
    WorkspaceGitDiffResult {
        repositories: vec![
            WorkspaceRepositoryDiff {
                root: "/workspace".to_owned(),
                staged: "diff --git a/staged.txt b/staged.txt\n+staged\n".to_owned(),
                unstaged: "diff --git a/a.txt b/a.txt\n+line\n".to_owned(),
                untracked: vec!["new.txt".to_owned()],
                truncated: false,
            },
            WorkspaceRepositoryDiff {
                root: "/extra-repo".to_owned(),
                staged: String::new(),
                unstaged: "diff --git a/extra.txt b/extra.txt\n+extra\n".to_owned(),
                untracked: Vec::new(),
                truncated: false,
            },
        ],
        skipped: vec![WorkspaceRepositoryDiffSkip {
            path: "/docs".to_owned(),
            reason: "not_git_repository".to_owned(),
        }],
    }
}

#[test]
fn diff_command_loads_staged_unstaged_and_untracked_views() {
    let mut state = fixture();
    state.composer.set_text("/diff src/main.rs");
    let effects = update(&mut state, key(KeyCode::Enter));
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Extra(EffectExt::LoadGitDiff { session_id, path: Some(path) })
            if session_id == SESSION_ID && path == "src/main.rs"
    )));

    update(&mut state, AppEvent::GitDiffLoaded(sample_diff()));
    assert!(matches!(state.overlay, Some(Overlay::Diff(_))));
    let rendered = render_text(&state);
    let compact = rendered.replace(' ', "");
    assert!(compact.contains("已暂存"), "渲染内容：{rendered}");
    assert!(compact.contains("未暂存"), "渲染内容：{rendered}");
    assert!(compact.contains("未跟踪"), "渲染内容：{rendered}");
    assert!(compact.contains("workspace"), "渲染内容：{rendered}");
    assert!(compact.contains("extra-repo"), "渲染内容：{rendered}");

    update(&mut state, key(KeyCode::Char('1')));
    let Some(Overlay::Diff(view)) = state.overlay.as_ref() else {
        panic!("应保持差异视图");
    };
    assert_eq!(view.tab, DiffTab::Staged);
    assert!(view.active_diff().contains("staged.txt"));

    update(&mut state, key(KeyCode::Tab));
    update(&mut state, key(KeyCode::Tab));
    let Some(Overlay::Diff(view)) = state.overlay.as_ref() else {
        panic!("应保持差异视图");
    };
    assert_eq!(view.tab, DiffTab::Untracked);

    update(&mut state, key(KeyCode::Char('2')));
    update(&mut state, key(KeyCode::Char('n')));
    let Some(Overlay::Diff(view)) = state.overlay.as_ref() else {
        panic!("应保持差异视图");
    };
    assert_eq!(view.scroll, DiffView::CONTENT_START_LINE);
    update(&mut state, key(KeyCode::Char(']')));
    let Some(Overlay::Diff(view)) = state.overlay.as_ref() else {
        panic!("应保持差异视图");
    };
    assert_eq!(view.repo_index, 1);
    assert!(view.active_diff().contains("extra.txt"));
    update(&mut state, key(KeyCode::Esc));
    assert!(state.overlay.is_none());
}
