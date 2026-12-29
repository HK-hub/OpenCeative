//! 会话作用域解析端口与默认透传实现。

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use oc_protocol::Session;

use crate::harness::error::HarnessError;
use crate::harness::settings::HarnessSettings;

/// 作用域解析异步结果类型。
pub type SessionScopeFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// turn 开始时生效的不可变设置快照与工具白名单。
#[derive(Debug, Clone)]
pub struct ResolvedSessionScope {
    /// 叠加模式/画像/作用域覆盖后的设置。
    pub settings: Arc<HarnessSettings>,
    /// 生效工具白名单；`None` 表示不限制。
    pub allowed_tools: Option<Vec<String>>,
}

/// 会话设置解析端口。
pub trait SessionSettingsResolver: Send + Sync {
    /// 基于基础设置解析指定会话的生效作用域。
    fn resolve<'a>(
        &'a self,
        session: &'a Session,
        base: Arc<HarnessSettings>,
    ) -> SessionScopeFuture<'a, Result<ResolvedSessionScope, HarnessError>>;
}

/// 透传实现：不读取配置中心，直接返回基础设置。
#[derive(Debug, Default)]
pub struct PassthroughScopeResolver;

impl SessionSettingsResolver for PassthroughScopeResolver {
    fn resolve<'a>(
        &'a self,
        _session: &'a Session,
        base: Arc<HarnessSettings>,
    ) -> SessionScopeFuture<'a, Result<ResolvedSessionScope, HarnessError>> {
        Box::pin(async move {
            base.validate()?;
            Ok(ResolvedSessionScope {
                settings: base,
                allowed_tools: None,
            })
        })
    }
}
