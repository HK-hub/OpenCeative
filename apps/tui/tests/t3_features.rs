//! T3 功能测试：终端面板、设置页、OSC 能力、线性模式、附件与 Markdown/diff。

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use oc_client::{ActiveTurn, TranscriptItem};
use oc_protocol::{Session, TerminalSessionDto};
use oc_tui::app::effect::Effect;
use oc_tui::app::effect_extra::EffectExt;
use oc_tui::app::event::AppEvent;
use oc_tui::app::osc::{NotifySupport, notify, osc52_copy, set_title};
use oc_tui::app::state::{ActiveSession, AppState, Overlay, SettingsTab};
use oc_tui::app::update::update;
use oc_tui::theme::{Palette, ThemeMode};

const SESSION_ID: &str = "session-1";

fn session() -> Session {
    Session {
        id: SESSION_ID.to_owned(),
        project_id: "project-1".to_owned(),
        mode: "code".to_owned(),
        agent_profile: None,
        title: "终端会话".to_owned(),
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

fn terminal_dto(id: &str) -> TerminalSessionDto {
    serde_json::from_value(serde_json::json!({
        "id": id,
        "session_id": SESSION_ID,
        "name": "bash",
        "program": "bash",
        "args": [],
        "cwd": "/workspace",
        "cols": 80,
        "rows": 24,
        "status": "running",
        "exit_code": null,
        "created_at_ms": 1,
        "updated_at_ms": 1,
        "total_bytes": 0,
        "truncated": false
    }))
    .expect("terminal dto json")
}

fn expect_ext(effects: &[Effect]) -> &EffectExt {
    match effects.first() {
        Some(Effect::Extra(ext)) => ext,
        other => panic!("期望扩展副作用，实际：{other:?}"),
    }
}

#[test]
fn terminal_panel_lifecycle_and_input_forwarding() {
    let mut state = fixture();
    let effects = typed(&mut state, "/terminal");
    assert!(matches!(state.overlay, Some(Overlay::Terminal)));
    assert!(matches!(
        expect_ext(&effects),
        EffectExt::TerminalList { .. }
    ));

    // 没有终端时自动 spawn。
    let effects = update(&mut state, AppEvent::TerminalsLoaded(Vec::new()));
    assert!(
        matches!(expect_ext(&effects), EffectExt::TerminalSpawn { session_id, .. } if session_id == SESSION_ID)
    );

    // spawn 完成后进入输入模式并读取。
    let effects = update(&mut state, AppEvent::TerminalSpawned(terminal_dto("t-1")));
    assert!(state.terminal.input_mode);
    assert_eq!(state.terminal.tabs.len(), 1);
    assert!(matches!(
        expect_ext(&effects),
        EffectExt::TerminalRead { terminal_id, after_cursor: 0 } if terminal_id == "t-1"
    ));

    // 输出字节解码后喂给 vt100。
    update(
        &mut state,
        AppEvent::TerminalOutput {
            terminal_id: "t-1".to_owned(),
            data_base64: "aGVsbG8=".to_owned(),
            next_cursor: 5,
            status: "running".to_owned(),
            exit_code: None,
        },
    );
    let tab = state.terminal.current().expect("terminal tab");
    assert_eq!(tab.cursor, 5);
    assert!(tab.parser.screen().contents().contains("hello"));

    // 输入模式转发按键。
    let effects = update(&mut state, key(KeyCode::Char('a')));
    match expect_ext(&effects) {
        EffectExt::TerminalWrite {
            terminal_id,
            data_base64,
        } => {
            assert_eq!(terminal_id, "t-1");
            assert_eq!(data_base64, "YQ==");
        }
        other => panic!("期望 TerminalWrite，实际：{other:?}"),
    }
    // Ctrl+C 转发为 0x03。
    let effects = update(
        &mut state,
        AppEvent::Key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL)),
    );
    match expect_ext(&effects) {
        EffectExt::TerminalWrite { data_base64, .. } => assert_eq!(data_base64, "Aw=="),
        other => panic!("期望 TerminalWrite，实际：{other:?}"),
    }
    // Esc 退出输入模式。
    update(&mut state, key(KeyCode::Esc));
    assert!(!state.terminal.input_mode);
    // Tick 轮询增量输出。
    let effects = update(&mut state, AppEvent::Tick);
    assert!(matches!(
        expect_ext(&effects),
        EffectExt::TerminalRead {
            after_cursor: 5,
            ..
        }
    ));
    // n 新建 tab。
    let effects = update(&mut state, key(KeyCode::Char('n')));
    assert!(matches!(
        expect_ext(&effects),
        EffectExt::TerminalSpawn { command: None, .. }
    ));
    // x 终止当前 tab。
    let effects = update(&mut state, key(KeyCode::Char('x')));
    assert!(
        matches!(expect_ext(&effects), EffectExt::TerminalKill { terminal_id } if terminal_id == "t-1")
    );
    // Esc 关闭面板。
    update(&mut state, key(KeyCode::Esc));
    assert!(state.overlay.is_none());
}

#[test]
fn settings_page_toggles_local_prefs_and_edits_core_config() {
    let mut state = fixture();
    let _ = typed(&mut state, "/settings");
    assert!(matches!(
        state.overlay,
        Some(Overlay::Settings {
            tab: SettingsTab::Local,
            selected: 0
        })
    ));
    // 主题项：Enter 循环到 Light 并持久化。
    let effects = update(&mut state, key(KeyCode::Enter));
    assert_eq!(state.theme, ThemeMode::Light);
    assert!(matches!(expect_ext(&effects), EffectExt::SaveSettings(s) if s.theme == "light"));
    // 下移到语言项并切换。
    update(&mut state, key(KeyCode::Down));
    let _ = update(&mut state, key(KeyCode::Enter));
    assert_eq!(state.locale, oc_tui::i18n::Locale::EnUs);

    // 切到 Core 标签并加载定义。
    let effects = update(&mut state, key(KeyCode::Tab));
    assert!(matches!(
        state.overlay,
        Some(Overlay::Settings {
            tab: SettingsTab::Core,
            ..
        })
    ));
    assert!(matches!(
        expect_ext(&effects),
        EffectExt::LoadConfigDefinitions
    ));
    update(
        &mut state,
        AppEvent::ConfigDefinitionsLoaded(vec![
            serde_json::from_value(serde_json::json!({
                "config_key": "harness.default_model",
                "category": "harness",
                "tags": [],
                "value_type": "string",
                "default_value": "",
                "description": "默认模型",
                "constraints": {},
                "is_secret_ref": false,
                "is_editable": true,
                "created_at_ms": 1,
                "updated_at_ms": 1
            }))
            .expect("config definition json"),
        ]),
    );
    let effects = update(&mut state, key(KeyCode::Enter));
    assert!(
        matches!(expect_ext(&effects), EffectExt::LoadConfigValue { key, .. } if key == "harness.default_model")
    );
    // 值返回后进入输入浮层；提交合法 JSON 数字。
    update(
        &mut state,
        AppEvent::ConfigValueLoaded {
            key: "harness.default_model".to_owned(),
            value: serde_json::json!("gpt-x"),
        },
    );
    assert!(matches!(state.overlay, Some(Overlay::Prompt(_))));
    state.overlay = Some(Overlay::Prompt(
        oc_tui::app::overlay_state::PromptState::new(
            oc_tui::app::overlay_state::PromptPurpose::EditConfigValue {
                key: "harness.default_model".to_owned(),
            },
            oc_tui::i18n::Text::PromptConfigValue,
            "\"model-b\"",
        ),
    ));
    let effects = update(&mut state, key(KeyCode::Enter));
    match expect_ext(&effects) {
        EffectExt::SaveUserConfig { key, value } => {
            assert_eq!(key, "harness.default_model");
            assert_eq!(value, &serde_json::json!("model-b"));
        }
        other => panic!("期望 SaveUserConfig，实际：{other:?}"),
    }
    // 非 JSON 文本按字符串保存。
    assert_eq!(
        oc_tui::app::keys_settings::parse_config_value("plain-text"),
        serde_json::json!("plain-text")
    );
}

#[test]
fn settings_keymap_tab_edits_binding_and_rejects_invalid() {
    let mut state = fixture();
    let _ = typed(&mut state, "/settings");
    // 切换到 Keymap 标签。
    update(&mut state, key(KeyCode::Tab));
    update(&mut state, key(KeyCode::Tab));
    assert!(matches!(
        state.overlay,
        Some(Overlay::Settings {
            tab: SettingsTab::Keymap,
            ..
        })
    ));
    let effects = update(&mut state, key(KeyCode::Enter));
    assert!(matches!(state.overlay, Some(Overlay::Prompt(_))));
    let _ = effects;
    assert!(oc_tui::app::keys_settings::apply_key_binding(
        &mut state, "palette", "ctrl+k"
    ));
    assert_eq!(
        state.settings.keymap.get("palette").map(String::as_str),
        Some("ctrl+k")
    );
    assert!(!oc_tui::app::keys_settings::apply_key_binding(
        &mut state,
        "palette",
        "not-a-key"
    ));
}

#[test]
fn osc_helpers_sanitize_and_encode() {
    let copy = osc52_copy("hi");
    assert!(copy.starts_with("\x1b]52;c;"));
    assert!(copy.ends_with('\x07'));
    assert_eq!(copy, "\x1b]52;c;aGk=\x07");
    let title = set_title("a\x07b");
    assert!(!title.contains("a\x07b"));
    assert!(title.starts_with("\x1b]0;"));
    let osc777 = notify("T", "B;C", NotifySupport::Osc777);
    assert!(osc777.contains("T;B;C") || osc777.ends_with('\x07'));
    assert!(notify("t", "b", NotifySupport::Osc9).starts_with("\x1b]9;"));
    assert_eq!(notify("t", "b", NotifySupport::Bell), "\x07");
}

#[test]
fn window_title_reflects_busy_state() {
    let mut state = fixture();
    assert_eq!(oc_tui::app::window_title(&state), "终端会话 — OpenCreative");
    if let Some(active) = state.active.as_mut() {
        active.projection.active_turn = Some(ActiveTurn {
            run_id: "run".to_owned(),
            turn_id: "turn".to_owned(),
        });
    }
    let title = oc_tui::app::window_title(&state);
    assert!(title.starts_with("● "));
}

#[test]
fn reduced_motion_disables_animation_and_screen_reader_is_linear() {
    let mut state = fixture();
    if let Some(active) = state.active.as_mut() {
        active.projection.transcript.push(TranscriptItem::User {
            id: "u-1".to_owned(),
            content: "你好".to_owned(),
            attachments: Vec::new(),
        });
        active
            .projection
            .transcript
            .push(TranscriptItem::Assistant {
                id: "a-1".to_owned(),
                content: "世界".to_owned(),
            });
    }
    state.settings.reduced_motion = true;
    update(&mut state, AppEvent::Tick);
    assert_eq!(state.animation_frame, 0);
    state.settings.reduced_motion = false;
    update(&mut state, AppEvent::Tick);
    assert_eq!(state.animation_frame, 1);

    state.settings.screen_reader = true;
    let lines = oc_tui::ui::screen_reader::debug_linear_text(&state);
    assert!(
        lines.iter().any(|line| line.contains("[你] 你好")),
        "lines={lines:?}"
    );
    assert!(lines.iter().any(|line| line.contains("[助手] 世界")));
    let status = oc_tui::ui::screen_reader::debug_status_line(&state);
    assert!(status.contains("终端会话"));
}

#[test]
fn attachments_flow_from_command_to_submit() {
    let mut state = fixture();
    let effects = typed(&mut state, "/attach /tmp/pic.png");
    match expect_ext(&effects) {
        EffectExt::AttachFile { path } => assert_eq!(path, "/tmp/pic.png"),
        other => panic!("期望 AttachFile，实际：{other:?}"),
    }
    let attachment: oc_protocol::MessageAttachment = serde_json::from_value(serde_json::json!({
        "kind": "image",
        "name": "pic.png",
        "mime_type": "image/png",
        "data_base64": "aGk="
    }))
    .expect("attachment json");
    update(&mut state, AppEvent::AttachmentLoaded(attachment));
    assert_eq!(state.composer.attachments.len(), 1);
    let effects = typed(&mut state, "看看这张图");
    match effects.first() {
        Some(Effect::SubmitTurn {
            attachments,
            prompt,
            ..
        }) => {
            assert_eq!(attachments.len(), 1);
            assert_eq!(prompt, "看看这张图");
        }
        other => panic!("期望 SubmitTurn 携带附件，实际：{other:?}"),
    }
    // take() 清空附件。
    assert!(state.composer.attachments.is_empty());
}

#[test]
fn markdown_highlight_and_diff_render_lines() {
    let palette = Palette::for_mode(ThemeMode::Dark);
    let md = "# 标题\n\n- 列表项\n\n```rust\nfn main() {}\n```\n\n> 引用";
    let lines = oc_tui::ui::markdown::markdown_lines(md, 60, palette, true);
    let text: String = lines
        .iter()
        .map(|line| {
            line.spans
                .iter()
                .map(|span| span.content.to_string())
                .collect::<Vec<_>>()
                .join("")
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(text.contains("标题"));
    assert!(text.contains("列表项"));
    assert!(text.contains("fn main()"));
    assert!(text.contains("引用"));

    let highlighted = oc_tui::ui::highlight::highlight_code("rust", "fn main() {}\n", true);
    assert!(!highlighted.is_empty());
    let plain = oc_tui::ui::highlight::highlight_code("unknown-lang", "x", true);
    assert_eq!(plain.len(), 1);

    assert!(oc_tui::ui::diff::looks_like_diff("@@ -1 +1 @@\n-a\n+b"));
    assert!(!oc_tui::ui::diff::looks_like_diff("普通文本"));
    let mut diff_lines = Vec::new();
    oc_tui::ui::diff::push_diff_lines(
        &mut diff_lines,
        "--- a\n+++ b\n@@ -1 +1 @@\n-old\n+new",
        60,
        palette,
        2,
    );
    assert!(!diff_lines.is_empty());
}
