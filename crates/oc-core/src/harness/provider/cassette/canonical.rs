//! Cassette 请求规范化：录制与回放共用同一规则，消除工作区路径等环境相关字段。
//!
//! 默认的恒等规范化器保持严格逐字段比较；评测回放使用路径替换规范化器，把
//! 临时工作区绝对路径与运行环境日期替换为占位符，使同一 cassette 可在不同
//! 目录/机器/日期复现。

use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use crate::harness::provider::ChatRequest;

/// 工作区路径占位符。
pub const WORKSPACE_PLACEHOLDER: &str = "{{workspace}}";
/// 运行环境日期占位符。
pub const DATE_PLACEHOLDER: &str = "{{date}}";
/// 运行环境平台占位符。
pub const PLATFORM_PLACEHOLDER: &str = "{{platform}}";
/// 终端 shell 占位符。
pub const SHELL_PLACEHOLDER: &str = "{{shell}}";
/// 系统提示中的环境日期行；录制时写入占位符，回放时把实际日期归一化。
static ENVIRONMENT_DATE_PATTERN: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(当前 UTC 日期：|Today's date is )\d{4}-\d{2}-\d{2}").ok());
/// 环境平台行：仅替换系统提示环境区块中的平台值，不影响普通对话文本。
static ENVIRONMENT_PLATFORM_PATTERN: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(- 操作系统：|平台：)(windows|macos|linux)").ok());
/// 终端 shell 行：不同平台默认 shell 不同，归一化为占位符。
static ENVIRONMENT_SHELL_PATTERN: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"- 终端 shell：[^\r\n]+").ok());

/// Cassette 请求规范化端口。
pub trait CassetteRequestCanonicalizer: Send + Sync {
    /// 返回规范化后的请求；录制时用于保存，回放时用于比较。
    fn canonicalize(&self, request: ChatRequest) -> ChatRequest;
}

/// 恒等规范化器：保持请求逐字段不变（默认行为）。
#[derive(Debug, Default, Clone, Copy)]
pub struct IdentityCanonicalizer;

impl CassetteRequestCanonicalizer for IdentityCanonicalizer {
    fn canonicalize(&self, request: ChatRequest) -> ChatRequest {
        request
    }
}

/// 路径替换规范化器：把请求文本中的路径替换为 [`WORKSPACE_PLACEHOLDER`]。
#[derive(Debug, Clone)]
pub struct PathSubstitutionCanonicalizer {
    variants: Vec<String>,
}

impl PathSubstitutionCanonicalizer {
    /// 以工作区目录构造；同时替换原始路径与正斜杠变体。
    pub fn for_workspace(workspace: &Path) -> Self {
        let raw = workspace.to_string_lossy().into_owned();
        let mut variants = path_variants(&raw);
        // Windows 会话工作区会经 `canonicalize` 带上 `\\?\` 前缀；纳入规范路径
        // 可避免部分替换留下前缀差异，回放路径同样处理。
        if let Ok(canonical) = std::fs::canonicalize(workspace) {
            variants.extend(path_variants(&canonical.to_string_lossy()));
        }
        Self {
            variants: normalize_variants(variants),
        }
    }

    /// 以单个路径文本构造；空路径或根路径退化为恒等规范化。
    pub fn new(path: impl Into<String>) -> Self {
        let raw = path.into();
        Self {
            variants: normalize_variants(path_variants(&raw)),
        }
    }
}

impl CassetteRequestCanonicalizer for PathSubstitutionCanonicalizer {
    fn canonicalize(&self, request: ChatRequest) -> ChatRequest {
        let Ok(mut value) = serde_json::to_value(&request) else {
            return request;
        };
        replace_in_value(&mut value, &self.variants);
        // ChatRequest 与 Value 之间是无损往返；解析失败时保守返回原请求而非 panic。
        let mut canonical: ChatRequest = serde_json::from_value(value).unwrap_or(request);
        // Prompt Cache 路由键是规范化前系统提示词（含工作区路径）的哈希，
        // 跨路径必然不同；清除派生键只保留 `stable_prefix` 语义参与比较。
        if let Some(plan) = canonical.prompt_cache.as_mut() {
            plan.key = None;
        }
        canonical
    }
}

fn path_variants(raw: &str) -> Vec<String> {
    let trimmed = raw.trim_end_matches(['/', '\\']);
    let mut variants = Vec::new();
    if trimmed.is_empty() {
        return variants;
    }
    variants.push(trimmed.to_owned());
    let forward = trimmed.replace('\\', "/");
    if forward != trimmed {
        variants.push(forward);
    }
    variants
}

fn normalize_variants(mut variants: Vec<String>) -> Vec<String> {
    variants.sort_by(|left, right| right.len().cmp(&left.len()).then_with(|| left.cmp(right)));
    variants.dedup();
    variants
}

fn replace_in_value(value: &mut Value, variants: &[String]) {
    match value {
        Value::String(text) => {
            if text.contains("\r\n") {
                *text = text.replace("\r\n", "\n");
            }
            for variant in variants {
                if text.contains(variant.as_str()) {
                    *text = text.replace(variant.as_str(), WORKSPACE_PLACEHOLDER);
                }
            }
            normalize_environment_date(text);
            normalize_environment_platform(text);
            normalize_environment_shell(text);
        }
        Value::Array(items) => {
            for item in items {
                replace_in_value(item, variants);
            }
        }
        Value::Object(map) => {
            for item in map.values_mut() {
                replace_in_value(item, variants);
            }
        }
        _ => {}
    }
}

fn normalize_environment_date(text: &mut String) {
    let Some(pattern) = ENVIRONMENT_DATE_PATTERN.as_ref() else {
        return;
    };
    if !pattern.is_match(text) {
        return;
    }
    let replaced = pattern.replace_all(text, |captures: &regex::Captures<'_>| {
        format!("{}{}", &captures[1], DATE_PLACEHOLDER)
    });
    *text = replaced.into_owned();
}

fn normalize_environment_platform(text: &mut String) {
    let Some(pattern) = ENVIRONMENT_PLATFORM_PATTERN.as_ref() else {
        return;
    };
    if !pattern.is_match(text) {
        return;
    }
    let replaced = pattern.replace_all(text, |captures: &regex::Captures<'_>| {
        format!("{}{}", &captures[1], PLATFORM_PLACEHOLDER)
    });
    *text = replaced.into_owned();
}

fn normalize_environment_shell(text: &mut String) {
    let Some(pattern) = ENVIRONMENT_SHELL_PATTERN.as_ref() else {
        return;
    };
    if !pattern.is_match(text) {
        return;
    }
    let replaced = pattern.replace_all(text, |_captures: &regex::Captures<'_>| {
        format!("- 终端 shell：{SHELL_PLACEHOLDER}")
    });
    *text = replaced.into_owned();
}
