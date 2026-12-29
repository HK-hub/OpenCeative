//! 测试用 MCP 会话工厂。

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use oc_core::harness::{
    McpCatalogChangeSink, McpCatalogKind, McpError, McpFuture, McpServerConfig, McpSession,
    McpSessionFactory,
};

/// 固定返回同一个已建立会话的工厂，用于驱动双工 mock 会话。
pub struct StaticSessionFactory {
    session: Arc<dyn McpSession>,
    connects: Arc<AtomicUsize>,
}

impl StaticSessionFactory {
    /// 以给定会话创建工厂。
    pub fn new(session: Arc<dyn McpSession>) -> Self {
        Self {
            session,
            connects: Arc::new(AtomicUsize::new(0)),
        }
    }

    /// 记录到的连接次数。
    pub fn connect_count(&self) -> usize {
        self.connects.load(Ordering::SeqCst)
    }
}

impl McpSessionFactory for StaticSessionFactory {
    fn connect(
        &self,
        _config: &McpServerConfig,
        _changes: Arc<dyn McpCatalogChangeSink>,
    ) -> McpFuture<'_, Result<Arc<dyn McpSession>, McpError>> {
        self.connects.fetch_add(1, Ordering::SeqCst);
        let session = Arc::clone(&self.session);
        Box::pin(async move { Ok(session) })
    }
}

/// 始终拒绝连接的会话工厂，用于只验证配置校验与管理器行为的测试。
pub struct UnreachableSessionFactory;

impl McpSessionFactory for UnreachableSessionFactory {
    fn connect(
        &self,
        config: &McpServerConfig,
        _changes: Arc<dyn McpCatalogChangeSink>,
    ) -> McpFuture<'_, Result<Arc<dyn McpSession>, McpError>> {
        let name = config.name.clone();
        Box::pin(async move { Err(McpError::NotConnected(name)) })
    }
}

/// 忽略目录变化通知的测试 sink。
#[derive(Default)]
pub struct NoopChangeSink;

impl McpCatalogChangeSink for NoopChangeSink {
    fn catalog_changed(&self, _kind: McpCatalogKind) {}
}

/// 构造忽略通知的测试 sink。
pub fn noop_sink() -> Arc<dyn McpCatalogChangeSink> {
    Arc::new(NoopChangeSink)
}
