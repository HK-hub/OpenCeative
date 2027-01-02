//! TUI 应用运行时：终端初始化、主事件循环、副作用派发与退出清理。

pub mod args;
pub mod catalog;
pub mod command_categories;
pub mod commands;
pub mod commands_catalog;
pub mod commands_exec;
pub mod commands_extra;
pub mod commands_extras;
pub mod commands_ops;
pub mod commands_prompt;
pub mod completion_accept;
pub mod composer;
pub mod composer_edit;
pub mod drafts;
pub mod editor;
pub mod effect;
pub mod effect_extra;
pub mod event;
pub mod frecency;
pub mod fuzzy;
pub mod image_preview;
pub mod inline;
pub mod keymap;
pub mod keys;
pub mod keys_backtrack;
pub mod keys_catalog;
pub mod keys_confirm;
pub mod keys_diff;
pub mod keys_extra;
pub mod keys_forms;
pub mod keys_history;
pub mod keys_hooks;
pub mod keys_overlay;
pub mod keys_panels;
pub mod keys_question;
pub mod keys_rules;
pub mod keys_settings;
pub mod keys_statusline;
pub mod keys_theme;
pub mod keys_timeline;
pub mod kill_ring;
pub mod limits;
pub mod modal;
pub mod osc;
pub mod panels;
pub mod permission_mode;
pub mod runtime;
pub mod runtime_extra;
pub mod runtime_ops;
pub mod runtime_shell;
pub mod runtime_side_question;
pub mod runtime_stop;
pub mod runtime_t4;
pub mod runtime_terminal;
pub mod search;
pub mod settings;
pub mod shell;
pub mod side_question;
pub mod state;
pub mod status_line;
pub mod stream;
pub mod tabs;
pub mod terminal;
pub mod undo;
pub mod update;
pub mod update_extra;
pub mod update_session;
pub mod update_sync;
pub mod vim;

pub use args::CliArgs;

use std::io::{self, ErrorKind, Stdout, Write};
use std::path::PathBuf;

use crossterm::event::{DisableBracketedPaste, EnableBracketedPaste};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use futures_util::StreamExt;
use oc_client::{CoreClient, CoreLaunchOptions};
use ratatui::backend::CrosstermBackend;
use ratatui::{Terminal, TerminalOptions, Viewport};
use ratatui_image::picker::Picker;
use tokio::sync::mpsc;

use self::effect::Effect;
use self::effect_extra::EffectExt;
use self::event::AppEvent;
use self::runtime::Runtime;
use self::settings::{LocalSettings, load_settings, save_settings};
use self::state::AppState;
use crate::i18n::Locale;
use crate::theme::ThemeMode;
use crate::ui;

const FALLBACK_CLIENT_ID_PREFIX: &str = "tui";

/// 解析客户端标识（命令行指定或随机生成）。
fn resolve_client_id(explicit: Option<String>) -> String {
    explicit
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| format!("{FALLBACK_CLIENT_ID_PREFIX}-{}", uuid_like()))
}

fn uuid_like() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or_default();
    format!("{}-{}", std::process::id(), nanos)
}

/// 合并命令行参数与本地设置：命令行显式值优先。
fn resolve_settings(args: &CliArgs) -> (Locale, ThemeMode, LocalSettings) {
    let mut settings = load_settings();
    let locale = args
        .lang
        .as_deref()
        .and_then(Locale::parse)
        .unwrap_or_else(|| settings.locale_value());
    let theme = args
        .theme
        .as_deref()
        .and_then(ThemeMode::parse)
        .unwrap_or_else(|| settings.theme_mode());
    settings.set_locale(locale);
    settings.set_theme(theme);
    (locale, theme, settings)
}

/// 规范化启动参数中的 `--add-dir` 目录；无效路径在进入终端前失败。
fn resolve_cli_add_dirs(paths: &[PathBuf]) -> io::Result<Vec<String>> {
    let mut dirs = Vec::new();
    for path in paths {
        let raw = path.to_string_lossy();
        let Some(canonical) = keys_settings::resolve_path(&raw) else {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                format!("--add-dir 路径不存在或不是目录：{}", path.display()),
            ));
        };
        if !dirs.contains(&canonical) {
            dirs.push(canonical);
        }
    }
    Ok(dirs)
}

/// 启动 TUI 主循环。
pub async fn run(args: CliArgs) -> Result<(), Box<dyn std::error::Error>> {
    let (locale, theme, settings) = resolve_settings(&args);
    let client_id = resolve_client_id(args.client_id.clone());
    let cli_add_dirs = resolve_cli_add_dirs(&args.additional_dirs)?;
    let inline = args.inline;
    let mut state = AppState::with_settings(locale, theme, client_id.clone(), settings);
    state.cli_add_dirs = cli_add_dirs.clone();
    state.additional_dirs = cli_add_dirs;
    state.inline_mode = inline;

    enable_raw_mode()?;
    let mut stdout = io::stdout();
    if inline {
        execute!(stdout, EnableBracketedPaste)?;
    } else {
        execute!(stdout, EnterAlternateScreen, EnableBracketedPaste)?;
    }
    let previous_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = restore_terminal(inline);
        previous_hook(info);
    }));
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = if inline {
        let (_, rows) = crossterm::terminal::size().unwrap_or((80, 24));
        Terminal::with_options(
            backend,
            TerminalOptions {
                viewport: Viewport::Inline(inline::viewport_height(rows)),
            },
        )?
    } else {
        Terminal::new(backend)?
    };
    if !inline {
        terminal.clear()?;
    }
    state.picker = Picker::from_query_stdio().unwrap_or_else(|_| Picker::halfblocks());

    let (tx, mut rx) = mpsc::unbounded_channel::<AppEvent>();
    let mut runtime = Runtime::new();
    let launch = CoreLaunchOptions {
        database: args.database.clone(),
        endpoint: args.endpoint.clone(),
        core_binary: args.core_bin.clone(),
        model: args.model.clone(),
        base_url: args.base_url.clone(),
        auth_token: args.token.clone(),
        client_id: Some(client_id),
        startup_timeout_ms: oc_client::DEFAULT_CORE_STARTUP_TIMEOUT_MS,
    };
    let connect_tx = tx.clone();
    tokio::spawn(async move {
        match CoreClient::connect_or_launch(launch).await {
            Ok(client) => {
                let _ = connect_tx.send(AppEvent::CoreReady(client));
            }
            Err(error) => {
                let _ = connect_tx.send(AppEvent::CoreFailed(error.to_string()));
            }
        }
    });

    let mut input = crossterm::event::EventStream::new();
    let run_result = run_loop(
        &mut terminal,
        &mut state,
        &mut runtime,
        &tx,
        &mut rx,
        &mut input,
    )
    .await;

    cleanup_client(&state, &runtime).await;
    let _ = restore_terminal(inline);
    run_result
}

async fn run_loop(
    terminal: &mut Terminal<CrosstermBackend<Stdout>>,
    state: &mut AppState,
    runtime: &mut Runtime,
    tx: &mpsc::UnboundedSender<AppEvent>,
    rx: &mut mpsc::UnboundedReceiver<AppEvent>,
    input: &mut crossterm::event::EventStream,
) -> Result<(), Box<dyn std::error::Error>> {
    let caps = osc::detect_caps();
    let mut last_title = String::new();
    let mut ticker = tokio::time::interval(std::time::Duration::from_millis(
        state.settings.effective_tick_ms(),
    ));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        let width = terminal.size()?.width;
        inline::flush_inline_history(terminal, state, width)?;
        let title = window_title(state);
        if title != last_title {
            emit_terminal_sequence(terminal, &osc::set_title(&title));
            last_title = title;
        }
        terminal.draw(|frame| ui::draw(frame, state))?;
        let mut pending = Vec::new();
        tokio::select! {
            maybe = input.next() => {
                if let Some(Ok(event)) = maybe
                    && let Some(app_event) = map_terminal_event(event)
                {
                    pending.push(app_event);
                }
            }
            maybe = rx.recv() => {
                if let Some(event) = maybe {
                    pending.push(event);
                    while let Ok(more) = rx.try_recv() {
                        pending.push(more);
                    }
                }
            }
            _ = ticker.tick() => {
                pending.push(AppEvent::Tick);
            }
        }
        let mut refresh_ticker = false;
        for event in pending {
            let effects = match event {
                AppEvent::CoreReady(client) => {
                    runtime.set_client(client.clone());
                    update::update(state, AppEvent::CoreReady(client))
                }
                other => update::update(state, other),
            };
            for effect in effects {
                match effect {
                    Effect::Extra(EffectExt::CopyText(text)) => {
                        emit_terminal_sequence(terminal, &osc::osc52_copy(&text));
                    }
                    Effect::Extra(EffectExt::Notify { title, body }) => {
                        if state.settings.notifications {
                            emit_terminal_sequence(
                                terminal,
                                &osc::notify(&title, &body, caps.notify),
                            );
                        }
                    }
                    Effect::Extra(EffectExt::SaveSettings(settings)) => {
                        if let Err(error) = save_settings(&settings) {
                            state.set_notice(crate::i18n::LocalizedText::failure(
                                crate::i18n::Text::CtxSaveSettings,
                                error.to_string(),
                            ));
                        }
                        refresh_ticker = true;
                    }
                    Effect::Extra(EffectExt::OpenEditor { initial }) => {
                        match run_editor(terminal, &initial, state.inline_mode).await {
                            Ok(text) => {
                                state.composer.set_text(text.trim_end().to_owned());
                            }
                            Err(error) => {
                                state.set_notice(crate::i18n::LocalizedText::failure(
                                    crate::i18n::Text::CtxOpenEditor,
                                    error,
                                ));
                            }
                        }
                    }
                    other => runtime.spawn(other, tx.clone()),
                }
            }
            if state.should_quit {
                return Ok(());
            }
        }
        if refresh_ticker {
            ticker = tokio::time::interval(std::time::Duration::from_millis(
                state.settings.effective_tick_ms(),
            ));
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        }
    }
}

/// 组装终端窗口标题（会话标题 + 运行态）。
pub fn window_title(state: &AppState) -> String {
    let base = match state.active.as_ref() {
        Some(active) if !active.session.title.is_empty() => active.session.title.clone(),
        _ => "OpenCreative".to_owned(),
    };
    if state.active.as_ref().is_some_and(|active| active.is_busy()) {
        format!("● {base} — OpenCreative")
    } else {
        format!("{base} — OpenCreative")
    }
}

fn emit_terminal_sequence(terminal: &mut Terminal<CrosstermBackend<Stdout>>, sequence: &str) {
    let writer = terminal.backend_mut();
    let _ = writer.write_all(sequence.as_bytes());
    let _ = writer.flush();
}

fn map_terminal_event(event: crossterm::event::Event) -> Option<AppEvent> {
    match event {
        crossterm::event::Event::Key(key) => Some(AppEvent::Key(key)),
        crossterm::event::Event::Paste(text) => Some(AppEvent::Paste(text)),
        crossterm::event::Event::Resize(_, _) => Some(AppEvent::Resize),
        _ => None,
    }
}

async fn cleanup_client(state: &AppState, runtime: &Runtime) {
    let Some(client) = runtime.client() else {
        return;
    };
    if let Some(active) = state.active.as_ref()
        && let Some(epoch) = active.lease_epoch()
    {
        let _ = client.release_controller(&active.session.id, epoch).await;
    }
    let _ = client.shutdown().await;
}

fn restore_terminal(inline: bool) -> io::Result<()> {
    disable_raw_mode()?;
    let mut stdout = io::stdout();
    if inline {
        execute!(stdout, DisableBracketedPaste)?;
        stdout.write_all(b"\r\n")?;
        stdout.flush()?;
    } else {
        execute!(stdout, LeaveAlternateScreen, DisableBracketedPaste)?;
    }
    Ok(())
}

/// 挂起 TUI 终端，运行外部编辑器，再恢复原始屏幕与 raw 模式。
async fn run_editor(
    terminal: &mut Terminal<CrosstermBackend<Stdout>>,
    initial: &str,
    inline: bool,
) -> Result<String, String> {
    let _ = restore_terminal(inline);
    let input = initial.to_owned();
    let outcome = tokio::task::spawn_blocking(move || editor::edit_in_editor(&input)).await;
    let _ = enable_raw_mode();
    if inline {
        let _ = execute!(io::stdout(), EnableBracketedPaste);
    } else {
        let _ = execute!(io::stdout(), EnterAlternateScreen, EnableBracketedPaste);
        let _ = terminal.clear();
    }
    match outcome {
        Ok(result) => result,
        Err(error) => Err(error.to_string()),
    }
}
