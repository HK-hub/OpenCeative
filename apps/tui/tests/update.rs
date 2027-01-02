//! TUI reducer 测试：提交/排队、slash 命令、补全、审批、提问、desync 与控制权接管。

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use oc_client::{ActiveTurn, ClientEvent};
use oc_protocol::{
    ApprovalDecision, ApprovalRequest, ApprovalRisk, AskQuestionItem, AskQuestionOption, Event,
    EventKind, PendingQuestion, QuestionSelectionMode, Session, SessionController, TransientEvent,
    TransientEventNotification, config_keys,
};
use oc_tui::app::event::{AppEvent, Effect};
use oc_tui::app::state::{ActiveSession, AppState, Overlay, QuestionFocus, QuestionForm};
use oc_tui::app::update::update;

const SESSION_ID: &str = "session-1";

fn session() -> Session {
    Session {
        id: SESSION_ID.to_owned(),
        project_id: "project-1".to_owned(),
        mode: "code".to_owned(),
        agent_profile: None,
        title: "测试会话".to_owned(),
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
    let mut state = AppState::new(
        oc_tui::i18n::Locale::ZhCn,
        oc_tui::theme::ThemeMode::Dark,
        "tui-test".to_owned(),
    );
    let mut active = ActiveSession::new(session());
    active.lease_epoch = Some(3);
    active.projection.session = Some(session());
    active.permission_mode = "default".to_owned();
    state.active = Some(active);
    state.sessions = vec![session()];
    state
}

fn key(code: KeyCode) -> AppEvent {
    AppEvent::Key(KeyEvent::new(code, KeyModifiers::NONE))
}

fn assistant_message(seq: u64, content: &str) -> ClientEvent {
    ClientEvent::Persistent(Event {
        seq,
        session_id: SESSION_ID.to_owned(),
        kind: EventKind::AssistantMessage,
        payload: serde_json::json!({
            "run_id": "run-1",
            "turn_id": "turn-1",
            "content": content
        }),
        created_at_ms: seq,
    })
}

#[test]
fn enter_submits_when_idle_and_queues_when_busy() {
    let mut state = fixture();
    state.composer.set_text("你好");
    let effects = update(&mut state, key(KeyCode::Enter));
    assert!(matches!(
        effects.as_slice(),
        [Effect::SubmitTurn { session_id, lease_epoch: 3, prompt, .. }]
            if session_id == SESSION_ID && prompt == "你好"
    ));
    assert!(state.notice.is_none());

    if let Some(active) = state.active.as_mut() {
        active.projection.active_turn = Some(ActiveTurn {
            run_id: "run-1".to_owned(),
            turn_id: "turn-1".to_owned(),
        });
    }
    state.composer.set_text("排队消息");
    let effects = update(&mut state, key(KeyCode::Enter));
    assert!(matches!(
        effects.as_slice(),
        [Effect::EnqueueInbox { prompt, .. }] if prompt == "排队消息"
    ));
}

#[test]
fn slash_help_and_permissions_cycle() {
    let mut state = fixture();
    state.composer.set_text("/help");
    update(&mut state, key(KeyCode::Enter));
    assert!(matches!(state.overlay, Some(Overlay::Help)));
    state.overlay = None;

    state.composer.set_text("/permissions");
    let effects = update(&mut state, key(KeyCode::Enter));
    let Effect::SetSessionConfig {
        key: config_key,
        value,
        ..
    } = &effects[0]
    else {
        panic!("应写入权限模式配置：{effects:?}");
    };
    assert_eq!(config_key, config_keys::PERMISSION_MODE);
    assert_eq!(value, &serde_json::json!("accept_edits"));
    assert_eq!(
        state.active.as_ref().expect("会话").permission_mode,
        "accept_edits"
    );
    state.composer.set_text("/permissions");
    let effects = update(&mut state, key(KeyCode::Enter));
    let Effect::SetSessionConfig { value, .. } = &effects[0] else {
        panic!("应写入权限模式配置");
    };
    assert_eq!(value, &serde_json::json!("plan"));
}

#[test]
fn command_completion_accepts_with_tab() {
    let mut state = fixture();
    state.composer.set_text("/he");
    update(&mut state, key(KeyCode::Char('l')));
    state.composer.set_text("/he");
    state.composer.cursor = 3;
    oc_tui::app::keys::refresh_completion(&mut state);
    let completion = state.composer.completion.as_ref().expect("补全");
    assert!(completion.items.iter().any(|item| item.label == "/help"));
    update(&mut state, key(KeyCode::Tab));
    assert_eq!(state.composer.text, "/help");
}

#[test]
fn stream_reset_clears_draft_and_desync_requests_resync() {
    let mut state = fixture();
    let delta = ClientEvent::Delta(TransientEventNotification {
        session_id: SESSION_ID.to_owned(),
        run_id: "run-1".to_owned(),
        turn_id: "turn-1".to_owned(),
        seq: 1,
        event: TransientEvent::ModelTextDelta {
            delta: "草稿".to_owned(),
        },
    });
    update(&mut state, AppEvent::ClientEvent(delta));
    assert_eq!(
        state
            .active
            .as_ref()
            .expect("会话")
            .projection
            .streaming
            .text,
        "草稿"
    );
    let reset = ClientEvent::Delta(TransientEventNotification {
        session_id: SESSION_ID.to_owned(),
        run_id: "run-1".to_owned(),
        turn_id: "turn-1".to_owned(),
        seq: 2,
        event: TransientEvent::StreamReset {
            reason: "request_finish_retry".to_owned(),
        },
    });
    update(&mut state, AppEvent::ClientEvent(reset));
    assert!(
        state
            .active
            .as_ref()
            .expect("会话")
            .projection
            .streaming
            .is_empty()
    );
    let effects = update(
        &mut state,
        AppEvent::ClientEvent(ClientEvent::Desync {
            session_id: SESSION_ID.to_owned(),
            after_seq: 1,
        }),
    );
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, Effect::ResyncSession(id) if id == SESSION_ID))
    );
}

#[test]
fn approval_event_refresh_opens_overlay_and_responds() {
    let mut state = fixture();
    let effects = update(
        &mut state,
        AppEvent::ClientEvent(ClientEvent::Persistent(Event {
            seq: 1,
            session_id: SESSION_ID.to_owned(),
            kind: EventKind::ApprovalRequested,
            payload: serde_json::json!({}),
            created_at_ms: 1,
        })),
    );
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, Effect::RefreshApprovals(_)))
    );
    let approval = ApprovalRequest {
        id: "approval-1".to_owned(),
        tool_call_id: "call-1".to_owned(),
        risk: ApprovalRisk::Medium,
        summary: "写入文件".to_owned(),
        expires_at_ms: None,
        decision: None,
    };
    update(&mut state, AppEvent::ApprovalsLoaded(vec![approval]));
    assert!(matches!(state.overlay, Some(Overlay::Approval { .. })));
    let effects = update(&mut state, key(KeyCode::Char('1')));
    assert!(matches!(
        effects.as_slice(),
        [Effect::RespondApproval { approval_id, decision: ApprovalDecision::Allow, .. }]
            if approval_id == "approval-1"
    ));
}

fn sample_question() -> PendingQuestion {
    PendingQuestion {
        id: "q-1".to_owned(),
        session_id: SESSION_ID.to_owned(),
        questions: vec![AskQuestionItem {
            id: "item-1".to_owned(),
            title: "选择方案".to_owned(),
            description: String::new(),
            selection_mode: QuestionSelectionMode::Single,
            option_items: vec![
                AskQuestionOption {
                    id: "o1".to_owned(),
                    title: "方案 A".to_owned(),
                    content: String::new(),
                    recommended: true,
                },
                AskQuestionOption {
                    id: "o2".to_owned(),
                    title: "方案 B".to_owned(),
                    content: String::new(),
                    recommended: false,
                },
            ],
        }],
        expires_at_ms: None,
        created_at_ms: 1,
    }
}

#[test]
fn question_form_selects_option_and_submits_with_supplement() {
    let mut state = fixture();
    state.overlay = Some(Overlay::Question(QuestionForm::new(sample_question())));
    update(&mut state, key(KeyCode::Down));
    update(&mut state, key(KeyCode::Enter));
    let Some(Overlay::Question(form)) = state.overlay.as_ref() else {
        panic!("应停留在提问表单的补充阶段");
    };
    assert_eq!(form.focus, QuestionFocus::Supplement);
    update(&mut state, AppEvent::Paste("补充".to_owned()));
    let effects = update(&mut state, key(KeyCode::Enter));
    let Effect::RespondQuestion {
        answers,
        supplement,
        ..
    } = &effects[0]
    else {
        panic!("应提交问题回答");
    };
    assert_eq!(answers[0].selected_option_ids, vec!["o2".to_owned()]);
    assert_eq!(supplement.as_deref(), Some("补充"));
    assert!(state.overlay.is_none());
}

#[test]
fn controller_conflict_can_take_over() {
    let mut state = fixture();
    let controller = SessionController {
        client_id: "other".to_owned(),
        lease_epoch: 7,
    };
    update(
        &mut state,
        AppEvent::ControllerChecked {
            session_id: SESSION_ID.to_owned(),
            result: Ok(oc_client::ControllerStatus::Conflict {
                controller: controller.clone(),
            }),
        },
    );
    assert!(matches!(state.overlay, Some(Overlay::Conflict { .. })));
    let effects = update(&mut state, key(KeyCode::Enter));
    assert!(matches!(
        effects.as_slice(),
        [Effect::TakeoverController { session_id, controller: current }]
            if session_id == SESSION_ID && current.lease_epoch == 7
    ));
}

#[test]
fn assistant_event_updates_transcript_and_streaming_reset_on_duplicate() {
    let mut state = fixture();
    update(
        &mut state,
        AppEvent::ClientEvent(assistant_message(1, "答复")),
    );
    let projection = &state.active.as_ref().expect("会话").projection;
    assert_eq!(projection.transcript.len(), 1);
    // 重复序号事件应被忽略。
    update(
        &mut state,
        AppEvent::ClientEvent(assistant_message(1, "重复")),
    );
    assert_eq!(
        state
            .active
            .as_ref()
            .expect("会话")
            .projection
            .transcript
            .len(),
        1
    );
}

#[test]
fn model_picker_applies_session_config() {
    let mut state = fixture();
    let models = vec![oc_protocol::ModelDescriptorDto {
        id: "gpt-5".to_owned(),
        aliases: Vec::new(),
        provider: "openai_responses".to_owned(),
        capabilities: oc_protocol::ModelCapabilitiesDto {
            context_window: 128_000,
            max_output_tokens: 16_000,
            supports_tools: true,
            supports_streaming: true,
            supports_reasoning: true,
            supports_vision: true,
            supports_json_schema: true,
            supports_prompt_cache: true,
        },
        input_cost_per_million: 1.0,
        output_cost_per_million: 2.0,
        cache_read_cost_per_million: 0.5,
        cache_write_cost_per_million: 0.0,
    }];
    update(&mut state, AppEvent::ModelsLoaded(models));
    state.composer.set_text("/model");
    update(&mut state, key(KeyCode::Enter));
    assert!(matches!(state.overlay, Some(Overlay::ModelPicker { .. })));
    let effects = update(&mut state, key(KeyCode::Enter));
    assert!(matches!(
        effects.as_slice(),
        [Effect::SetSessionConfig { key, value, .. }]
            if key == config_keys::HARNESS_DEFAULT_MODEL
                && value == &serde_json::json!("gpt-5")
    ));
}
