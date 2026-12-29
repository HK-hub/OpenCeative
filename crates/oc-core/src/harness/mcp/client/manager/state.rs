//! MCP 目录状态：generation 缓存条目、通知 watch 与并发安全的列表缓存辅助。

use std::collections::HashMap;
use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use tokio::sync::{Mutex as AsyncMutex, watch};

use crate::harness::mcp::{McpCatalogChangeSink, McpCatalogKind, McpError};

/// 全局目录变化 watch：任一服务器工具目录变化时递增 revision 并唤醒等待者。
pub(super) struct CatalogWatch {
    revision: AtomicU64,
    pub(super) tx: watch::Sender<u64>,
}

impl CatalogWatch {
    pub(super) fn new() -> Self {
        let (tx, _) = watch::channel(0);
        Self {
            revision: AtomicU64::new(0),
            tx,
        }
    }

    pub(super) fn bump(&self) {
        let next = self.revision.fetch_add(1, Ordering::AcqRel) + 1;
        self.tx.send_replace(next);
    }

    pub(super) fn current(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }
}

/// 单服务器三类目录的 generation 与工具目录 revision。
pub(super) struct ServerCatalogState {
    pub(super) tools_generation: AtomicU64,
    pub(super) resources_generation: AtomicU64,
    pub(super) prompts_generation: AtomicU64,
    pub(super) tool_revision: AtomicU64,
}

impl ServerCatalogState {
    pub(super) fn new() -> Self {
        Self {
            tools_generation: AtomicU64::new(0),
            resources_generation: AtomicU64::new(0),
            prompts_generation: AtomicU64::new(0),
            tool_revision: AtomicU64::new(0),
        }
    }

    pub(super) fn bump(&self, kind: McpCatalogKind) {
        match kind {
            McpCatalogKind::Tools => {
                self.tools_generation.fetch_add(1, Ordering::AcqRel);
                self.tool_revision.fetch_add(1, Ordering::AcqRel);
            }
            McpCatalogKind::Resources => {
                self.resources_generation.fetch_add(1, Ordering::AcqRel);
            }
            McpCatalogKind::Prompts => {
                self.prompts_generation.fetch_add(1, Ordering::AcqRel);
            }
        }
    }

    pub(super) fn invalidate_all(&self) {
        self.tools_generation.fetch_add(1, Ordering::AcqRel);
        self.resources_generation.fetch_add(1, Ordering::AcqRel);
        self.prompts_generation.fetch_add(1, Ordering::AcqRel);
        self.tool_revision.fetch_add(1, Ordering::AcqRel);
    }
}

/// 由 manager 注入会话的 sink：只持有状态与 watch，不反向持有 manager。
pub(super) struct ManagerChangeSink {
    state: Arc<ServerCatalogState>,
    watch: Arc<CatalogWatch>,
    enabled: bool,
}

impl ManagerChangeSink {
    pub(super) fn new(
        state: Arc<ServerCatalogState>,
        watch: Arc<CatalogWatch>,
        enabled: bool,
    ) -> Self {
        Self {
            state,
            watch,
            enabled,
        }
    }
}

impl McpCatalogChangeSink for ManagerChangeSink {
    fn catalog_changed(&self, kind: McpCatalogKind) {
        if !self.enabled {
            return;
        }
        self.state.bump(kind);
        if kind == McpCatalogKind::Tools {
            self.watch.bump();
        }
    }
}

/// 目录缓存条目：记录拉取开始时的 generation。
#[derive(Clone)]
pub(super) struct Cached<T> {
    pub(super) generation: u64,
    pub(super) items: T,
}

/// 带 generation 校验的列表缓存读取；请求在途期间收到通知时不写回旧结果。
pub(super) async fn cached_list<T, F, Fut>(
    cache: &AsyncMutex<HashMap<String, Cached<Vec<T>>>>,
    generation: &AtomicU64,
    server: &str,
    fetch: F,
) -> Result<Vec<T>, McpError>
where
    T: Clone,
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<Vec<T>, McpError>>,
{
    let started = generation.load(Ordering::Acquire);
    if let Some(cached) = cache.lock().await.get(server)
        && cached.generation == started
    {
        return Ok(cached.items.clone());
    }
    let items = fetch().await?;
    if generation.load(Ordering::Acquire) == started {
        cache.lock().await.insert(
            server.to_owned(),
            Cached {
                generation: started,
                items: items.clone(),
            },
        );
    }
    Ok(items)
}
