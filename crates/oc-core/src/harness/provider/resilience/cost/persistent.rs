//! 基于 `ModelCallRepository` 的持久化成本账本适配器。

use std::sync::Arc;

use crate::domain::models::{CostQuery, ModelCallRecord};
use crate::domain::repositories::ModelCallRepository;

use super::error::{CostError, CostFuture};
use super::ledger::{CostLedger, CostSummary};

/// 将 DDD 账单仓储适配为 Provider 成本账本端口。
pub struct RepositoryCostLedger {
    repository: Arc<dyn ModelCallRepository>,
}

impl RepositoryCostLedger {
    /// 使用账单仓储创建适配器。
    pub fn new(repository: Arc<dyn ModelCallRepository>) -> Self {
        Self { repository }
    }
}

impl CostLedger for RepositoryCostLedger {
    fn record(&self, record: ModelCallRecord) -> CostFuture<'_, Result<(), CostError>> {
        Box::pin(async move {
            self.repository
                .record(record)
                .await
                .map_err(CostError::from)
        })
    }

    fn summary(&self, query: CostQuery) -> CostFuture<'_, Result<CostSummary, CostError>> {
        Box::pin(async move {
            self.repository
                .summary(query)
                .await
                .map_err(CostError::from)
        })
    }
}
