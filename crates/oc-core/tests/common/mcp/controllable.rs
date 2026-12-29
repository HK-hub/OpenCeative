//! 可编程 MCP 会话/工厂与目录变化记录 sink，用于管理器缓存、工具同步与工具测试。

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use oc_core::harness::{
    McpCatalogChangeSink, McpCatalogKind, McpConnectionInfo, McpError, McpFuture,
    McpPromptDescriptor, McpPromptResult, McpProtocolEra, McpResourceDescriptor,
    McpResourceReadResult, McpResourceTemplateDescriptor, McpServerCapabilities, McpServerConfig,
    McpSession, McpSessionFactory, McpToolCallResult, McpToolDescriptor,
};
use serde_json::Value;

const WAIT_ATTEMPTS: usize = 400;
const WAIT_INTERVAL: Duration = Duration::from_millis(10);

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// 记录目录变化通知的测试 sink。
#[derive(Clone, Default)]
pub struct RecordingSink {
    events: Arc<Mutex<Vec<McpCatalogKind>>>,
}

impl RecordingSink {
    /// 创建空记录 sink。
    pub fn new() -> Self {
        Self::default()
    }

    /// 返回已记录的通知序列。
    pub fn events(&self) -> Vec<McpCatalogKind> {
        lock(&self.events).clone()
    }

    /// 返回指定类别的通知次数。
    pub fn count(&self, kind: McpCatalogKind) -> usize {
        lock(&self.events)
            .iter()
            .filter(|item| **item == kind)
            .count()
    }

    /// 等待至少一条指定类别通知。
    pub async fn wait_for(&self, kind: McpCatalogKind) {
        for _ in 0..WAIT_ATTEMPTS {
            if self.count(kind) > 0 {
                return;
            }
            tokio::time::sleep(WAIT_INTERVAL).await;
        }
        panic!("等待 MCP 目录通知超时：{kind:?}");
    }
}

impl McpCatalogChangeSink for RecordingSink {
    fn catalog_changed(&self, kind: McpCatalogKind) {
        lock(&self.events).push(kind);
    }
}

/// 完整能力声明（tools/resources/prompts 均支持且声明 listChanged）。
pub fn full_capabilities() -> McpServerCapabilities {
    McpServerCapabilities {
        tools: true,
        tools_list_changed: true,
        resources: true,
        resources_list_changed: true,
        prompts: true,
        prompts_list_changed: true,
    }
}

/// 构造测试用工具描述。
pub fn tool_descriptor(name: &str, description: &str) -> McpToolDescriptor {
    McpToolDescriptor {
        name: name.to_owned(),
        description: description.to_owned(),
        input_schema: serde_json::json!({"type": "object"}),
    }
}

/// 可编程内存 MCP 会话：可变更目录、读取结果与故障开关。
pub struct ControllableSession {
    capabilities: McpServerCapabilities,
    tools: Mutex<Vec<McpToolDescriptor>>,
    resources: Mutex<Vec<McpResourceDescriptor>>,
    templates: Mutex<Vec<McpResourceTemplateDescriptor>>,
    prompts: Mutex<Vec<McpPromptDescriptor>>,
    resource_read: Mutex<Option<McpResourceReadResult>>,
    prompt_result: Mutex<Option<McpPromptResult>>,
    fail_tools: AtomicBool,
    tool_list_calls: AtomicUsize,
    resource_list_calls: AtomicUsize,
}

impl ControllableSession {
    /// 使用能力声明创建空会话。
    pub fn new(capabilities: McpServerCapabilities) -> Self {
        Self {
            capabilities,
            tools: Mutex::new(Vec::new()),
            resources: Mutex::new(Vec::new()),
            templates: Mutex::new(Vec::new()),
            prompts: Mutex::new(Vec::new()),
            resource_read: Mutex::new(None),
            prompt_result: Mutex::new(None),
            fail_tools: AtomicBool::new(false),
            tool_list_calls: AtomicUsize::new(0),
            resource_list_calls: AtomicUsize::new(0),
        }
    }

    /// 设置工具列表。
    pub fn set_tools(&self, tools: Vec<McpToolDescriptor>) {
        *lock(&self.tools) = tools;
    }

    /// 设置资源列表。
    pub fn set_resources(&self, resources: Vec<McpResourceDescriptor>) {
        *lock(&self.resources) = resources;
    }

    /// 设置提示词列表。
    pub fn set_prompts(&self, prompts: Vec<McpPromptDescriptor>) {
        *lock(&self.prompts) = prompts;
    }

    /// 设置资源读取结果。
    pub fn set_resource_read(&self, result: McpResourceReadResult) {
        *lock(&self.resource_read) = Some(result);
    }

    /// 设置提示词获取结果。
    pub fn set_prompt_result(&self, result: McpPromptResult) {
        *lock(&self.prompt_result) = Some(result);
    }

    /// 设置后续 list_tools 是否返回传输错误。
    pub fn set_fail_tools(&self, fail: bool) {
        self.fail_tools.store(fail, Ordering::SeqCst);
    }

    /// list_tools 被调用次数。
    pub fn tool_list_calls(&self) -> usize {
        self.tool_list_calls.load(Ordering::SeqCst)
    }

    /// list_resources 被调用次数。
    pub fn resource_list_calls(&self) -> usize {
        self.resource_list_calls.load(Ordering::SeqCst)
    }
}

impl McpSession for ControllableSession {
    fn info(&self) -> McpConnectionInfo {
        McpConnectionInfo {
            era: McpProtocolEra::Legacy,
            protocol_version: "2025-11-25".to_owned(),
            server_capabilities: Value::Null,
            capabilities: self.capabilities,
            server_info: Value::Null,
            instructions: None,
        }
    }

    fn list_tools(&self) -> McpFuture<'_, Result<Vec<McpToolDescriptor>, McpError>> {
        self.tool_list_calls.fetch_add(1, Ordering::SeqCst);
        let fail = self.fail_tools.load(Ordering::SeqCst);
        let tools = lock(&self.tools).clone();
        Box::pin(async move {
            if fail {
                return Err(McpError::Transport("模拟 list_tools 失败".to_owned()));
            }
            Ok(tools)
        })
    }

    fn call_tool(
        &self,
        _tool_name: String,
        _arguments: Value,
        _cancel: oc_core::harness::CancelToken,
    ) -> McpFuture<'_, Result<McpToolCallResult, McpError>> {
        Box::pin(async move {
            Ok(McpToolCallResult {
                content: "mock tool result".to_owned(),
                is_error: false,
                raw: Value::Null,
            })
        })
    }

    fn list_resources(
        &self,
        _cancel: oc_core::harness::CancelToken,
    ) -> McpFuture<'_, Result<Vec<McpResourceDescriptor>, McpError>> {
        self.resource_list_calls.fetch_add(1, Ordering::SeqCst);
        let items = if self.capabilities.resources {
            lock(&self.resources).clone()
        } else {
            Vec::new()
        };
        Box::pin(async move { Ok(items) })
    }

    fn list_resource_templates(
        &self,
        _cancel: oc_core::harness::CancelToken,
    ) -> McpFuture<'_, Result<Vec<McpResourceTemplateDescriptor>, McpError>> {
        let items = if self.capabilities.resources {
            lock(&self.templates).clone()
        } else {
            Vec::new()
        };
        Box::pin(async move { Ok(items) })
    }

    fn read_resource(
        &self,
        _uri: String,
        _cancel: oc_core::harness::CancelToken,
    ) -> McpFuture<'_, Result<McpResourceReadResult, McpError>> {
        let supported = self.capabilities.resources;
        let result = lock(&self.resource_read).clone();
        Box::pin(async move {
            if !supported {
                return Err(McpError::Unsupported("resources".to_owned()));
            }
            result.ok_or_else(|| McpError::Unsupported("resources".to_owned()))
        })
    }

    fn list_prompts(
        &self,
        _cancel: oc_core::harness::CancelToken,
    ) -> McpFuture<'_, Result<Vec<McpPromptDescriptor>, McpError>> {
        let items = if self.capabilities.prompts {
            lock(&self.prompts).clone()
        } else {
            Vec::new()
        };
        Box::pin(async move { Ok(items) })
    }

    fn get_prompt(
        &self,
        _name: String,
        _arguments: BTreeMap<String, String>,
        _cancel: oc_core::harness::CancelToken,
    ) -> McpFuture<'_, Result<McpPromptResult, McpError>> {
        let supported = self.capabilities.prompts;
        let result = lock(&self.prompt_result).clone();
        Box::pin(async move {
            if !supported {
                return Err(McpError::Unsupported("prompts".to_owned()));
            }
            result.ok_or_else(|| McpError::Unsupported("prompts".to_owned()))
        })
    }

    fn close(&self) -> McpFuture<'_, Result<(), McpError>> {
        Box::pin(async move { Ok(()) })
    }
}

/// 返回固定会话并捕获 manager 注入 sink 的工厂。
pub struct ControllableFactory {
    session: Arc<ControllableSession>,
    sink: Mutex<Option<Arc<dyn McpCatalogChangeSink>>>,
    connects: AtomicUsize,
}

impl ControllableFactory {
    /// 使用给定会话创建工厂。
    pub fn new(session: Arc<ControllableSession>) -> Self {
        Self {
            session,
            sink: Mutex::new(None),
            connects: AtomicUsize::new(0),
        }
    }

    /// 返回 manager 在 connect 时注入的 sink。
    pub fn sink(&self) -> Arc<dyn McpCatalogChangeSink> {
        lock(&self.sink).clone().expect("manager 应注入 sink")
    }

    /// 连接次数。
    pub fn connect_count(&self) -> usize {
        self.connects.load(Ordering::SeqCst)
    }
}

impl McpSessionFactory for ControllableFactory {
    fn connect(
        &self,
        _config: &McpServerConfig,
        changes: Arc<dyn McpCatalogChangeSink>,
    ) -> McpFuture<'_, Result<Arc<dyn McpSession>, McpError>> {
        self.connects.fetch_add(1, Ordering::SeqCst);
        *lock(&self.sink) = Some(changes);
        let session: Arc<dyn McpSession> = self.session.clone();
        Box::pin(async move { Ok(session) })
    }
}
