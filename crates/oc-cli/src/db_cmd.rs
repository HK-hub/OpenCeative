//! 数据库维护子命令：一致性备份导出。

use std::path::PathBuf;

use clap::{Args, Subcommand};
use oc_core::SqliteDatabase;

const BACKUP_DONE_PREFIX: &str = "数据库备份完成：";

/// `db` 子命令参数。
#[derive(Debug, Args)]
pub struct DbArgs {
    /// 子命令。
    #[command(subcommand)]
    pub command: DbCommand,
}

/// 数据库维护动作。
#[derive(Debug, Subcommand)]
pub enum DbCommand {
    /// 使用 VACUUM INTO 导出 SQLite 一致性备份（目标必须不存在）。
    Backup {
        /// 源 SQLite 数据库文件路径。
        #[arg(long, value_name = "PATH")]
        database: PathBuf,
        /// 备份输出文件路径。
        #[arg(long, value_name = "PATH")]
        output: PathBuf,
    },
}

/// 执行数据库维护命令。
pub async fn run(args: DbArgs) -> Result<(), Box<dyn std::error::Error>> {
    match args.command {
        DbCommand::Backup { database, output } => {
            let db = SqliteDatabase::open(&database).await?;
            db.backup_to(&output).await?;
            eprintln!("{BACKUP_DONE_PREFIX}{}", output.display());
            Ok(())
        }
    }
}
