//! 工具统一契约：执行结果、错误、上下文、能力声明、`Tool` 与 `ToolRegistry` 接口。

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use crate::harness::provider::ToolDefinition;
use oc_protocol::{ApprovalRisk, MessageAttachment};
use serde_json::Value;

use super::catalog::ToolExposure;

pub use super::context::ToolContext;

/// 工具执行返回的 boxed future。
pub type ToolFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 工具执行结果；错误文本会作为工具消息回传给模型。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolOutput {
    /// 返回给模型的内容或错误说明。
    pub content: String,
    /// 是否表示工具级失败。
    pub is_error: bool,
    /// 工具结果附带的多模态附件（图片/PDF 等）；文本工具为空。
    pub attachments: Vec<MessageAttachment>,
}

impl ToolOutput {
    /// 构造成功结果。
    pub fn success(content: impl Into<String>) -> Self {
        Self {
            content: content.into(),
            is_error: false,
            attachments: Vec::new(),
        }
    }

    /// 构造工具级失败结果；失败文本会回传给模型。
    pub fn error(content: impl Into<String>) -> Self {
        Self {
            content: content.into(),
            is_error: true,
            attachments: Vec::new(),
        }
    }

    /// 追加工具结果附件并返回自身。
    pub fn with_attachments(mut self, attachments: Vec<MessageAttachment>) -> Self {
        self.attachments = attachments;
        self
    }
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
    /// 目标文件包含二进制内容，无法按文本读取。
    #[error("目标不是可读取的文本文件（包含二进制内容）：{0}")]
    BinaryFile(String),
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
    /// Web 抓取或搜索失败。
    #[error("Web 工具错误：{0}")]
    Web(String),
    /// 长期记忆读写失败。
    #[error("记忆工具错误：{0}")]
    Memory(String),
    /// 后台任务管理失败。
    #[error("后台任务错误：{0}")]
    Background(String),
    /// 子代理委派或管理失败。
    #[error("子代理错误：{0}")]
    Subagent(String),
    /// 定时任务创建、查询或删除失败。
    #[error("定时任务错误：{0}")]
    Cron(String),
    /// 团队创建、消息投递或 inbox 读取失败。
    #[error("团队工具错误：{0}")]
    Team(String),
    /// 用户提问工具校验、等待或持久化失败。
    #[error("用户提问错误：{0}")]
    Question(String),
    /// 会话目标工具或存储失败。
    #[error("目标工具错误：{0}")]
    Goal(String),
    /// Hook 在副作用前阻断了工具动作。
    #[error("Hook 阻断：{0}")]
    HookBlocked(String),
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
    /// 默认暴露方式；MCP 适配器等延迟工具覆写为 [`ToolExposure::Deferred`]。
    fn exposure(&self) -> ToolExposure {
        ToolExposure::Eager
    }
    /// 供发现工具检索匹配的短关键词（可选）。
    fn search_hint(&self) -> Option<&str> {
        None
    }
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
    /// 当前参数下是否可与同批其他工具并发执行。
    ///
    /// 默认只在静态能力为只读且非修改型时返回 `true`；参数敏感工具必须覆写，
    /// 对无法证明安全的参数组合保守返回 `false`。实现必须是纯函数，不得读取
    /// 文件系统、进程、环境变量或依赖外部状态。
    fn concurrency_safe(&self, _arguments: &Value) -> bool {
        let capabilities = self.capabilities();
        capabilities.read_only && !capabilities.mutating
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
    /// 按名称移除工具；返回是否存在并被移除。
    fn unregister(&self, name: &str) -> bool;
    /// 按名称解析工具。
    fn get(&self, name: &str) -> Option<Arc<dyn Tool>>;
    /// 返回按名称排序的工具声明。
    fn definitions(&self) -> Vec<ToolDefinition>;
    /// 返回按名称排序的完整工具规格。
    fn specs(&self) -> Vec<ToolSpec>;
    /// 返回已注册工具名称。
    fn names(&self) -> Vec<String>;
    /// 返回当前注册表内全部工具实例的一致快照。
    ///
    /// 默认实现通过 `names` + `get` 组合；并发可变的实现应覆写为一次加锁快照，
    /// 避免模型步捕获工具集合时与注册/卸载交错。
    fn snapshot(&self) -> Vec<Arc<dyn Tool>> {
        self.names()
            .into_iter()
            .filter_map(|name| self.get(&name))
            .collect()
    }
}
