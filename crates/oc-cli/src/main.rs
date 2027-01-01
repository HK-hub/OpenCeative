//! OpenCreative Core 命令行入口。
//!
//! 提供三类子命令：`serve` 加载或创建 SQLite 数据库并启动本地 IPC 服务；
//! `config` 通过数据库配置中心完成定义查询、作用域覆盖、审计历史管理；
//! `eval` 离线回放固定评测套件并输出成功率/成本/延迟报告。认证 Token 仅通过
//! 命令行参数或环境变量传入，不会写入日志或数据库。

#![forbid(unsafe_code)]

mod config_cmd;
mod db_cmd;
mod eval_cmd;

use std::path::PathBuf;
use std::sync::Arc;

use clap::{Args, Parser, Subcommand};
use oc_core::harness::terminal_session::DaemonTerminalSessionSupervisor;
use oc_core::harness::{
    ChatProvider, CompositeCredentialProvider, CredentialProvider, ExposeSecret, McpServerConfig,
    ProviderConfig, ProviderIdentity, ProviderProtocol, ProviderRegistry, SecretString,
    SettingsOverrides, SystemClock, UnconfiguredProvider, build_resilient_provider,
    run_cron_worker, run_outbox_worker,
};
use oc_core::harness::{CronSettings, OutboxSettings};
use oc_core::run_acp_stdio;
use oc_core::{
    ConfigService, CoreConfig, CoreService, DefaultConfigValidator, EffectiveScope, Repositories,
    RuntimeConfig, SqliteDatabase, serve,
};

const ENV_ENDPOINT: &str = "OPENCREATIVE_ENDPOINT";
pub(crate) const ENV_DATABASE: &str = "OPENCREATIVE_DATABASE";
const ENV_TOKEN: &str = "OPENCREATIVE_TOKEN";
const ENV_MODEL: &str = "OPENCREATIVE_MODEL";
const ENV_BASE_URL: &str = "OPENCREATIVE_BASE_URL";
const ENV_OPENAI_API_KEY: &str = "OPENAI_API_KEY";
const ENV_ANTHROPIC_API_KEY: &str = "ANTHROPIC_API_KEY";
const ENV_PTY_DAEMON: &str = "OPENCREATIVE_PTY_DAEMON";
const SERVER_STARTED_MESSAGE: &str = "OpenCreative Core 已启动，等待本地 IPC 连接";
const UNCONFIGURED_PROVIDER_MESSAGE: &str =
    "未检测到可用的模型凭据，Core 将以未配置 Provider 模式启动";
const RECOVERED_RUNS_MESSAGE: &str = "启动恢复：已安全终止未完成的 run 数量：";
const MCP_TOOLS_REGISTERED_MESSAGE: &str = "已注册 MCP 工具数量：";
const BACKGROUND_RECOVERED_PREFIX: &str = "启动恢复：已标记中断的后台任务数量：";
const BACKGROUND_RECOVERY_FAILED_PREFIX: &str = "后台任务恢复失败：";
const BACKGROUND_DELIVERED_PREFIX: &str = "启动补投：已补投后台任务完成通知数量：";
const BACKGROUND_DELIVERY_FAILED_PREFIX: &str = "后台任务通知补投失败：";
const CHECKPOINT_RECOVERED_PREFIX: &str = "启动恢复：已标记中断的检查点恢复操作数量：";
const CHECKPOINT_RECOVERY_FAILED_PREFIX: &str = "检查点恢复操作恢复失败：";
const QUESTION_EXPIRED_PREFIX: &str = "启动恢复：已关闭超时问题组数量：";
const QUESTION_RECOVERY_FAILED_PREFIX: &str = "问题恢复失败：";
const SESSION_WAKES_RECOVERED_PREFIX: &str = "启动恢复：已重新调度会话数量：";
const SESSION_WAKE_RECOVERY_FAILED_PREFIX: &str = "会话唤醒恢复失败：";
const MCP_INIT_FAILED_PREFIX: &str = "MCP 初始化失败：";
const TELEMETRY_SHUTDOWN_FAILED_PREFIX: &str = "遥测关闭刷出失败：";
const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Parser)]
#[command(
    name = "opencreative-core",
    version,
    about = "OpenCreative 本地 Core 服务"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// 启动本地 Core JSON-RPC 服务。
    Serve(ServeArgs),
    /// 管理数据库配置中心（定义、作用域覆盖与审计历史）。
    Config(config_cmd::ConfigArgs),
    /// 离线回放评测套件并输出成功率/步数/token/成本/延迟报告。
    Eval(eval_cmd::EvalArgs),
    /// 数据库维护（一致性备份导出）。
    Db(db_cmd::DbArgs),
    /// 通过 stdio 提供 ACP（Agent Client Protocol）v1 服务，供编辑器等客户端驱动。
    Acp(AcpArgs),
}

#[derive(Debug, Args)]
struct AcpArgs {
    /// SQLite 数据库文件路径；不存在时自动创建。
    #[arg(
        long,
        env = ENV_DATABASE,
        value_name = "PATH",
        help = "SQLite 数据库文件路径"
    )]
    database: PathBuf,

    /// 默认模型标识。
    #[arg(
        long,
        env = ENV_MODEL,
        value_name = "MODEL",
        help = "默认模型标识（覆盖数据库配置）"
    )]
    model: Option<String>,

    /// 可选 OpenAI 兼容端点 base URL。
    #[arg(
        long,
        env = ENV_BASE_URL,
        value_name = "URL",
        help = "OpenAI 兼容端点 base URL（默认官方端点）"
    )]
    base_url: Option<String>,
}

#[derive(Debug, Args)]
struct ServeArgs {
    /// 本地 IPC 端点：Windows 为命名管道，Unix 为 socket 文件路径。
    #[arg(
        long,
        env = ENV_ENDPOINT,
        value_name = "ENDPOINT",
        help = "本地 IPC 端点（Windows 命名管道或 Unix socket 路径）"
    )]
    endpoint: String,

    /// SQLite 数据库文件路径；不存在时自动创建。
    #[arg(
        long,
        env = ENV_DATABASE,
        value_name = "PATH",
        help = "SQLite 数据库文件路径"
    )]
    database: PathBuf,

    /// 每次启动生成的本地 IPC 认证 Token。
    #[arg(
        long,
        env = ENV_TOKEN,
        hide_env_values = true,
        value_name = "TOKEN",
        help = "本地 IPC 认证 Token（不要写入命令历史或日志）"
    )]
    token: String,

    /// 默认模型标识。
    #[arg(
        long,
        env = ENV_MODEL,
        value_name = "MODEL",
        help = "默认模型标识（覆盖数据库配置）"
    )]
    model: Option<String>,

    /// 可选 OpenAI 兼容端点 base URL。
    #[arg(
        long,
        env = ENV_BASE_URL,
        value_name = "URL",
        help = "OpenAI 兼容端点 base URL（默认官方端点）"
    )]
    base_url: Option<String>,

    /// 可选终端守护进程本地端点；设置后使用跨重启可重附着的持久 PTY 会话。
    #[arg(
        long,
        env = ENV_PTY_DAEMON,
        value_name = "ENDPOINT",
        help = "终端守护进程本地端点（Windows 命名管道或 Unix socket 路径）"
    )]
    pty_daemon_endpoint: Option<String>,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();
    match cli.command {
        Command::Serve(args) => run_serve(args).await,
        Command::Config(args) => config_cmd::run(args).await,
        Command::Eval(args) => eval_cmd::run(args).await,
        Command::Db(args) => db_cmd::run(args).await,
        Command::Acp(args) => run_acp(args).await,
    }
}

async fn run_serve(args: ServeArgs) -> Result<(), Box<dyn std::error::Error>> {
    let database = SqliteDatabase::open(&args.database).await?;
    let repositories = database.repositories();
    let (runtime, overrides) = resolve_runtime(&repositories, args.model.clone()).await?;
    let provider = build_provider(&runtime, args.base_url)?;
    let config = CoreConfig::new(args.token, SERVER_VERSION.to_owned());
    let mut service = CoreService::with_provider_and_runtime_config(
        repositories,
        config,
        provider,
        runtime.clone(),
        overrides,
    )?;
    if let Some(endpoint) = args.pty_daemon_endpoint.as_deref() {
        let supervisor = DaemonTerminalSessionSupervisor::connect_or_spawn(endpoint).await?;
        service = service.with_terminal_supervisor(Arc::new(supervisor));
    }
    let service = Arc::new(service);
    report_recovery(&service).await;
    report_background_recovery(&service).await;
    attach_mcp(&service, &runtime.mcp_servers).await;
    run_server(
        service,
        args.endpoint,
        runtime.settings.cron,
        runtime.settings.outbox,
    )
    .await
}

async fn run_acp(args: AcpArgs) -> Result<(), Box<dyn std::error::Error>> {
    let database = SqliteDatabase::open(&args.database).await?;
    let repositories = database.repositories();
    let (runtime, overrides) = resolve_runtime(&repositories, args.model).await?;
    let provider = build_provider(&runtime, args.base_url)?;
    let local_token = format!(
        "acp-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or_default()
    );
    let config = CoreConfig::new(local_token, SERVER_VERSION.to_owned());
    let service = CoreService::with_provider_and_runtime_config(
        repositories,
        config,
        provider,
        runtime,
        overrides,
    )?;
    run_acp_stdio(Arc::new(service)).await?;
    Ok(())
}

async fn resolve_runtime(
    repositories: &Repositories,
    model: Option<String>,
) -> Result<(RuntimeConfig, SettingsOverrides), Box<dyn std::error::Error>> {
    let config_service = ConfigService::new(
        repositories.configs.clone(),
        Arc::new(DefaultConfigValidator),
    );
    let mut runtime = RuntimeConfig::resolve(&config_service, &EffectiveScope::default()).await?;
    let overrides = match model {
        Some(model) => {
            runtime.settings.default_model = model.clone();
            runtime.settings.validate()?;
            SettingsOverrides::new().with_default_model(model)
        }
        None => SettingsOverrides::new(),
    };
    Ok((runtime, overrides))
}

fn build_provider(
    runtime: &RuntimeConfig,
    base_url_override: Option<String>,
) -> Result<Arc<dyn ChatProvider>, Box<dyn std::error::Error>> {
    let credentials = CompositeCredentialProvider::builtin();
    let protocol = runtime.provider_protocol;
    let (base_url, credential_ref, env_key) = match protocol {
        ProviderProtocol::OpenAiChat | ProviderProtocol::OpenAiResponses => (
            runtime.openai_base_url.clone(),
            runtime.openai_credential_ref.clone(),
            ENV_OPENAI_API_KEY,
        ),
        ProviderProtocol::AnthropicMessages => (
            runtime.anthropic_base_url.clone(),
            runtime.anthropic_credential_ref.clone(),
            ENV_ANTHROPIC_API_KEY,
        ),
    };
    let base_url = base_url_override.unwrap_or(base_url);
    let api_key = match &credential_ref {
        Some(reference) => Some(resolve_secret(&credentials, reference)?),
        None => env_secret(env_key),
    };
    Ok(match api_key {
        Some(api_key) => {
            let credential_label = credential_ref
                .clone()
                .unwrap_or_else(|| format!("env:{env_key}"));
            let provider_config =
                ProviderConfig::new(protocol, base_url, SecretString::from(api_key))
                    .with_native_web_search(runtime.native_web_search)
                    .with_prompt_cache_retention(runtime.prompt_cache_retention.clone());
            let provider = ProviderRegistry::builtin().create(&provider_config)?;
            let identity = ProviderIdentity::new(protocol, credential_label);
            let clock: Arc<dyn oc_core::harness::Clock> = Arc::new(SystemClock);
            build_resilient_provider(provider, identity, &runtime.provider_resilience, clock)?
        }
        _ => {
            eprintln!("{UNCONFIGURED_PROVIDER_MESSAGE}");
            Arc::new(UnconfiguredProvider)
        }
    })
}

fn resolve_secret(
    credentials: &CompositeCredentialProvider,
    reference: &str,
) -> Result<String, Box<dyn std::error::Error>> {
    Ok(credentials
        .resolve(reference)
        .map_err(|error| format!("凭据解析失败：{error}"))?
        .expose_secret()
        .to_owned())
}

fn env_secret(env_key: &str) -> Option<String> {
    std::env::var(env_key)
        .ok()
        .filter(|value| !value.trim().is_empty())
}

async fn report_recovery(service: &CoreService) {
    if let Ok(report) = service.recover_turns().await
        && !report.recovered.is_empty()
    {
        eprintln!("{RECOVERED_RUNS_MESSAGE}{}", report.recovered.len());
    }
    match service.recover_questions().await {
        Ok(count) if count > 0 => eprintln!("{QUESTION_EXPIRED_PREFIX}{count}"),
        Ok(_) => {}
        Err(error) => eprintln!("{QUESTION_RECOVERY_FAILED_PREFIX}{error}"),
    }
    match service.recover_checkpoints().await {
        Ok(count) if count > 0 => eprintln!("{CHECKPOINT_RECOVERED_PREFIX}{count}"),
        Ok(_) => {}
        Err(error) => eprintln!("{CHECKPOINT_RECOVERY_FAILED_PREFIX}{error}"),
    }
    match service.recover_pending_wakes().await {
        Ok(report) if !report.sessions.is_empty() => {
            eprintln!("{SESSION_WAKES_RECOVERED_PREFIX}{}", report.sessions.len());
        }
        Ok(_) => {}
        Err(error) => eprintln!("{SESSION_WAKE_RECOVERY_FAILED_PREFIX}{error}"),
    }
}

async fn report_background_recovery(service: &CoreService) {
    match service.recover_background_tasks().await {
        Ok(count) if count > 0 => eprintln!("{BACKGROUND_RECOVERED_PREFIX}{count}"),
        Ok(_) => {}
        Err(error) => eprintln!("{BACKGROUND_RECOVERY_FAILED_PREFIX}{error}"),
    }
    match service.deliver_pending_background_tasks().await {
        Ok(count) if count > 0 => eprintln!("{BACKGROUND_DELIVERED_PREFIX}{count}"),
        Ok(_) => {}
        Err(error) => eprintln!("{BACKGROUND_DELIVERY_FAILED_PREFIX}{error}"),
    }
}

async fn attach_mcp(service: &CoreService, servers: &[McpServerConfig]) {
    match service.attach_configured_mcp_tools(servers).await {
        Ok(registered) if !registered.is_empty() => {
            eprintln!("{MCP_TOOLS_REGISTERED_MESSAGE}{}", registered.len());
        }
        Ok(_) => {}
        Err(error) => eprintln!("{MCP_INIT_FAILED_PREFIX}{error}"),
    }
}

async fn run_server(
    service: Arc<CoreService>,
    endpoint: String,
    cron: CronSettings,
    outbox: OutboxSettings,
) -> Result<(), Box<dyn std::error::Error>> {
    let (shutdown_tx, shutdown_rx) = tokio::sync::watch::channel(false);
    let cron_worker = spawn_cron_worker(&service, &cron, &shutdown_tx);
    let outbox_worker = spawn_outbox_worker(&service, &outbox, &shutdown_tx);
    let shutdown_service = Arc::clone(&service);
    let server_task = tokio::spawn(async move { serve(endpoint, service, shutdown_rx).await });
    eprintln!("{SERVER_STARTED_MESSAGE}");
    let server_result = server_task.await;
    let _ = shutdown_tx.send(true);
    if let Some(worker) = cron_worker {
        let _ = worker.await;
    }
    if let Some(worker) = outbox_worker {
        let _ = worker.await;
    }
    shutdown_service.shutdown_mcp().await;
    shutdown_service.shutdown_hooks().await;
    if let Err(error) = shutdown_service.shutdown_telemetry() {
        eprintln!("{TELEMETRY_SHUTDOWN_FAILED_PREFIX}{error}");
    }
    server_result??;
    Ok(())
}

const WORKER_CRON_NAME: &str = "worker.cron";
const WORKER_OUTBOX_NAME: &str = "worker.outbox";

fn spawn_cron_worker(
    service: &CoreService,
    cron: &CronSettings,
    shutdown_tx: &tokio::sync::watch::Sender<bool>,
) -> Option<tokio::task::JoinHandle<()>> {
    if !cron.enabled {
        return None;
    }
    let scheduler = service.cron_scheduler();
    let worker_shutdown = shutdown_tx.subscribe();
    let lease = service.worker_lease(WORKER_CRON_NAME);
    let poll_interval_ms = cron.poll_interval_ms;
    // Worker 与 IPC 服务共享关闭信号；服务退出后会等待 worker 收尾。
    Some(tokio::spawn(async move {
        run_cron_worker(scheduler, poll_interval_ms, worker_shutdown, Some(lease)).await;
    }))
}

fn spawn_outbox_worker(
    service: &CoreService,
    outbox: &OutboxSettings,
    shutdown_tx: &tokio::sync::watch::Sender<bool>,
) -> Option<tokio::task::JoinHandle<()>> {
    if !outbox.enabled {
        return None;
    }
    let dispatcher = service.outbox_dispatcher();
    let worker_shutdown = shutdown_tx.subscribe();
    let lease = service.worker_lease(WORKER_OUTBOX_NAME);
    let poll_interval_ms = outbox.poll_interval_ms;
    Some(tokio::spawn(async move {
        run_outbox_worker(dispatcher, poll_interval_ms, worker_shutdown, Some(lease)).await;
    }))
}
