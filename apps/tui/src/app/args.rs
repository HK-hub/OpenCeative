//! TUI 命令行参数。

use std::path::PathBuf;

use clap::Parser;

const ENV_DATABASE: &str = "OPENCREATIVE_DATABASE";
const ENV_ENDPOINT: &str = "OPENCREATIVE_ENDPOINT";
const ENV_MODEL: &str = "OPENCREATIVE_MODEL";
const ENV_BASE_URL: &str = "OPENCREATIVE_BASE_URL";
const ENV_TOKEN: &str = "OPENCREATIVE_TOKEN";
const ENV_CORE_BIN: &str = "OPENCREATIVE_CORE_BIN";

/// OpenCreative 终端客户端参数。
#[derive(Debug, Clone, Parser)]
#[command(name = "opencreative-tui", version, about = "OpenCreative 终端客户端")]
pub struct CliArgs {
    /// SQLite 数据库路径；省略时使用 `~/.opencreative/opencreative.db`。
    #[arg(long, env = ENV_DATABASE, value_name = "PATH")]
    pub database: Option<PathBuf>,
    /// 本地 IPC 端点；省略时使用默认端点并在需要时拉起 Core。
    #[arg(long, env = ENV_ENDPOINT, value_name = "ENDPOINT")]
    pub endpoint: Option<String>,
    /// 可选的 Core 可执行文件路径。
    #[arg(long, env = ENV_CORE_BIN, value_name = "PATH")]
    pub core_bin: Option<PathBuf>,
    /// 可选的默认模型覆盖（传给自启 Core）。
    #[arg(long, env = ENV_MODEL, value_name = "MODEL")]
    pub model: Option<String>,
    /// 可选的 Provider base URL 覆盖（传给自启 Core）。
    #[arg(long, env = ENV_BASE_URL, value_name = "URL")]
    pub base_url: Option<String>,
    /// 可选的 Core 认证 Token（默认每次启动随机生成）。
    #[arg(long, env = ENV_TOKEN, hide_env_values = true, value_name = "TOKEN")]
    pub token: Option<String>,
    /// 稳定的客户端标识（controller 租约归属，默认随机）。
    #[arg(long, value_name = "CLIENT_ID")]
    pub client_id: Option<String>,
    /// 界面语言：zh-CN（默认）或 en-US。
    #[arg(long, value_name = "LANG")]
    pub lang: Option<String>,
    /// 主题：dark（默认）或 light。
    #[arg(long, value_name = "THEME")]
    pub theme: Option<String>,
    /// 附加授权工作目录（可重复，规范化后合并到会话）。
    #[arg(long = "add-dir", value_name = "PATH")]
    pub additional_dirs: Vec<PathBuf>,
    /// 使用内联视口，把已定稿转录写入终端原生 scrollback（不进入 alternate screen）。
    #[arg(long)]
    pub inline: bool,
}
