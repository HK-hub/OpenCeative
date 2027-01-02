//! T5 对标命令测试：`/diff`、`/doctor`、`/usage`、`/cost`、`/context`、`/plan`、
//! `/init`、`/review` 的状态迁移、副作用与渲染冒烟。

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use oc_client::ActiveTurn;
use oc_client::TranscriptItem;
use oc_protocol::{
    HealthResult, ModelCapabilitiesDto, ModelCostSummaryDto, ModelDescriptorDto, RuntimeCostResult,
    RuntimeStatus, Session, SessionSummary, WorkspaceGitDiffResult,
};
use oc_tui::app::editor::split_command;
use oc_tui::app::effect::Effect;
use oc_tui::app::effect_extra::EffectExt;
use oc_tui::app::event::AppEvent;
use oc_tui::app::modal::HookEntry;
use oc_tui::app::state::{ActiveSession, AppState, ConnectionStatus, ContextView, Overlay};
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
        title: "T5 会话".to_owned(),
        cwd: "/workspace".to_owned(),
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
    active.model = "gpt-5".to_owned();
    active.projection.session = Some(session());
    active.models = vec![model()];
    state.active = Some(active);
    state.sessions = vec![session()];
    state
}

fn model() -> ModelDescriptorDto {
    ModelDescriptorDto {
        id: "gpt-5".to_owned(),
        aliases: Vec::new(),
        provider: "openai".to_owned(),
        capabilities: ModelCapabilitiesDto {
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
        cache_read_cost_per_million: 0.1,
        cache_write_cost_per_million: 0.2,
    }
}

fn key(code: KeyCode) -> AppEvent {
    AppEvent::Key(KeyEvent::new(code, KeyModifiers::NONE))
}

fn typed(state: &mut AppState, text: &str) -> Vec<Effect> {
    state.composer.set_text(text);
    update(state, key(KeyCode::Enter))
}

fn render(state: &AppState) {
    let backend = TestBackend::new(100, 30);
    let mut terminal = Terminal::new(backend).expect("终端");
    terminal
        .draw(|frame| oc_tui::ui::draw(frame, state))
        .expect("绘制");
}

fn render_text(state: &AppState, width: u16, height: u16) -> String {
    let backend = TestBackend::new(width, height);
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
        .collect::<String>()
}

#[test]
fn diff_command_loads_workspace_diff_and_view_scrolls() {
    let mut state = fixture();
    let effects = typed(&mut state, "/diff src/main.rs");
    assert!(matches!(
        effects.as_slice(),
        [Effect::Extra(EffectExt::LoadGitDiff { session_id, path: Some(path) })]
            if session_id == SESSION_ID && path == "src/main.rs"
    ));

    update(
        &mut state,
        AppEvent::GitDiffLoaded(WorkspaceGitDiffResult {
            root: "/workspace".to_owned(),
            diff: "diff --git a/a.txt b/a.txt\n+line\n".to_owned(),
            untracked: vec!["new.txt".to_owned()],
            truncated: false,
        }),
    );
    assert!(matches!(state.overlay, Some(Overlay::Diff(_))));
    render(&state);

    update(&mut state, key(KeyCode::PageDown));
    let Some(Overlay::Diff(view)) = state.overlay.as_ref() else {
        panic!("应保持差异视图");
    };
    assert!(view.scroll > 0);
    update(&mut state, key(KeyCode::Home));
    let Some(Overlay::Diff(view)) = state.overlay.as_ref() else {
        panic!("应保持差异视图");
    };
    assert_eq!(view.scroll, 0);
    update(&mut state, key(KeyCode::Esc));
    assert!(state.overlay.is_none());
}

#[test]
fn doctor_command_loads_health_and_renders() {
    let mut state = fixture();
    let effects = typed(&mut state, "/doctor");
    assert!(matches!(
        effects.as_slice(),
        [Effect::Extra(EffectExt::LoadHealth)]
    ));
    update(
        &mut state,
        AppEvent::HealthLoaded(HealthResult {
            status: RuntimeStatus::Ready,
            database_ready: true,
            session_count: 2,
            sandboxed: false,
            execution_environment: "native".to_owned(),
        }),
    );
    assert!(matches!(state.overlay, Some(Overlay::Health(_))));
    render(&state);
    update(&mut state, key(KeyCode::Esc));
    assert!(state.overlay.is_none());
}

#[test]
fn usage_and_cost_commands_load_session_or_global_cost() {
    let mut state = fixture();
    let effects = typed(&mut state, "/usage");
    assert!(matches!(
        effects.as_slice(),
        [Effect::Extra(EffectExt::LoadUsage { session_id: Some(id) })] if id == SESSION_ID
    ));
    update(
        &mut state,
        AppEvent::UsageLoaded(RuntimeCostResult {
            requests: 4,
            input_tokens: 1_000,
            output_tokens: 200,
            cache_read_tokens: 10,
            cache_write_tokens: 5,
            total_cost_micros: 1_500_000,
            catalog_priced_requests: 4,
            unknown_pricing_requests: 0,
            by_model: vec![ModelCostSummaryDto {
                model: "gpt-5".to_owned(),
                requests: 4,
                input_tokens: 1_000,
                output_tokens: 200,
                cache_read_tokens: 10,
                cache_write_tokens: 5,
                total_cost_micros: 1_500_000,
            }],
        }),
    );
    assert!(matches!(state.overlay, Some(Overlay::Usage(_))));
    render(&state);

    state.overlay = None;
    state.active = None;
    let effects = typed(&mut state, "/cost");
    assert!(matches!(
        effects.as_slice(),
        [Effect::Extra(EffectExt::LoadUsage { session_id: None })]
    ));
}

#[test]
fn context_command_requires_session_and_renders_summary() {
    let mut state = fixture();
    let effects = typed(&mut state, "/context");
    assert!(matches!(
        effects.as_slice(),
        [Effect::Extra(EffectExt::LoadContext { session_id })] if session_id == SESSION_ID
    ));
    update(
        &mut state,
        AppEvent::ContextLoaded(ContextView {
            summary: summary(),
            configured_window: Some(64_000),
        }),
    );
    assert!(matches!(state.overlay, Some(Overlay::Context(_))));
    render(&state);
    update(&mut state, key(KeyCode::Esc));
    assert!(state.overlay.is_none());

    state.active = None;
    let effects = typed(&mut state, "/context");
    assert!(effects.is_empty());
    assert!(state.notice.is_some());
}

#[test]
fn context_usage_uses_real_tokens_in_status_bar_and_context_overlay() {
    let mut state = fixture();
    update(
        &mut state,
        AppEvent::SessionLoaded {
            session: session(),
            messages: Vec::new(),
            approvals: Vec::new(),
            questions: Vec::new(),
            last_seq: 0,
            summary: Some(Box::new(summary())),
        },
    );
    let active = state.active.as_ref().expect("活动会话");
    assert_eq!(active.projection.usage.last_context_tokens, 12_000);
    assert_eq!(active.projection.usage.last_model.as_deref(), Some("gpt-5"));
    let screen = render_text(&state, 140, 30);
    assert!(screen.contains("12000/128000 (9%)"), "{screen}");

    update(
        &mut state,
        AppEvent::ContextLoaded(ContextView {
            summary: summary(),
            configured_window: Some(64_000),
        }),
    );
    let overlay = render_text(&state, 120, 30);
    assert!(overlay.contains("12000 / 64000 (18%)"), "{overlay}");
    assert!(
        overlay.contains("30000 / 5000 / 2000 / 500"),
        "应展示累计输入/输出/缓存读写 token：{overlay}"
    );
}

fn summary() -> SessionSummary {
    SessionSummary {
        session_id: SESSION_ID.to_owned(),
        title: "T5 会话".to_owned(),
        cwd: "/workspace".to_owned(),
        parent_session_id: None,
        controller_client_id: None,
        controller_lease_epoch: 3,
        last_event_seq: 42,
        turns_started: 3,
        turns_completed: 2,
        turns_failed: 1,
        turns_cancelled: 0,
        assistant_messages: 5,
        tool_calls_started: 4,
        tool_calls_completed: 4,
        tool_calls_failed: 0,
        approvals_requested: 1,
        approvals_resolved: 1,
        compactions: 1,
        recovery_attempts: 0,
        subagents_started: 1,
        subagents_completed: 1,
        created_at_ms: 1,
        updated_at_ms: 2,
        last_context_tokens: 12_000,
        input_tokens_total: 30_000,
        output_tokens_total: 5_000,
        cache_read_tokens_total: 2_000,
        cache_write_tokens_total: 500,
        last_model: Some("gpt-5".to_owned()),
    }
}

#[test]
fn plan_command_switches_permission_mode_and_restores_default() {
    let mut state = fixture();
    let effects = typed(&mut state, "/plan");
    assert!(matches!(
        effects.as_slice(),
        [Effect::SetSessionConfig { session_id, key, value }]
            if session_id == SESSION_ID && key == "permission.mode" && value == "plan"
    ));
    assert_eq!(
        state
            .active
            .as_ref()
            .map(|active| active.permission_mode.as_str()),
        Some("plan")
    );

    let effects = typed(&mut state, "/plan off");
    assert!(matches!(
        effects.as_slice(),
        [Effect::SetSessionConfig { value, .. }] if value == "default"
    ));
    assert_eq!(
        state
            .active
            .as_ref()
            .map(|active| active.permission_mode.as_str()),
        Some("default")
    );
}

#[test]
fn init_and_review_submit_agent_prompts_and_queue_when_busy() {
    let mut state = fixture();
    let effects = typed(&mut state, "/init");
    assert!(matches!(
        effects.as_slice(),
        [Effect::SubmitTurn { prompt, .. }] if prompt.contains("AGENTS.md")
    ));

    let effects = typed(&mut state, "/review focus on src/main.rs");
    assert!(matches!(
        effects.as_slice(),
        [Effect::SubmitTurn { prompt, .. }]
            if prompt.contains("git diff") && prompt.contains("src/main.rs")
    ));

    if let Some(active) = state.active.as_mut() {
        active.projection.active_turn = Some(ActiveTurn {
            run_id: "run-1".to_owned(),
            turn_id: "turn-1".to_owned(),
        });
    }
    let effects = typed(&mut state, "/review");
    assert!(matches!(effects.as_slice(), [Effect::EnqueueInbox { .. }]));
}

#[test]
fn init_rejects_read_only_session() {
    let mut state = fixture();
    if let Some(active) = state.active.as_mut() {
        active.lease_epoch = None;
    }
    let effects = typed(&mut state, "/init");
    assert!(effects.is_empty());
    assert!(state.notice.is_some());
}

#[test]
fn hooks_command_loads_hook_entries_and_closes_with_esc() {
    let mut state = fixture();
    let effects = typed(&mut state, "/hooks");
    assert!(matches!(
        effects.as_slice(),
        [Effect::Extra(EffectExt::LoadHooks { session_id: Some(id) })] if id == SESSION_ID
    ));
    update(
        &mut state,
        AppEvent::HooksLoaded(vec![HookEntry {
            key: "hooks.enabled".to_owned(),
            value: "true".to_owned(),
            description: "Hook 总开关".to_owned(),
        }]),
    );
    assert!(matches!(state.overlay, Some(Overlay::Hooks(_))));
    render(&state);
    update(&mut state, key(KeyCode::Enter));
    assert!(matches!(state.overlay, Some(Overlay::Prompt(_))));
    let effects = update(&mut state, key(KeyCode::Enter));
    assert!(matches!(
        effects.as_slice(),
        [Effect::Extra(EffectExt::SaveUserConfig { key, .. })] if key == "hooks.enabled"
    ));
    let effects = update(
        &mut state,
        AppEvent::ConfigApplied {
            key: "hooks.enabled".to_owned(),
            value: serde_json::json!(false),
        },
    );
    assert!(matches!(
        effects.as_slice(),
        [Effect::Extra(EffectExt::LoadHooks { .. })]
    ));

    state.overlay = Some(Overlay::Hooks(oc_tui::app::modal::HooksView::new(vec![
        HookEntry {
            key: "hooks.enabled".to_owned(),
            value: "true".to_owned(),
            description: "Hook 总开关".to_owned(),
        },
    ])));
    update(&mut state, key(KeyCode::Esc));
    assert!(state.overlay.is_none());
}

#[test]
fn timeline_command_navigates_and_jumps_to_selected_item() {
    let mut state = fixture();
    let effects = typed(&mut state, "/timeline");
    assert!(effects.is_empty());
    assert!(state.notice.is_some(), "空转录应给出提示");

    if let Some(active) = state.active.as_mut() {
        active.projection.transcript = vec![
            TranscriptItem::User {
                id: "m1".to_owned(),
                content: "第一条".to_owned(),
                attachments: Vec::new(),
            },
            TranscriptItem::Assistant {
                id: "m2".to_owned(),
                content: "答复".to_owned(),
            },
        ];
    }
    let effects = typed(&mut state, "/timeline");
    assert!(effects.is_empty());
    assert!(matches!(
        state.overlay,
        Some(Overlay::Timeline { selected: 0 })
    ));
    render(&state);
    update(&mut state, key(KeyCode::Down));
    assert!(matches!(
        state.overlay,
        Some(Overlay::Timeline { selected: 1 })
    ));
    update(&mut state, key(KeyCode::Enter));
    assert!(state.overlay.is_none());
    assert_eq!(state.transcript_jump, Some(1));
}

#[test]
fn command_aliases_resolve_to_canonical_commands() {
    let mut state = fixture();
    typed(&mut state, "/models");
    assert!(matches!(state.overlay, Some(Overlay::ModelPicker { .. })));
    state.overlay = None;

    let effects = typed(&mut state, "/stats");
    assert!(matches!(
        effects.as_slice(),
        [Effect::Extra(EffectExt::LoadUsage { .. })]
    ));

    typed(&mut state, "/exit");
    assert!(state.should_quit);
}

#[test]
fn editor_command_emits_editor_effect_and_splits_quoted_argv() {
    let mut state = fixture();
    let effects = typed(&mut state, "/editor");
    assert!(matches!(
        effects.as_slice(),
        [Effect::Extra(EffectExt::OpenEditor { initial })] if initial.is_empty()
    ));
    state.composer.set_text("草稿内容");
    let effects = update(
        &mut state,
        AppEvent::Key(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::ALT)),
    );
    assert!(matches!(
        effects.as_slice(),
        [Effect::Extra(EffectExt::OpenEditor { initial })] if initial == "草稿内容"
    ));
    assert_eq!(
        split_command("code --wait \"my note.md\" 'x y'"),
        vec!["code", "--wait", "my note.md", "x y"]
    );
    assert!(split_command("   ").is_empty());
}
