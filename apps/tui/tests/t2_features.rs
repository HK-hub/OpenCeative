//! T2 功能测试：Inbox 队列、检查点、搜索/复制、面板、主题、规则与 vim/键位。

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use oc_client::TranscriptItem;
use oc_protocol::{CheckpointPreview, InboxItem, Session};
use oc_tui::app::effect::Effect;
use oc_tui::app::effect_extra::EffectExt;
use oc_tui::app::event::AppEvent;
use oc_tui::app::state::{ActiveSession, AppState, Overlay};
use oc_tui::app::update::update;
use oc_tui::theme::ThemeMode;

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
        ThemeMode::Dark,
        "tui-test".to_owned(),
    );
    let mut active = ActiveSession::new(session());
    active.lease_epoch = Some(3);
    active.projection.session = Some(session());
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

fn save_only(effects: &[Effect]) -> bool {
    effects
        .iter()
        .all(|e| matches!(e, Effect::Extra(EffectExt::SaveSettings(_))))
}
fn inbox_item(id: &str, seq: u64, content: &str) -> InboxItem {
    serde_json::from_value(serde_json::json!({
        "id": id,
        "session_id": SESSION_ID,
        "seq": seq,
        "delivery": "queue",
        "priority": "normal",
        "status": "pending",
        "position": seq as i64,
        "content": content,
        "attachments": [],
        "created_at_ms": seq,
        "updated_at_ms": seq
    }))
    .expect("inbox item json")
}

fn checkpoint_preview() -> CheckpointPreview {
    serde_json::from_value(serde_json::json!({
        "checkpoint": {
            "id": "cp-1",
            "session_id": SESSION_ID,
            "ordinal": 2,
            "kind": "manual",
            "workspace_status": "captured",
            "file_count": 1,
            "total_bytes": 10,
            "created_at_ms": 1
        },
        "messages_to_hide": 1,
        "workspace_available": true,
        "files": [],
        "todos_changed": false
    }))
    .expect("checkpoint preview json")
}

fn expect_ext(effects: &[Effect]) -> &EffectExt {
    match effects.first() {
        Some(Effect::Extra(ext)) => ext,
        other => panic!("期望扩展副作用，实际：{other:?}"),
    }
}

#[test]
fn inbox_panel_operations_emit_typed_effects() {
    let mut state = fixture();
    let effects = typed(&mut state, "/inbox");
    assert!(matches!(state.overlay, Some(Overlay::Inbox { .. })));
    assert!(matches!(expect_ext(&effects), EffectExt::LoadInbox(id) if id == SESSION_ID));

    update(
        &mut state,
        AppEvent::InboxLoaded {
            items: vec![
                inbox_item("item-1", 1, "第一条"),
                inbox_item("item-2", 2, "第二条"),
            ],
            paused: None,
        },
    );
    // Enter 立即发送。
    let effects = update(&mut state, key(KeyCode::Enter));
    assert!(matches!(
        expect_ext(&effects),
        EffectExt::InboxSendNow { item_id, lease_epoch: 3, .. } if item_id == "item-1"
    ));
    // s steer。
    let effects = update(&mut state, key(KeyCode::Char('s')));
    assert!(
        matches!(expect_ext(&effects), EffectExt::InboxSteer { item_id, .. } if item_id == "item-1")
    );
    // J 下移重排。
    let effects = update(&mut state, key(KeyCode::Char('J')));
    match expect_ext(&effects) {
        EffectExt::InboxReorder { item_ids, .. } => {
            assert_eq!(item_ids, &vec!["item-2".to_owned(), "item-1".to_owned()]);
        }
        other => panic!("期望重排，实际：{other:?}"),
    }
    assert!(matches!(
        state.overlay,
        Some(Overlay::Inbox { selected: 1 })
    ));
    // x 取消。
    let effects = update(&mut state, key(KeyCode::Char('x')));
    assert!(matches!(
        expect_ext(&effects),
        EffectExt::InboxCancel { item_id, .. } if item_id == "item-2"
    ));
    // r 恢复。
    let effects = update(&mut state, key(KeyCode::Char('r')));
    assert!(matches!(
        expect_ext(&effects),
        EffectExt::InboxResume { .. }
    ));
    // e 编辑后提交走 InboxEdit。
    update(&mut state, key(KeyCode::Up));
    update(&mut state, key(KeyCode::Char('e')));
    assert!(state.overlay.is_none());
    assert_eq!(state.inbox_edit.as_deref(), Some("item-1"));
    assert_eq!(state.composer.text, "第一条");
    let effects = typed(&mut state, "修改后的第一条");
    match expect_ext(&effects) {
        EffectExt::InboxEdit {
            item_id, content, ..
        } => {
            assert_eq!(item_id, "item-1");
            assert_eq!(content, "修改后的第一条");
        }
        other => panic!("期望 InboxEdit，实际：{other:?}"),
    }
    assert!(state.inbox_edit.is_none());
}

#[test]
fn rewind_previews_and_restores_checkpoints() {
    let mut state = fixture();
    let effects = typed(&mut state, "/rewind");
    assert!(matches!(
        state.overlay,
        Some(Overlay::Checkpoints { selected: 0 })
    ));
    assert!(matches!(expect_ext(&effects), EffectExt::LoadCheckpoints(id) if id == SESSION_ID));

    update(
        &mut state,
        AppEvent::CheckpointsLoaded(vec![checkpoint_preview().checkpoint]),
    );
    let effects = update(&mut state, key(KeyCode::Enter));
    assert!(
        matches!(expect_ext(&effects), EffectExt::PreviewCheckpoint { checkpoint_id, .. } if checkpoint_id == "cp-1")
    );

    update(
        &mut state,
        AppEvent::CheckpointPreviewed(Box::new(checkpoint_preview())),
    );
    assert!(matches!(
        state.overlay,
        Some(Overlay::CheckpointPreview { selected: 0, .. })
    ));
    // 下移到“仅对话”。
    update(&mut state, key(KeyCode::Down));
    let effects = update(&mut state, key(KeyCode::Enter));
    match expect_ext(&effects) {
        EffectExt::RestoreCheckpoint {
            restore_conversation,
            restore_workspace,
            restore_todos,
            ..
        } => {
            assert!(*restore_conversation);
            assert!(!*restore_workspace);
            assert!(!*restore_todos);
        }
        other => panic!("期望 RestoreCheckpoint，实际：{other:?}"),
    }
    // 全部恢复路径。
    update(&mut state, key(KeyCode::Esc));
    assert!(matches!(state.overlay, Some(Overlay::Checkpoints { .. })));
    update(
        &mut state,
        AppEvent::CheckpointPreviewed(Box::new(checkpoint_preview())),
    );
    let effects = update(&mut state, key(KeyCode::Enter));
    match expect_ext(&effects) {
        EffectExt::RestoreCheckpoint {
            restore_conversation,
            restore_workspace,
            restore_todos,
            ..
        } => {
            assert!(*restore_conversation && *restore_workspace && *restore_todos);
        }
        other => panic!("期望 RestoreCheckpoint，实际：{other:?}"),
    }
}

#[test]
fn checkpoint_restored_resyncs_and_reloads_panels() {
    let mut state = fixture();
    let result = serde_json::from_value(serde_json::json!({
        "checkpoint": checkpoint_preview().checkpoint,
        "restore_conversation": true,
        "restore_workspace": false,
        "restore_todos": false,
        "changed_files": 0,
        "deleted_files": 0,
        "skipped_files": 0
    }))
    .expect("restore result json");
    let effects = update(&mut state, AppEvent::CheckpointRestored(Box::new(result)));
    assert!(state.overlay.is_none());
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, Effect::ResyncSession(id) if id == SESSION_ID))
    );
    assert!(effects.iter().any(
        |effect| matches!(effect, Effect::Extra(EffectExt::LoadPanels(id)) if id == SESSION_ID)
    ));
}

#[test]
fn fork_and_resume_commands_route_to_rpc() {
    let mut state = fixture();
    let effects = typed(&mut state, "/fork 我的分支");
    match expect_ext(&effects) {
        EffectExt::ForkSession {
            title,
            lease_epoch: 3,
            ..
        } => {
            assert_eq!(title.as_deref(), Some("我的分支"));
        }
        other => panic!("期望 ForkSession，实际：{other:?}"),
    }
    // SessionForked 触发打开新会话。
    let mut forked = session();
    forked.id = "session-2".to_owned();
    let effects = update(&mut state, AppEvent::SessionForked(forked));
    assert!(effects.iter().any(|effect| matches!(effect, Effect::OpenSession { session_id, .. } if session_id == "session-2")));
    // /resume 打开会话选择器。
    let effects = typed(&mut state, "/resume");
    assert!(save_only(&effects));
    assert!(matches!(state.overlay, Some(Overlay::SessionPicker { .. })));
}

#[test]
fn search_and_copy_commands_work_on_transcript() {
    let mut state = fixture();
    if let Some(active) = state.active.as_mut() {
        active
            .projection
            .transcript
            .push(TranscriptItem::Assistant {
                id: "a-1".to_owned(),
                content: "alpha needle beta\n```rust\nlet x = 1;\n```".to_owned(),
            });
    }
    let effects = typed(&mut state, "/search needle");
    assert!(save_only(&effects));
    match state.overlay.as_ref() {
        Some(Overlay::Search {
            matches,
            selected: 0,
            ..
        }) => assert_eq!(matches.len(), 1),
        other => panic!("期望 Search 浮层，实际：{other:?}"),
    }
    update(&mut state, key(KeyCode::Enter));
    assert_eq!(state.transcript_jump, Some(0));
    assert!(state.overlay.is_none());
    // /copy 复制最近助手消息。
    let effects = typed(&mut state, "/copy");
    match expect_ext(&effects) {
        EffectExt::CopyText(text) => assert!(text.contains("needle")),
        other => panic!("期望 CopyText，实际：{other:?}"),
    }
    // /copy code 仅复制代码块。
    let effects = typed(&mut state, "/copy code");
    match expect_ext(&effects) {
        EffectExt::CopyText(text) => assert_eq!(text.trim(), "let x = 1;"),
        other => panic!("期望 CopyText，实际：{other:?}"),
    }
}

#[test]
fn panels_and_badges_commands_route_to_effects() {
    let mut state = fixture();
    let effects = typed(&mut state, "/tasks");
    assert!(matches!(state.overlay, Some(Overlay::Panel { .. })));
    assert!(matches!(expect_ext(&effects), EffectExt::LoadPanels(id) if id == SESSION_ID));
    update(
        &mut state,
        AppEvent::PanelsLoaded {
            todos: Vec::new(),
            tasks: vec![
                serde_json::from_value(serde_json::json!({
                    "id": "task-1",
                    "session_id": SESSION_ID,
                    "subject": "实现面板",
                    "description": "",
                    "status": "pending",
                    "owner": null,
                    "worktree": null,
                    "blocked_by": [],
                    "revision": 1,
                    "created_at_ms": 1,
                    "updated_at_ms": 1
                }))
                .expect("task json"),
            ],
            goal: None,
            crons: Vec::new(),
            background: Vec::new(),
        },
    );
    let effects = update(&mut state, key(KeyCode::Char('d')));
    assert!(
        matches!(expect_ext(&effects), EffectExt::TaskDelete { task_id, .. } if task_id == "task-1")
    );
    // /goal 设置目标。
    state.overlay = None;
    let effects = typed(&mut state, "/goal 完成 T2");
    match expect_ext(&effects) {
        EffectExt::GoalSet { objective, .. } => assert_eq!(objective, "完成 T2"),
        other => panic!("期望 GoalSet，实际：{other:?}"),
    }
    // /bg 面板 Enter 查看输出。
    state.overlay = None;
    let _ = typed(&mut state, "/bg");
    update(
        &mut state,
        AppEvent::PanelsLoaded {
            todos: Vec::new(),
            tasks: Vec::new(),
            goal: None,
            crons: Vec::new(),
            background: vec![
                serde_json::from_value(serde_json::json!({
                    "id": "bg-1",
                    "session_id": SESSION_ID,
                    "command": "sleep 1",
                    "status": "running",
                    "exit_code": null,
                    "started_at_ms": 1,
                    "finished_at_ms": null,
                    "total_bytes": 0,
                    "output_truncated": false
                }))
                .expect("bg json"),
            ],
        },
    );
    let effects = update(&mut state, key(KeyCode::Enter));
    match expect_ext(&effects) {
        EffectExt::BackgroundOutput { task_id, offset: 0 } => assert_eq!(task_id, "bg-1"),
        other => panic!("期望 BackgroundOutput，实际：{other:?}"),
    }
    update(
        &mut state,
        AppEvent::BackgroundOutputLoaded {
            task_id: "bg-1".to_owned(),
            content: "line-1\nline-2".to_owned(),
            next_offset: 14,
            lost_prefix: false,
        },
    );
    assert!(matches!(state.overlay, Some(Overlay::TextOutput { .. })));
    update(&mut state, key(KeyCode::Esc));
    assert!(state.overlay.is_none());
}

#[test]
fn theme_picker_applies_and_persists() {
    let mut state = fixture();
    let _ = typed(&mut state, "/theme");
    assert!(matches!(state.overlay, Some(Overlay::ThemePicker { .. })));
    // HighContrast 位于下标 2。
    update(&mut state, key(KeyCode::Down));
    update(&mut state, key(KeyCode::Down));
    let effects = update(&mut state, key(KeyCode::Enter));
    assert_eq!(state.theme, ThemeMode::HighContrast);
    assert_eq!(state.settings.theme, "high-contrast");
    assert!(
        matches!(expect_ext(&effects), EffectExt::SaveSettings(settings) if settings.theme == "high-contrast")
    );
}

#[test]
fn rules_page_deletes_rule_and_persists_config() {
    let mut state = fixture();
    let effects = typed(&mut state, "/rules");
    assert!(matches!(state.overlay, Some(Overlay::Rules { .. })));
    assert!(matches!(
        expect_ext(&effects),
        EffectExt::LoadPermissionRules { .. }
    ));
    update(
        &mut state,
        AppEvent::PermissionRulesLoaded(vec![
            serde_json::json!({"id": "r1", "effect": "deny", "subject": {"type": "tool", "tool": "run_command"}}),
            serde_json::json!({"id": "r2", "effect": "allow", "subject": {"type": "tool", "tool": "read_file"}}),
        ]),
    );
    let effects = update(&mut state, key(KeyCode::Char('d')));
    match expect_ext(&effects) {
        EffectExt::SavePermissionRules { rules, .. } => {
            let array = rules.as_array().expect("规则数组");
            assert_eq!(array.len(), 1);
            assert_eq!(array[0]["id"], "r2");
        }
        other => panic!("期望 SavePermissionRules，实际：{other:?}"),
    }
}

#[test]
fn vim_mode_edits_composer_in_normal_and_insert() {
    let mut state = fixture();
    state.settings.vim_mode = true;
    state.composer.set_text("abc");
    // Esc 进入普通模式并回退一格。
    update(&mut state, key(KeyCode::Esc));
    assert_eq!(state.vim.mode, oc_tui::app::vim::VimMode::Normal);
    assert_eq!(state.composer.cursor, 2);
    // x 删除当前字符（c）。
    update(&mut state, key(KeyCode::Char('x')));
    assert_eq!(state.composer.text, "ab");
    // dd 删除整行。
    update(&mut state, key(KeyCode::Char('d')));
    update(&mut state, key(KeyCode::Char('d')));
    assert_eq!(state.composer.text, "");
    // i 回到插入模式并可输入。
    update(&mut state, key(KeyCode::Char('i')));
    assert_eq!(state.vim.mode, oc_tui::app::vim::VimMode::Insert);
    update(&mut state, key(KeyCode::Char('z')));
    assert_eq!(state.composer.text, "z");
}
#[test]
fn keymap_override_rebinds_command_palette() {
    let mut state = fixture();
    state
        .settings
        .keymap
        .insert("palette".to_owned(), "ctrl+x".to_owned());
    state.rebuild_keymap();
    update(
        &mut state,
        AppEvent::Key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::CONTROL)),
    );
    assert!(matches!(
        state.overlay,
        Some(Overlay::CommandPalette { .. })
    ));
}
