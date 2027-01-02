//! TUI 渲染快照测试：主界面、审批、提问与帮助浮层（TestBackend + insta）。

use oc_client::{ToolCallStatus, TranscriptItem};
use oc_protocol::{
    ApprovalRequest, ApprovalRisk, AskQuestionItem, AskQuestionOption, PendingQuestion,
    QuestionSelectionMode, Session,
};
use oc_tui::app::state::{ActiveSession, AppState, Overlay, QuestionForm};
use oc_tui::i18n::Locale;
use oc_tui::theme::ThemeMode;
use ratatui::Terminal;
use ratatui::backend::TestBackend;

const WIDTH: u16 = 100;
const HEIGHT: u16 = 28;

fn session() -> Session {
    Session {
        id: "session-1".to_owned(),
        project_id: "project-1".to_owned(),
        mode: "code".to_owned(),
        agent_profile: None,
        title: "实现 TUI 客户端".to_owned(),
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
    state.connection = oc_tui::app::state::ConnectionStatus::Connected;
    let mut active = ActiveSession::new(session());
    active.lease_epoch = Some(4);
    active.model = "gpt-5".to_owned();
    active.projection.session = Some(session());
    active.projection.transcript = vec![
        TranscriptItem::User {
            id: "m1".to_owned(),
            content: "请检查 src 目录并修复构建".to_owned(),
            attachments: Vec::new(),
        },
        TranscriptItem::Assistant {
            id: "m2".to_owned(),
            content: "我先查看文件列表，然后运行测试。".to_owned(),
        },
        TranscriptItem::Tool {
            call_id: "call-1".to_owned(),
            name: "read_file".to_owned(),
            arguments: "{\"path\":\"src/main.rs\"}".to_owned(),
            result: None,
            status: ToolCallStatus::Completed,
        },
    ];
    state.active = Some(active);
    state.sessions = vec![session()];
    state
}

fn render(state: &AppState) -> String {
    let backend = TestBackend::new(WIDTH, HEIGHT);
    let mut terminal = Terminal::new(backend).expect("终端");
    terminal
        .draw(|frame| oc_tui::ui::draw(frame, state))
        .expect("绘制");
    format!("{}", terminal.backend())
}

#[test]
fn main_chat_screen_snapshot() {
    let mut state = fixture();
    state.composer.set_text("继续实现 @src");
    insta::assert_snapshot!("main_chat", render(&state));
}

#[test]
fn approval_overlay_snapshot() {
    let mut state = fixture();
    state.overlay = Some(Overlay::Approval {
        approval: ApprovalRequest {
            id: "approval-1".to_owned(),
            tool_call_id: "call-1".to_owned(),
            risk: ApprovalRisk::Medium,
            summary: "写入 src/main.rs".to_owned(),
            expires_at_ms: None,
            decision: None,
        },
        explain: Some("策略要求对写操作进行确认".to_owned()),
        selected: 0,
    });
    insta::assert_snapshot!("approval_overlay", render(&state));
}

#[test]
fn question_overlay_snapshot() {
    let mut state = fixture();
    let question = PendingQuestion {
        id: "q-1".to_owned(),
        session_id: "session-1".to_owned(),
        questions: vec![AskQuestionItem {
            id: "item-1".to_owned(),
            title: "选择实现方案".to_owned(),
            description: "请在继续前确认方案".to_owned(),
            selection_mode: QuestionSelectionMode::Single,
            option_items: vec![
                AskQuestionOption {
                    id: "o1".to_owned(),
                    title: "方案 A".to_owned(),
                    content: "先做 C0 再做 T1".to_owned(),
                    recommended: true,
                },
                AskQuestionOption {
                    id: "o2".to_owned(),
                    title: "方案 B".to_owned(),
                    content: "直接实现 T1".to_owned(),
                    recommended: false,
                },
            ],
        }],
        expires_at_ms: None,
        created_at_ms: 1,
    };
    state.overlay = Some(Overlay::Question(QuestionForm::new(question)));
    insta::assert_snapshot!("question_overlay", render(&state));
}

#[test]
fn help_overlay_snapshot() {
    let mut state = fixture();
    state.overlay = Some(Overlay::Help);
    insta::assert_snapshot!("help_overlay", render(&state));
}
