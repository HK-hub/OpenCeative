//! OpenCreative 终端客户端入口。

#![forbid(unsafe_code)]

use clap::Parser;
use oc_tui::{CliArgs, app};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = CliArgs::parse();
    app::run(args).await
}
