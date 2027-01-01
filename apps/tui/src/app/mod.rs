//! TUI 应用运行时：终端初始化、主事件循环、副作用派发与退出清理。

pub mod args;
pub mod commands;
pub mod commands_exec;
pub mod event;
pub mod keys;
pub mod keys_forms;
pub mod keys_overlay;
pub mod keys_question;
pub mod overlay_state;
pub mod permission_mode;
pub mod runtime;
pub mod state;
pub mod stream;
pub mod update;

pub use args::CliArgs;

use std::io::{self, Stdout};
use std::time::Duration;

use crossterm::event::{DisableBracketedPaste, EnableBracketedPaste};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use futures_util::StreamExt;
use oc_client::{CoreClient, CoreLaunchOptions};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use tokio::sync::mpsc;

use self::event::AppEvent;
use self::runtime::Runtime;
use self::state::AppState;
use crate::i18n::Locale;
use crate::theme::ThemeMode;
use crate::ui;

const TICK_INTERVAL: Duration = Duration::from_millis(250);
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

/// 启动 TUI 主循环。
pub async fn run(args: CliArgs) -> Result<(), Box<dyn std::error::Error>> {
    let locale = args
        .lang
        .as_deref()
        .and_then(Locale::parse)
        .unwrap_or_default();
    let theme = args
        .theme
        .as_deref()
        .and_then(ThemeMode::parse)
        .unwrap_or_default();
    let client_id = resolve_client_id(args.client_id.clone());
    let mut state = AppState::new(locale, theme, client_id.clone());

    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, EnableBracketedPaste)?;
    let previous_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = restore_terminal();
        previous_hook(info);
    }));
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;
    terminal.clear()?;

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
    let mut ticker = tokio::time::interval(TICK_INTERVAL);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    let run_result = run_loop(
        &mut terminal,
        &mut state,
        &mut runtime,
        &tx,
        &mut rx,
        &mut input,
        &mut ticker,
    )
    .await;

    cleanup_client(&state, &runtime).await;
    let _ = restore_terminal();
    run_result
}

async fn run_loop(
    terminal: &mut Terminal<CrosstermBackend<Stdout>>,
    state: &mut AppState,
    runtime: &mut Runtime,
    tx: &mpsc::UnboundedSender<AppEvent>,
    rx: &mut mpsc::UnboundedReceiver<AppEvent>,
    input: &mut crossterm::event::EventStream,
    ticker: &mut tokio::time::Interval,
) -> Result<(), Box<dyn std::error::Error>> {
    loop {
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
        for event in pending {
            let effects = match event {
                AppEvent::CoreReady(client) => {
                    runtime.set_client(client.clone());
                    update::update(state, AppEvent::CoreReady(client))
                }
                other => update::update(state, other),
            };
            for effect in effects {
                runtime.spawn(effect, tx.clone());
            }
            if state.should_quit {
                return Ok(());
            }
        }
    }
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

fn restore_terminal() -> io::Result<()> {
    disable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, LeaveAlternateScreen, DisableBracketedPaste)?;
    Ok(())
}
