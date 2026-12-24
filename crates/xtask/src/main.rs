//! 仓库级跨语言自动化任务入口。
//!
//! 当前提供协议 schema 生成/漂移检查，以及串联 Rust 格式、lint 与测试的
//! `check` 命令。后续前端与发布检查在此扩展，避免在多个脚本中复制命令。

#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use anyhow::{Context, Result, bail};

const SCHEMA_RELATIVE_PATH: &str = "packages/protocol/schema/protocol.schema.json";
const USAGE_MESSAGE: &str = "用法：cargo xtask <schema | schema --check | check>";
const SCHEMA_DRIFT_MESSAGE: &str =
    "协议 schema 与 Rust 定义不一致，请运行 `cargo xtask schema` 并提交生成物";
const CHECK_COMMANDS: [&[&str]; 4] = [
    &["cargo", "fmt", "--all", "--", "--check"],
    &[
        "cargo",
        "clippy",
        "--workspace",
        "--all-targets",
        "--",
        "-D",
        "warnings",
    ],
    &["cargo", "test", "--workspace"],
    &["cargo", "doc", "--workspace", "--no-deps"],
];

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("xtask 失败：{error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<()> {
    let arguments: Vec<String> = env::args().skip(1).collect();
    match arguments.as_slice() {
        [command] if command == "schema" => write_schema(),
        [command, flag] if command == "schema" && flag == "--check" => check_schema(),
        [command] if command == "check" => run_checks(),
        _ => bail!(USAGE_MESSAGE),
    }
}

fn project_root() -> Result<PathBuf> {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest_dir
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .context("无法定位仓库根目录")
}

fn schema_path() -> Result<PathBuf> {
    Ok(project_root()?.join(SCHEMA_RELATIVE_PATH))
}

fn render_schema() -> Result<String> {
    let bundle = oc_protocol::schema_bundle().context("无法生成协议 schema")?;
    let mut rendered = serde_json::to_string_pretty(&bundle).context("无法序列化协议 schema")?;
    rendered.push('\n');
    Ok(rendered)
}

fn write_schema() -> Result<()> {
    let path = schema_path()?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).context("无法创建 schema 输出目录")?;
    }
    fs::write(&path, render_schema()?).context("无法写入协议 schema")?;
    println!("已生成协议 schema：{}", path.display());
    Ok(())
}

fn check_schema() -> Result<()> {
    let path = schema_path()?;
    let actual = fs::read_to_string(&path)
        .with_context(|| format!("缺少协议 schema：{}", path.display()))?;
    let expected = render_schema()?;
    if actual != expected {
        bail!(SCHEMA_DRIFT_MESSAGE);
    }
    Ok(())
}

fn run_checks() -> Result<()> {
    check_schema().context("协议 schema 检查失败")?;
    for command in CHECK_COMMANDS {
        let Some((program, arguments)) = command.split_first() else {
            continue;
        };
        println!("执行：{} {}", program, arguments.join(" "));
        let status = Command::new(program)
            .args(arguments)
            .status()
            .with_context(|| format!("无法启动命令：{program}"))?;
        if !status.success() {
            bail!("命令失败：{} {}", program, arguments.join(" "));
        }
    }
    Ok(())
}
