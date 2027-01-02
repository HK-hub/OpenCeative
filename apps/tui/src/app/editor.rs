//! 外部编辑器集成：`/editor` 用 `$VISUAL` / `$EDITOR` 编辑当前输入草稿。
//!
//! 阻塞调用方（终端挂起与恢复）由主循环负责，本模块只做命令解析与临时文件读写。

use std::path::PathBuf;
use std::process::Command;

use super::effect::Effect;
use super::effect_extra::EffectExt;
use super::state::AppState;

/// 编辑器环境变量优先级：`VISUAL` 优先于 `EDITOR`。
const EDITOR_ENV_VARS: [&str; 2] = ["VISUAL", "EDITOR"];
/// Windows 未配置环境变量时的回退编辑器。
#[cfg(windows)]
const FALLBACK_EDITOR: &[&str] = &["notepad"];
/// Unix 未配置环境变量时的回退编辑器。
#[cfg(not(windows))]
const FALLBACK_EDITOR: &[&str] = &["vi"];
/// 临时草稿文件前缀。
const TEMP_FILE_PREFIX: &str = "opencreative-composer";
/// 临时草稿文件扩展名（便于编辑器启用 Markdown 语法）。
const TEMP_FILE_EXT: &str = "md";

/// `/editor` 命令：把当前输入交给外部编辑器（终端挂起/恢复由主循环处理）。
pub fn open_editor(state: &AppState) -> Vec<Effect> {
    vec![Effect::Extra(EffectExt::OpenEditor {
        initial: state.composer.text.clone(),
    })]
}

/// 解析编辑器 argv：`VISUAL` → `EDITOR` → 平台默认。
pub fn resolve_editor() -> Vec<String> {
    for key in EDITOR_ENV_VARS {
        if let Ok(value) = std::env::var(key) {
            let parts = split_command(&value);
            if !parts.is_empty() {
                return parts;
            }
        }
    }
    FALLBACK_EDITOR
        .iter()
        .map(|item| (*item).to_owned())
        .collect()
}

/// 把命令字符串拆为 argv；支持单引号与双引号包裹含空格的参数。
pub fn split_command(raw: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut has_token = false;
    for ch in raw.chars() {
        match quote {
            Some(active) if ch == active => quote = None,
            Some(_) => current.push(ch),
            None if ch == '\'' || ch == '"' => {
                quote = Some(ch);
                has_token = true;
            }
            None if ch.is_whitespace() => {
                if has_token || !current.is_empty() {
                    parts.push(std::mem::take(&mut current));
                    has_token = false;
                }
            }
            None => {
                current.push(ch);
                has_token = true;
            }
        }
    }
    if has_token || !current.is_empty() {
        parts.push(current);
    }
    parts
}

/// 在临时文件中打开编辑器并返回编辑后的内容（阻塞调用）。
pub fn edit_in_editor(initial: &str) -> Result<String, String> {
    let parts = resolve_editor();
    let Some((program, args)) = parts.split_first() else {
        return Err("未配置外部编辑器（VISUAL/EDITOR）".to_owned());
    };
    let path = draft_path();
    std::fs::write(&path, initial).map_err(|error| format!("写入临时草稿失败：{error}"))?;
    let status = Command::new(program)
        .args(args)
        .arg(&path)
        .status()
        .map_err(|error| format!("启动编辑器失败：{error}"))?;
    let content =
        std::fs::read_to_string(&path).map_err(|error| format!("读取临时草稿失败：{error}"))?;
    let _ = std::fs::remove_file(&path);
    if !status.success() {
        return Err(format!("编辑器异常退出：{:?}", status.code()));
    }
    Ok(content)
}

/// 生成唯一临时草稿路径（进程号 + 纳秒时间戳）。
fn draft_path() -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or_default();
    std::env::temp_dir().join(format!(
        "{TEMP_FILE_PREFIX}-{}-{nanos}.{TEMP_FILE_EXT}",
        std::process::id()
    ))
}
