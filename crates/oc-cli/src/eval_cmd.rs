//! 评测子命令：加载固定评测套件、离线回放 cassette 并输出报告。
//!
//! 评测走生产 `StateMachineAgentLoop` 与内存 SQLite 仓储，不访问网络与真实
//! 模型；存在失败场景时返回错误使进程以非零退出码结束，便于 CI 门禁。

use std::path::PathBuf;
use std::sync::Arc;

use clap::Args;
use oc_core::InMemoryEvalStoreFactory;
use oc_core::harness::{
    CassetteEvalProviderFactory, CassetteStore, DefaultEvalRunner, EvalRunner, EvalRunnerOptions,
    FileCassetteStore, FileScenarioLoader, ScenarioLoader, render_markdown,
};

/// `eval` 子命令参数。
#[derive(Debug, Args)]
pub(crate) struct EvalArgs {
    /// 评测套件根目录（包含 suite.json 与 scenarios/）。
    #[arg(long, value_name = "DIR", help = "评测套件根目录")]
    pub(crate) suite: PathBuf,
    /// cassette 存放目录（每个场景一个 `<id>.json`）。
    #[arg(long, value_name = "DIR", help = "cassette 存放目录")]
    pub(crate) cassettes: PathBuf,
    /// 以 JSON 输出完整报告（默认输出 Markdown）。
    #[arg(long, help = "以 JSON 输出评测报告")]
    pub(crate) json: bool,
    /// 保留场景工作区目录以便排查失败。
    #[arg(long, help = "保留场景工作区目录")]
    pub(crate) keep_workspaces: bool,
}

/// 执行 `eval` 子命令；存在失败场景时返回错误并触发非零退出码。
pub(crate) async fn run(args: EvalArgs) -> Result<(), Box<dyn std::error::Error>> {
    let suite = FileScenarioLoader.load(&args.suite).await?;
    let store: Arc<dyn CassetteStore> = Arc::new(FileCassetteStore::new(&args.cassettes));
    let provider_factory = Arc::new(CassetteEvalProviderFactory::new(store));
    let options = EvalRunnerOptions {
        keep_workspaces: args.keep_workspaces,
        ..EvalRunnerOptions::default()
    };
    let runner = DefaultEvalRunner::new(
        provider_factory,
        Arc::new(InMemoryEvalStoreFactory),
        options,
    );
    let (_cancel_tx, cancel) = tokio::sync::watch::channel(false);
    let report = runner.run(suite, cancel).await?;
    if args.json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        print!("{}", render_markdown(&report));
    }
    if report.summary.failed > 0 {
        return Err(format!(
            "评测存在 {} 个失败场景（共 {} 个）",
            report.summary.failed, report.summary.total
        )
        .into());
    }
    Ok(())
}
