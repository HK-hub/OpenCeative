//! 预算管理器端口。

use super::types::{BudgetExceeded, BudgetKind, BudgetLimits, BudgetSnapshot, BudgetUsageUpdate};

/// Agent run 预算管理端口。
pub trait BudgetManager: Send + Sync {
    /// 为指定 run 注册预算与起点。
    fn begin_run(&self, run_id: &str, limits: BudgetLimits, now_ms: u64);

    /// 检查墙钟预算；新调用前与工具执行后都必须调用。
    fn check_wall_time(&self, run_id: &str, now_ms: u64) -> Result<(), BudgetExceeded>;

    /// 在工具批执行前一次性预留工具调用额度；失败时不扣减。
    fn reserve_tool_calls(&self, run_id: &str, count: u32) -> Result<(), BudgetExceeded>;

    /// 记录一次模型用量并返回首个超限维度；已发生用量始终计入状态。
    fn record_model_usage(
        &self,
        run_id: &str,
        update: BudgetUsageUpdate,
    ) -> Result<(), BudgetExceeded>;

    /// 读取当前预算快照。
    fn snapshot(&self, run_id: &str, now_ms: u64) -> BudgetSnapshot;

    /// 清理已结束 run 的内存状态。
    fn clear(&self, run_id: &str);

    /// 返回指定维度当前是否已耗尽，用于通用检查。
    fn check_limit(&self, run_id: &str, kind: BudgetKind) -> Result<(), BudgetExceeded> {
        let snapshot = self.snapshot(run_id, 0);
        let used = match kind {
            BudgetKind::ToolCalls => u64::from(snapshot.usage.tool_calls),
            BudgetKind::TotalTokens => snapshot.usage.total_tokens,
            BudgetKind::OutputTokens => snapshot.usage.output_tokens,
            BudgetKind::CostMicros => snapshot.usage.cost_micros,
            BudgetKind::WallTimeMs => snapshot.usage.elapsed_ms,
        };
        let limit = snapshot.limits.limit(kind);
        if used >= limit {
            Err(BudgetExceeded::new(kind, used, limit))
        } else {
            Ok(())
        }
    }
}
