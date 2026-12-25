//! 工具注册表与首批本地 code 工具。
//!
//! 所有文件工具都先把输入路径解析到会话工作区内，拒绝 `..` 逃逸与
//! 符号链接越界；命令工具不经过 shell 解析，避免字符串拼接注入。

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::future::Future;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, RwLock};

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tokio::sync::watch;

use crate::harness::execution::{
    ExecutionEnvironment, ExecutionEnvironmentError, ExecutionRequest,
};
use crate::harness::provider::ToolDefinition;
use crate::harness::settings::HarnessSettings;

const TRUNCATED_SUFFIX: &str = "\n...[输出已截断]";
const DEFAULT_DIRECTORY: &str = ".";
const LIST_DIR_SUFFIX: &str = "/";
const TODO_WRITE_HEADER: &str = "已更新待办事项：\n";

/// 工具执行返回的 boxed future。
pub type ToolFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 工具执行结果；错误文本会作为工具消息回传给模型。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolOutput {
    /// 返回给模型的内容或错误说明。
    pub content: String,
    /// 是否表示工具级失败。
    pub is_error: bool,
}

/// 工具执行错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ToolError {
    /// 参数不符合工具 schema。
    #[error("工具参数无效：{0}")]
    InvalidArguments(String),
    /// 路径逃逸出会话工作区。
    #[error("路径超出工作区范围：{0}")]
    PathOutsideWorkspace(String),
    /// 目标路径不是普通文件。
    #[error("目标不是普通文件：{0}")]
    NotAFile(String),
    /// 目标路径是目录。
    #[error("目标是目录：{0}")]
    IsDirectory(String),
    /// 文件系统操作失败。
    #[error("文件系统错误：{0}")]
    Io(String),
    /// 命令执行超时。
    #[error("命令执行超时（{0}ms）")]
    Timeout(u64),
    /// 执行被取消信号中止。
    #[error("工具执行已取消")]
    Cancelled,
    /// 执行环境不可用或执行失败。
    #[error("执行环境错误：{0}")]
    ExecutionEnvironment(String),
    /// MCP 外部工具调用失败。
    #[error("MCP 工具错误：{0}")]
    Mcp(String),
}

/// 工具执行上下文。
#[derive(Clone)]
pub struct ToolContext {
    /// 会话固定的工作目录。
    pub cwd: PathBuf,
    /// Harness 运行设置。
    pub settings: Arc<HarnessSettings>,
    /// 当前 turn 的取消信号。
    pub cancel: watch::Receiver<bool>,
    /// 已解析的执行环境（默认真实环境，可能为沙箱环境）。
    pub execution: Arc<dyn ExecutionEnvironment>,
}

impl ToolContext {
    /// 创建工具上下文并规范化工作目录。
    pub fn new(
        cwd: impl AsRef<Path>,
        settings: Arc<HarnessSettings>,
        cancel: watch::Receiver<bool>,
        execution: Arc<dyn ExecutionEnvironment>,
    ) -> Result<Self, ToolError> {
        let cwd = fs::canonicalize(cwd).map_err(|error| ToolError::Io(error.to_string()))?;
        if !cwd.is_dir() {
            return Err(ToolError::IsDirectory(cwd.to_string_lossy().into_owned()));
        }
        Ok(Self {
            cwd,
            settings,
            cancel,
            execution,
        })
    }
}

/// 工具能力声明，供调度器与策略决定并发/权限。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ToolCapabilities {
    /// 是否只读。
    pub read_only: bool,
    /// 是否修改工作区。
    pub mutating: bool,
    /// 是否访问网络。
    pub network: bool,
    /// 是否启动进程。
    pub process: bool,
}

/// 工具的完整声明。
#[derive(Debug, Clone, PartialEq)]
pub struct ToolSpec {
    /// 工具名称。
    pub name: String,
    /// 用途描述。
    pub description: String,
    /// 参数 JSON Schema。
    pub parameters: Value,
    /// 默认风险等级。
    pub risk: ApprovalRisk,
    /// 能力声明。
    pub capabilities: ToolCapabilities,
}

/// 可执行工具接口。
pub trait Tool: Send + Sync {
    /// 工具唯一名称。
    fn name(&self) -> &str;
    /// 给模型阅读的工具描述。
    fn description(&self) -> &str;
    /// 参数 JSON Schema。
    fn parameters_schema(&self) -> Value;
    /// 默认风险等级。
    fn risk(&self) -> ApprovalRisk;
    /// 工具能力声明；默认按风险推断。
    fn capabilities(&self) -> ToolCapabilities {
        match self.risk() {
            ApprovalRisk::Low => ToolCapabilities {
                read_only: true,
                ..ToolCapabilities::default()
            },
            ApprovalRisk::Medium | ApprovalRisk::High => ToolCapabilities {
                mutating: true,
                ..ToolCapabilities::default()
            },
        }
    }
    /// 汇总后的工具声明。
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: self.name().to_owned(),
            description: self.description().to_owned(),
            parameters: self.parameters_schema(),
            risk: self.risk(),
            capabilities: self.capabilities(),
        }
    }
    /// 执行工具。
    fn execute<'a>(
        &'a self,
        context: &'a ToolContext,
        arguments: Value,
    ) -> ToolFuture<'a, Result<ToolOutput, ToolError>>;
}

/// 工具注册表端口。
pub trait ToolRegistry: Send + Sync {
    /// 注册或替换工具。
    fn register(&self, tool: Arc<dyn Tool>);
    /// 按名称解析工具。
    fn get(&self, name: &str) -> Option<Arc<dyn Tool>>;
    /// 返回按名称排序的工具声明。
    fn definitions(&self) -> Vec<ToolDefinition>;
    /// 返回按名称排序的完整工具规格。
    fn specs(&self) -> Vec<ToolSpec>;
    /// 返回已注册工具名称。
    fn names(&self) -> Vec<String>;
}

/// 内存工具注册表实现。
#[derive(Clone, Default)]
pub struct InMemoryToolRegistry {
    tools: Arc<RwLock<BTreeMap<String, Arc<dyn Tool>>>>,
}

impl InMemoryToolRegistry {
    /// 创建空注册表。
    pub fn new() -> Self {
        Self::default()
    }

    /// 注册首批 code 模式本地工具。
    pub fn builtin_code() -> Self {
        let registry = Self::new();
        for tool in [
            Arc::new(ReadFileTool) as Arc<dyn Tool>,
            Arc::new(WriteFileTool),
            Arc::new(EditFileTool),
            Arc::new(DeleteFileTool),
            Arc::new(MoveFileTool),
            Arc::new(ListDirTool),
            Arc::new(GlobTool),
            Arc::new(GrepTool),
            Arc::new(RunCommandTool),
            Arc::new(TodoWriteTool),
        ] {
            ToolRegistry::register(&registry, tool);
        }
        registry
    }

    /// 以链式方式追加一个工具。
    pub fn with_tool(self, tool: Arc<dyn Tool>) -> Self {
        ToolRegistry::register(&self, tool);
        self
    }
}

impl ToolRegistry for InMemoryToolRegistry {
    fn register(&self, tool: Arc<dyn Tool>) {
        self.tools
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(tool.name().to_owned(), tool);
    }

    fn get(&self, name: &str) -> Option<Arc<dyn Tool>> {
        self.tools
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(name)
            .cloned()
    }

    fn definitions(&self) -> Vec<ToolDefinition> {
        self.tools
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .values()
            .map(|tool| ToolDefinition {
                name: tool.name().to_owned(),
                description: tool.description().to_owned(),
                parameters: tool.parameters_schema(),
            })
            .collect()
    }

    fn specs(&self) -> Vec<ToolSpec> {
        self.tools
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .values()
            .map(|tool| tool.spec())
            .collect()
    }

    fn names(&self) -> Vec<String> {
        self.tools
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .keys()
            .cloned()
            .collect()
    }
}

fn parse_arguments<T: DeserializeOwned>(arguments: Value) -> Result<T, ToolError> {
    serde_json::from_value(arguments)
        .map_err(|error| ToolError::InvalidArguments(error.to_string()))
}

fn truncate_output(mut content: String, max_chars: usize) -> String {
    if content.chars().count() <= max_chars {
        return content;
    }
    let mut truncated: String = content.chars().take(max_chars).collect();
    truncated.push_str(TRUNCATED_SUFFIX);
    content = truncated;
    content
}

fn resolve_workspace_path(cwd: &Path, raw: &str) -> Result<PathBuf, ToolError> {
    let raw_path = Path::new(raw);
    // 直接拒绝 `..` 组件，配合逐级规范化 root 前缀，避免符号链接/相对路径逃逸。
    if raw_path
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(ToolError::PathOutsideWorkspace(raw.to_owned()));
    }

    let canonical_cwd = fs::canonicalize(cwd).map_err(|error| ToolError::Io(error.to_string()))?;
    let candidate = if raw_path.is_absolute() {
        raw_path.to_path_buf()
    } else {
        canonical_cwd.join(raw_path)
    };

    let mut missing: Vec<OsString> = Vec::new();
    let mut current = candidate;
    loop {
        match fs::canonicalize(&current) {
            Ok(mut resolved) => {
                if !resolved.starts_with(&canonical_cwd) {
                    return Err(ToolError::PathOutsideWorkspace(raw.to_owned()));
                }
                for part in missing.iter().rev() {
                    resolved.push(part);
                }
                if !resolved.starts_with(&canonical_cwd) {
                    return Err(ToolError::PathOutsideWorkspace(raw.to_owned()));
                }
                return Ok(resolved);
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let Some(name) = current.file_name() else {
                    return Err(ToolError::PathOutsideWorkspace(raw.to_owned()));
                };
                missing.push(name.to_os_string());
                let Some(parent) = current.parent() else {
                    return Err(ToolError::PathOutsideWorkspace(raw.to_owned()));
                };
                current = parent.to_path_buf();
            }
            Err(error) => return Err(ToolError::Io(error.to_string())),
        }
    }
}

fn check_cancelled(cancel: &watch::Receiver<bool>) -> Result<(), ToolError> {
    if *cancel.borrow() {
        Err(ToolError::Cancelled)
    } else {
        Ok(())
    }
}

#[derive(Debug, Deserialize)]
struct ReadFileArgs {
    path: String,
}

struct ReadFileTool;

impl Tool for ReadFileTool {
    fn name(&self) -> &'static str {
        tool_names::READ_FILE
    }

    fn description(&self) -> &'static str {
        "读取工作区内的文本文件；超出大小上限时截断并标记。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": {"type": "string", "description": "相对或工作区内绝对路径"}
            },
            "required": ["path"],
            "additionalProperties": false
        })
    }

    fn risk(&self) -> ApprovalRisk {
        ApprovalRisk::Low
    }

    fn execute<'a>(
        &'a self,
        context: &'a ToolContext,
        arguments: Value,
    ) -> ToolFuture<'a, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            check_cancelled(&context.cancel)?;
            let args: ReadFileArgs = parse_arguments(arguments)?;
            let path = resolve_workspace_path(&context.cwd, &args.path)?;
            if path.is_dir() {
                return Err(ToolError::IsDirectory(args.path));
            }
            let mut file =
                fs::File::open(&path).map_err(|error| ToolError::Io(error.to_string()))?;
            let limit = context.settings.max_file_read_bytes;
            let mut bytes = Vec::new();
            file.by_ref()
                .take(limit.saturating_add(1) as u64)
                .read_to_end(&mut bytes)
                .map_err(|error| ToolError::Io(error.to_string()))?;
            let truncated = bytes.len() > limit;
            if truncated {
                bytes.truncate(limit);
            }
            let mut content = String::from_utf8_lossy(&bytes).into_owned();
            if truncated {
                content.push_str(TRUNCATED_SUFFIX);
            }
            Ok(ToolOutput {
                content,
                is_error: false,
            })
        })
    }
}

#[derive(Debug, Deserialize)]
struct WriteFileArgs {
    path: String,
    content: String,
}

struct WriteFileTool;

impl Tool for WriteFileTool {
    fn name(&self) -> &'static str {
        tool_names::WRITE_FILE
    }

    fn description(&self) -> &'static str {
        "在工作区内创建或覆盖文件。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": {"type": "string", "description": "目标文件路径"},
                "content": {"type": "string", "description": "完整文件内容"}
            },
            "required": ["path", "content"],
            "additionalProperties": false
        })
    }

    fn risk(&self) -> ApprovalRisk {
        ApprovalRisk::Medium
    }

    fn execute<'a>(
        &'a self,
        context: &'a ToolContext,
        arguments: Value,
    ) -> ToolFuture<'a, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            check_cancelled(&context.cancel)?;
            let args: WriteFileArgs = parse_arguments(arguments)?;
            let path = resolve_workspace_path(&context.cwd, &args.path)?;
            if path.is_dir() {
                return Err(ToolError::IsDirectory(args.path));
            }
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).map_err(|error| ToolError::Io(error.to_string()))?;
            }
            fs::write(&path, args.content.as_bytes())
                .map_err(|error| ToolError::Io(error.to_string()))?;
            Ok(ToolOutput {
                content: format!("已写入 {} 字节：{}", args.content.len(), args.path),
                is_error: false,
            })
        })
    }
}

#[derive(Debug, Deserialize)]
struct EditFileArgs {
    path: String,
    old_string: String,
    new_string: String,
    #[serde(default)]
    replace_all: bool,
}

struct EditFileTool;

impl Tool for EditFileTool {
    fn name(&self) -> &'static str {
        tool_names::EDIT_FILE
    }

    fn description(&self) -> &'static str {
        "在工作区内按精确文本替换修改现有文件。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": {"type": "string", "description": "目标文件路径"},
                "old_string": {"type": "string", "description": "要替换的精确文本"},
                "new_string": {"type": "string", "description": "替换后的文本"},
                "replace_all": {"type": "boolean", "description": "是否替换全部匹配"}
            },
            "required": ["path", "old_string", "new_string"],
            "additionalProperties": false
        })
    }

    fn risk(&self) -> ApprovalRisk {
        ApprovalRisk::Medium
    }

    fn execute<'a>(
        &'a self,
        context: &'a ToolContext,
        arguments: Value,
    ) -> ToolFuture<'a, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            check_cancelled(&context.cancel)?;
            let args: EditFileArgs = parse_arguments(arguments)?;
            if args.old_string.is_empty() {
                return Err(ToolError::InvalidArguments(
                    "old_string 不能为空".to_owned(),
                ));
            }
            let path = resolve_workspace_path(&context.cwd, &args.path)?;
            if path.is_dir() {
                return Err(ToolError::IsDirectory(args.path));
            }
            let content =
                fs::read_to_string(&path).map_err(|error| ToolError::Io(error.to_string()))?;
            let matches = content.matches(&args.old_string).count();
            if matches == 0 {
                return Err(ToolError::InvalidArguments(format!(
                    "文件中未找到待替换文本：{}",
                    args.path
                )));
            }
            let updated = if args.replace_all {
                content.replace(&args.old_string, &args.new_string)
            } else {
                content.replacen(&args.old_string, &args.new_string, 1)
            };
            fs::write(&path, updated.as_bytes())
                .map_err(|error| ToolError::Io(error.to_string()))?;
            let replaced = if args.replace_all { matches } else { 1 };
            Ok(ToolOutput {
                content: format!("已替换 {replaced} 处文本：{}", args.path),
                is_error: false,
            })
        })
    }
}

#[derive(Debug, Deserialize)]
struct PathArgs {
    path: String,
}

struct DeleteFileTool;

impl Tool for DeleteFileTool {
    fn name(&self) -> &'static str {
        tool_names::DELETE_FILE
    }

    fn description(&self) -> &'static str {
        "删除工作区内的单个文件，不删除目录。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {"path": {"type": "string", "description": "目标文件路径"}},
            "required": ["path"],
            "additionalProperties": false
        })
    }

    fn risk(&self) -> ApprovalRisk {
        ApprovalRisk::High
    }

    fn capabilities(&self) -> ToolCapabilities {
        ToolCapabilities {
            read_only: false,
            mutating: true,
            network: false,
            process: true,
        }
    }

    fn execute<'a>(
        &'a self,
        context: &'a ToolContext,
        arguments: Value,
    ) -> ToolFuture<'a, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            check_cancelled(&context.cancel)?;
            let args: PathArgs = parse_arguments(arguments)?;
            let path = resolve_workspace_path(&context.cwd, &args.path)?;
            if !path.exists() {
                return Err(ToolError::Io(format!("文件不存在：{}", args.path)));
            }
            if path.is_dir() {
                return Err(ToolError::IsDirectory(args.path));
            }
            fs::remove_file(&path).map_err(|error| ToolError::Io(error.to_string()))?;
            Ok(ToolOutput {
                content: format!("已删除文件：{}", args.path),
                is_error: false,
            })
        })
    }
}

#[derive(Debug, Deserialize)]
struct MoveFileArgs {
    from: String,
    to: String,
}

struct MoveFileTool;

impl Tool for MoveFileTool {
    fn name(&self) -> &'static str {
        tool_names::MOVE_FILE
    }

    fn description(&self) -> &'static str {
        "在工作区内移动或重命名文件。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "from": {"type": "string", "description": "源文件路径"},
                "to": {"type": "string", "description": "目标文件路径"}
            },
            "required": ["from", "to"],
            "additionalProperties": false
        })
    }

    fn risk(&self) -> ApprovalRisk {
        ApprovalRisk::Medium
    }

    fn execute<'a>(
        &'a self,
        context: &'a ToolContext,
        arguments: Value,
    ) -> ToolFuture<'a, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            check_cancelled(&context.cancel)?;
            let args: MoveFileArgs = parse_arguments(arguments)?;
            let from = resolve_workspace_path(&context.cwd, &args.from)?;
            let to = resolve_workspace_path(&context.cwd, &args.to)?;
            if !from.exists() {
                return Err(ToolError::Io(format!("源文件不存在：{}", args.from)));
            }
            if !from.is_file() {
                return Err(ToolError::NotAFile(args.from));
            }
            if to.exists() {
                return Err(ToolError::InvalidArguments(format!(
                    "目标已存在：{}",
                    args.to
                )));
            }
            if let Some(parent) = to.parent() {
                fs::create_dir_all(parent).map_err(|error| ToolError::Io(error.to_string()))?;
            }
            fs::rename(&from, &to).map_err(|error| ToolError::Io(error.to_string()))?;
            Ok(ToolOutput {
                content: format!("已移动：{} -> {}", args.from, args.to),
                is_error: false,
            })
        })
    }
}

#[derive(Debug, Deserialize)]
struct ListDirArgs {
    #[serde(default)]
    path: Option<String>,
}

struct ListDirTool;

impl Tool for ListDirTool {
    fn name(&self) -> &'static str {
        tool_names::LIST_DIR
    }

    fn description(&self) -> &'static str {
        "列出工作区目录内容，目录项以 / 结尾。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {"path": {"type": "string", "description": "目录路径，默认工作区根目录"}},
            "additionalProperties": false
        })
    }

    fn risk(&self) -> ApprovalRisk {
        ApprovalRisk::Low
    }

    fn execute<'a>(
        &'a self,
        context: &'a ToolContext,
        arguments: Value,
    ) -> ToolFuture<'a, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            check_cancelled(&context.cancel)?;
            let args: ListDirArgs = parse_arguments(arguments)?;
            let raw = args.path.as_deref().unwrap_or(DEFAULT_DIRECTORY);
            let path = resolve_workspace_path(&context.cwd, raw)?;
            if !path.is_dir() {
                return Err(ToolError::NotAFile(raw.to_owned()));
            }
            let mut entries = Vec::new();
            for entry in fs::read_dir(&path).map_err(|error| ToolError::Io(error.to_string()))? {
                let entry = entry.map_err(|error| ToolError::Io(error.to_string()))?;
                let mut name = entry.file_name().to_string_lossy().into_owned();
                if entry
                    .file_type()
                    .map_err(|error| ToolError::Io(error.to_string()))?
                    .is_dir()
                {
                    name.push_str(LIST_DIR_SUFFIX);
                }
                entries.push(name);
            }
            entries.sort();
            let limit = context.settings.max_list_entries;
            let truncated = entries.len() > limit;
            entries.truncate(limit);
            let mut content = entries.join("\n");
            if truncated {
                content.push_str(TRUNCATED_SUFFIX);
            }
            Ok(ToolOutput {
                content,
                is_error: false,
            })
        })
    }
}

#[derive(Debug, Deserialize)]
struct GlobArgs {
    pattern: String,
    #[serde(default)]
    path: Option<String>,
}

struct GlobTool;

impl Tool for GlobTool {
    fn name(&self) -> &'static str {
        tool_names::GLOB
    }

    fn description(&self) -> &'static str {
        "按 glob 模式匹配工作区文件路径（支持 *、? 与 **）。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "pattern": {"type": "string", "description": "glob 模式，如 src/**/*.rs"},
                "path": {"type": "string", "description": "可选工作区子目录，默认根目录"}
            },
            "required": ["pattern"],
            "additionalProperties": false
        })
    }

    fn risk(&self) -> ApprovalRisk {
        ApprovalRisk::Low
    }

    fn execute<'a>(
        &'a self,
        context: &'a ToolContext,
        arguments: Value,
    ) -> ToolFuture<'a, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            check_cancelled(&context.cancel)?;
            let args: GlobArgs = parse_arguments(arguments)?;
            if args.pattern.trim().is_empty() {
                return Err(ToolError::InvalidArguments("pattern 不能为空".to_owned()));
            }
            let raw = args.path.as_deref().unwrap_or(DEFAULT_DIRECTORY);
            let base = resolve_workspace_path(&context.cwd, raw)?;
            if !base.is_dir() {
                return Err(ToolError::NotAFile(raw.to_owned()));
            }
            let limit = context.settings.max_list_entries;
            let files = collect_workspace_files(&base, limit, &context.cancel)?;
            let mut matched: Vec<String> = files
                .into_iter()
                .filter(|relative| glob_match(&args.pattern, relative))
                .collect();
            matched.sort();
            let truncated = matched.len() > limit;
            matched.truncate(limit);
            let mut content = if matched.is_empty() {
                "未匹配到文件".to_owned()
            } else {
                matched.join("\n")
            };
            if truncated {
                content.push_str(TRUNCATED_SUFFIX);
            }
            Ok(ToolOutput {
                content: truncate_output(content, context.settings.max_tool_output_chars),
                is_error: false,
            })
        })
    }
}

#[derive(Debug, Deserialize)]
struct GrepArgs {
    pattern: String,
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    glob: Option<String>,
    #[serde(default)]
    case_sensitive: Option<bool>,
}

struct GrepTool;

impl Tool for GrepTool {
    fn name(&self) -> &'static str {
        tool_names::GREP
    }

    fn description(&self) -> &'static str {
        "在工作区文件中按字面文本检索匹配行，返回 路径:行号: 内容。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "pattern": {"type": "string", "description": "要检索的字面文本"},
                "path": {"type": "string", "description": "可选工作区子目录，默认根目录"},
                "glob": {"type": "string", "description": "可选文件 glob 过滤，如 **/*.rs"},
                "case_sensitive": {"type": "boolean", "description": "是否区分大小写，默认 true"}
            },
            "required": ["pattern"],
            "additionalProperties": false
        })
    }

    fn risk(&self) -> ApprovalRisk {
        ApprovalRisk::Low
    }

    fn execute<'a>(
        &'a self,
        context: &'a ToolContext,
        arguments: Value,
    ) -> ToolFuture<'a, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            check_cancelled(&context.cancel)?;
            let args: GrepArgs = parse_arguments(arguments)?;
            if args.pattern.trim().is_empty() {
                return Err(ToolError::InvalidArguments("pattern 不能为空".to_owned()));
            }
            let raw = args.path.as_deref().unwrap_or(DEFAULT_DIRECTORY);
            let base = resolve_workspace_path(&context.cwd, raw)?;
            if !base.is_dir() {
                return Err(ToolError::NotAFile(raw.to_owned()));
            }
            let case_sensitive = args.case_sensitive.unwrap_or(true);
            let needle = if case_sensitive {
                args.pattern.clone()
            } else {
                args.pattern.to_lowercase()
            };
            let limit = context.settings.max_list_entries;
            let files = collect_workspace_files(&base, limit.saturating_mul(10), &context.cancel)?;
            let mut matches = Vec::new();
            let mut truncated = false;
            'outer: for relative in files {
                if let Some(glob) = &args.glob
                    && !glob_match(glob, &relative)
                {
                    continue;
                }
                check_cancelled(&context.cancel)?;
                let file_path = base.join(&relative);
                let Ok(file) = fs::File::open(&file_path) else {
                    continue;
                };
                let mut bytes = Vec::new();
                if file
                    .take(context.settings.max_file_read_bytes as u64)
                    .read_to_end(&mut bytes)
                    .is_err()
                {
                    continue;
                }
                if bytes.contains(&0) {
                    continue;
                }
                let text = String::from_utf8_lossy(&bytes);
                for (line_index, line) in text.lines().enumerate() {
                    let haystack = if case_sensitive {
                        line.to_owned()
                    } else {
                        line.to_lowercase()
                    };
                    if haystack.contains(&needle) {
                        matches.push(format!(
                            "{}:{}: {}",
                            relative,
                            line_index + 1,
                            line.trim_end()
                        ));
                        if matches.len() >= limit {
                            truncated = true;
                            break 'outer;
                        }
                    }
                }
            }
            let mut content = if matches.is_empty() {
                "未匹配到内容".to_owned()
            } else {
                matches.join("\n")
            };
            if truncated {
                content.push_str(TRUNCATED_SUFFIX);
            }
            Ok(ToolOutput {
                content: truncate_output(content, context.settings.max_tool_output_chars),
                is_error: false,
            })
        })
    }
}

fn collect_workspace_files(
    root: &Path,
    limit: usize,
    cancel: &watch::Receiver<bool>,
) -> Result<Vec<String>, ToolError> {
    let mut files = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(directory) = stack.pop() {
        check_cancelled(cancel)?;
        let entries = fs::read_dir(&directory).map_err(|error| ToolError::Io(error.to_string()))?;
        for entry in entries {
            let entry = entry.map_err(|error| ToolError::Io(error.to_string()))?;
            let file_type = entry
                .file_type()
                .map_err(|error| ToolError::Io(error.to_string()))?;
            if file_type.is_symlink() {
                continue;
            }
            if file_type.is_dir() {
                stack.push(entry.path());
            } else if file_type.is_file() {
                let relative = entry
                    .path()
                    .strip_prefix(root)
                    .map_err(|_| {
                        ToolError::PathOutsideWorkspace(entry.path().to_string_lossy().into_owned())
                    })?
                    .to_string_lossy()
                    .replace('\\', "/");
                files.push(relative);
                if files.len() >= limit {
                    return Ok(files);
                }
            }
        }
    }
    Ok(files)
}

fn glob_match(pattern: &str, path: &str) -> bool {
    let pattern = pattern.replace('\\', "/");
    let path = path.replace('\\', "/");
    let pattern_segments: Vec<&str> = pattern
        .trim_start_matches("./")
        .split('/')
        .filter(|segment| !segment.is_empty())
        .collect();
    let path_segments: Vec<&str> = path
        .split('/')
        .filter(|segment| !segment.is_empty())
        .collect();
    match_glob_segments(&pattern_segments, &path_segments)
}

fn match_glob_segments(pattern: &[&str], path: &[&str]) -> bool {
    let Some(first) = pattern.first() else {
        return path.is_empty();
    };
    if *first == "**" {
        if match_glob_segments(&pattern[1..], path) {
            return true;
        }
        return !path.is_empty() && match_glob_segments(pattern, &path[1..]);
    }
    let Some((path_first, path_rest)) = path.split_first() else {
        return false;
    };
    match_glob_segment(first, path_first) && match_glob_segments(&pattern[1..], path_rest)
}

fn match_glob_segment(pattern: &str, text: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let text: Vec<char> = text.chars().collect();
    match_glob_chars(&pattern, &text)
}

fn match_glob_chars(pattern: &[char], text: &[char]) -> bool {
    let Some((first, rest)) = pattern.split_first() else {
        return text.is_empty();
    };
    match first {
        '*' => {
            match_glob_chars(rest, text)
                || (!text.is_empty() && match_glob_chars(pattern, &text[1..]))
        }
        '?' => !text.is_empty() && match_glob_chars(rest, &text[1..]),
        literal => !text.is_empty() && text[0] == *literal && match_glob_chars(rest, &text[1..]),
    }
}

#[derive(Debug, Deserialize)]
struct RunCommandArgs {
    program: String,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    cwd: Option<String>,
}

struct RunCommandTool;

impl Tool for RunCommandTool {
    fn name(&self) -> &'static str {
        tool_names::RUN_COMMAND
    }

    fn description(&self) -> &'static str {
        "在工作区内直接启动进程（不经过 shell），返回退出码与输出。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "program": {"type": "string", "description": "可执行文件名称或路径"},
                "args": {"type": "array", "items": {"type": "string"}, "description": "命令行参数列表"},
                "cwd": {"type": "string", "description": "可选工作区子目录"}
            },
            "required": ["program"],
            "additionalProperties": false
        })
    }

    fn risk(&self) -> ApprovalRisk {
        ApprovalRisk::High
    }

    fn execute<'a>(
        &'a self,
        context: &'a ToolContext,
        arguments: Value,
    ) -> ToolFuture<'a, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            check_cancelled(&context.cancel)?;
            let args: RunCommandArgs = parse_arguments(arguments)?;
            if args.program.trim().is_empty() {
                return Err(ToolError::InvalidArguments("program 不能为空".to_owned()));
            }
            let cwd = match args.cwd.as_deref() {
                Some(path) => resolve_workspace_path(&context.cwd, path)?,
                None => context.cwd.clone(),
            };
            if !cwd.is_dir() {
                return Err(ToolError::NotAFile(cwd.to_string_lossy().into_owned()));
            }

            let timeout_ms = context.settings.command_timeout_ms;
            let prepared = context
                .execution
                .prepare(ExecutionRequest {
                    program: args.program,
                    args: args.args,
                    cwd,
                    timeout_ms,
                })
                .map_err(map_execution_error)?;
            let handle = context
                .execution
                .spawn(prepared, context.cancel.clone())
                .await
                .map_err(map_execution_error)?;
            let output = handle
                .wait(context.cancel.clone())
                .await
                .map_err(map_execution_error)?;

            let code = output.exit_code;
            let stdout = output.stdout;
            let stderr = output.stderr;
            let raw = format!(
                "exit_code={}\nstdout:\n{}\nstderr:\n{}",
                code.map_or_else(|| "null".to_owned(), |value| value.to_string()),
                stdout,
                stderr
            );
            let content = truncate_output(raw, context.settings.max_tool_output_chars);
            Ok(ToolOutput {
                content,
                is_error: !output.success,
            })
        })
    }
}

fn map_execution_error(error: ExecutionEnvironmentError) -> ToolError {
    match error {
        ExecutionEnvironmentError::Cancelled => ToolError::Cancelled,
        ExecutionEnvironmentError::Timeout(milliseconds) => ToolError::Timeout(milliseconds),
        other => ToolError::ExecutionEnvironment(other.to_string()),
    }
}

#[derive(Debug, Clone, Deserialize)]
struct TodoArgs {
    items: Vec<TodoItem>,
}

#[derive(Debug, Clone, Deserialize)]
struct TodoItem {
    content: String,
    #[serde(default)]
    status: TodoStatus,
}

#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
enum TodoStatus {
    #[default]
    Pending,
    InProgress,
    Completed,
}

struct TodoWriteTool;

impl Tool for TodoWriteTool {
    fn name(&self) -> &'static str {
        tool_names::TODO_WRITE
    }

    fn description(&self) -> &'static str {
        "维护当前会话的任务清单。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "items": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "content": {"type": "string"},
                            "status": {"type": "string", "enum": ["pending", "in_progress", "completed"]}
                        },
                        "required": ["content"],
                        "additionalProperties": false
                    }
                }
            },
            "required": ["items"],
            "additionalProperties": false
        })
    }

    fn risk(&self) -> ApprovalRisk {
        ApprovalRisk::Low
    }

    fn execute<'a>(
        &'a self,
        context: &'a ToolContext,
        arguments: Value,
    ) -> ToolFuture<'a, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            check_cancelled(&context.cancel)?;
            let args: TodoArgs = parse_arguments(arguments)?;
            if args.items.iter().any(|item| item.content.trim().is_empty()) {
                return Err(ToolError::InvalidArguments(
                    "待办事项内容不能为空".to_owned(),
                ));
            }
            let items: Vec<Value> = args
                .items
                .iter()
                .map(|item| {
                    let status = match item.status {
                        TodoStatus::Pending => "pending",
                        TodoStatus::InProgress => "in_progress",
                        TodoStatus::Completed => "completed",
                    };
                    json!({"content": item.content, "status": status})
                })
                .collect();
            let pretty = serde_json::to_string_pretty(&items)
                .map_err(|error| ToolError::Io(error.to_string()))?;
            Ok(ToolOutput {
                content: format!("{TODO_WRITE_HEADER}{pretty}"),
                is_error: false,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::json;

    use super::{
        InMemoryToolRegistry, ToolContext, ToolError, ToolRegistry, resolve_workspace_path,
        tool_names,
    };
    use crate::harness::execution::NativeExecutionEnvironment;
    use crate::harness::settings::HarnessSettings;

    #[test]
    fn registry_contains_expected_builtins() {
        let registry = InMemoryToolRegistry::builtin_code();
        assert!(registry.get(tool_names::READ_FILE).is_some());
        assert!(registry.get(tool_names::RUN_COMMAND).is_some());
        assert!(registry.get(tool_names::TODO_WRITE).is_some());
        assert!(registry.get(tool_names::GLOB).is_some());
        assert!(registry.get(tool_names::GREP).is_some());
        assert_eq!(registry.definitions().len(), 10);
    }

    #[test]
    fn path_resolution_rejects_parent_traversal_and_outside_absolute_paths() {
        let root = std::env::temp_dir().join(format!(
            "opencreative-tool-path-test-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&root).expect("临时目录");
        assert!(matches!(
            resolve_workspace_path(&root, "../escape.txt"),
            Err(ToolError::PathOutsideWorkspace(_))
        ));
        assert!(matches!(
            resolve_workspace_path(&root, "sub/../escape.txt"),
            Err(ToolError::PathOutsideWorkspace(_))
        ));
    }

    #[tokio::test]
    async fn read_file_tool_respects_workspace_and_reads_content() {
        let root = std::env::temp_dir().join(format!(
            "opencreative-tool-read-test-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&root).expect("临时目录");
        std::fs::write(root.join("hello.txt"), "你好，世界").expect("写入测试文件");
        let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
        let context = ToolContext::new(
            &root,
            Arc::new(HarnessSettings::default()),
            cancel_rx,
            Arc::new(NativeExecutionEnvironment),
        )
        .expect("工具上下文");
        let tool = InMemoryToolRegistry::builtin_code()
            .get(tool_names::READ_FILE)
            .expect("read_file 已注册");
        let output = tool
            .execute(&context, json!({"path": "hello.txt"}))
            .await
            .expect("读取成功");
        assert_eq!(output.content, "你好，世界");
        assert!(!output.is_error);
    }

    #[tokio::test]
    async fn run_command_tool_executes_without_shell_and_returns_output() {
        let root = std::env::temp_dir().join(format!(
            "opencreative-tool-command-test-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&root).expect("临时目录");
        let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
        let context = ToolContext::new(
            &root,
            Arc::new(HarnessSettings::default()),
            cancel_rx,
            Arc::new(NativeExecutionEnvironment),
        )
        .expect("工具上下文");
        let tool = InMemoryToolRegistry::builtin_code()
            .get(tool_names::RUN_COMMAND)
            .expect("run_command 已注册");
        let output = tool
            .execute(&context, json!({"program": "rustc", "args": ["--version"]}))
            .await
            .expect("命令可执行");
        assert!(!output.is_error);
        assert!(output.content.contains("rustc"));
    }

    #[tokio::test]
    async fn glob_and_grep_tools_search_workspace() {
        let root = std::env::temp_dir().join(format!(
            "opencreative-tool-search-test-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(root.join("src/nested")).expect("临时目录");
        std::fs::write(root.join("src/main.rs"), "fn main() {}\n").expect("写入文件");
        std::fs::write(root.join("src/nested/lib.rs"), "pub fn hello() {}\n").expect("写入文件");
        let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
        let context = ToolContext::new(
            &root,
            Arc::new(HarnessSettings::default()),
            cancel_rx.clone(),
            Arc::new(NativeExecutionEnvironment),
        )
        .expect("工具上下文");
        let registry = InMemoryToolRegistry::builtin_code();
        let glob = registry.get(tool_names::GLOB).expect("glob 已注册");
        let output = glob
            .execute(&context, json!({"pattern": "src/**/*.rs"}))
            .await
            .expect("glob 执行成功");
        assert!(output.content.contains("src/main.rs"));
        assert!(output.content.contains("src/nested/lib.rs"));

        let grep = registry.get(tool_names::GREP).expect("grep 已注册");
        let output = grep
            .execute(&context, json!({"pattern": "hello", "glob": "**/*.rs"}))
            .await
            .expect("grep 执行成功");
        assert!(output.content.contains("src/nested/lib.rs:1"));
    }
}
