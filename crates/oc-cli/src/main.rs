//! OpenCreative Core 命令行入口。
//!
//! 当前阶段只提供 `serve` 子命令：加载或创建 SQLite 数据库，启动本地 IPC
//! 服务并等待客户端附着。认证 Token 仅通过命令行参数或环境变量传入，
//! 不会写入日志或数据库。

#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::sync::Arc;

use clap::{Args, Parser, Subcommand};
use oc_core::{CoreService, Store, serve};

const ENV_ENDPOINT: &str = "OPENCREATIVE_ENDPOINT";
const ENV_DATABASE: &str = "OPENCREATIVE_DATABASE";
const ENV_TOKEN: &str = "OPENCREATIVE_TOKEN";
const SERVER_STARTED_MESSAGE: &str = "OpenCreative Core 已启动，等待本地 IPC 连接";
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
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();
    match cli.command {
        Command::Serve(args) => run_serve(args).await,
    }
}

async fn run_serve(args: ServeArgs) -> Result<(), Box<dyn std::error::Error>> {
    let store = Store::open(&args.database).await?;
    let service = Arc::new(CoreService::new(
        store,
        args.token,
        SERVER_VERSION.to_owned(),
    )?);
    let (shutdown_tx, shutdown_rx) = tokio::sync::watch::channel(false);
    let endpoint = args.endpoint;
    let server_task = tokio::spawn(async move { serve(endpoint, service, shutdown_rx).await });

    eprintln!("{SERVER_STARTED_MESSAGE}");
    // 保持关闭信号发送端存活；进程终止时由操作系统回收 IPC 端点。
    let _shutdown_guard = shutdown_tx;
    server_task.await??;
    Ok(())
}
