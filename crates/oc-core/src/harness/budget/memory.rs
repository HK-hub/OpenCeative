//! 内存预算管理器：按 run 分桶并串行更新。

use std::collections::BTreeMap;
use std::sync::Mutex;

use super::port::BudgetManager;
use super::types::{
    BudgetExceeded, BudgetKind, BudgetLimits, BudgetSnapshot, BudgetUsage, BudgetUsageUpdate,
};

#[derive(Debug, Clone)]
struct RunBudget {
    limits: BudgetLimits,
    usage: BudgetUsage,
    started_at_ms: u64,
}

/// 进程内预算管理器；状态仅在一次 run 生命周期内保留。
#[derive(Debug, Default)]
pub struct InMemoryBudgetManager {
    runs: Mutex<BTreeMap<String, RunBudget>>,
}

impl InMemoryBudgetManager {
    /// 创建空预算管理器。
    pub fn new() -> Self {
        Self::default()
    }

    fn lock_runs(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, RunBudget>> {
        self.runs
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl BudgetManager for InMemoryBudgetManager {
    fn begin_run(&self, run_id: &str, limits: BudgetLimits, now_ms: u64) {
        self.lock_runs().insert(
            run_id.to_owned(),
            RunBudget {
                limits,
                usage: BudgetUsage::default(),
                started_at_ms: now_ms,
            },
        );
    }

    fn check_wall_time(&self, run_id: &str, now_ms: u64) -> Result<(), BudgetExceeded> {
        let mut runs = self.lock_runs();
        let Some(budget) = runs.get_mut(run_id) else {
            return Ok(());
        };
        budget.usage.elapsed_ms = now_ms.saturating_sub(budget.started_at_ms);
        if budget.usage.elapsed_ms >= budget.limits.max_wall_time_ms {
            return Err(BudgetExceeded::new(
                BudgetKind::WallTimeMs,
                budget.usage.elapsed_ms,
                budget.limits.max_wall_time_ms,
            ));
        }
        Ok(())
    }

    fn reserve_tool_calls(&self, run_id: &str, count: u32) -> Result<(), BudgetExceeded> {
        let mut runs = self.lock_runs();
        let Some(budget) = runs.get_mut(run_id) else {
            return Ok(());
        };
        let next = budget.usage.tool_calls.saturating_add(count);
        if next > budget.limits.max_tool_calls {
            return Err(BudgetExceeded::new(
                BudgetKind::ToolCalls,
                u64::from(next),
                u64::from(budget.limits.max_tool_calls),
            ));
        }
        budget.usage.tool_calls = next;
        Ok(())
    }

    fn record_model_usage(
        &self,
        run_id: &str,
        update: BudgetUsageUpdate,
    ) -> Result<(), BudgetExceeded> {
        let mut runs = self.lock_runs();
        let Some(budget) = runs.get_mut(run_id) else {
            return Ok(());
        };
        budget.usage.total_tokens = budget
            .usage
            .total_tokens
            .saturating_add(update.total_tokens);
        budget.usage.output_tokens = budget
            .usage
            .output_tokens
            .saturating_add(update.output_tokens);
        budget.usage.cost_micros = budget.usage.cost_micros.saturating_add(update.cost_micros);
        let checks = [
            (
                BudgetKind::TotalTokens,
                budget.usage.total_tokens,
                budget.limits.max_total_tokens,
            ),
            (
                BudgetKind::OutputTokens,
                budget.usage.output_tokens,
                budget.limits.max_output_tokens,
            ),
            (
                BudgetKind::CostMicros,
                budget.usage.cost_micros,
                budget.limits.max_cost_micros,
            ),
        ];
        for (kind, used, limit) in checks {
            if used > limit {
                return Err(BudgetExceeded::new(kind, used, limit));
            }
        }
        Ok(())
    }

    fn snapshot(&self, run_id: &str, now_ms: u64) -> BudgetSnapshot {
        let mut runs = self.lock_runs();
        let Some(budget) = runs.get_mut(run_id) else {
            return BudgetSnapshot {
                limits: BudgetLimits {
                    max_tool_calls: 0,
                    max_total_tokens: 0,
                    max_output_tokens: 0,
                    max_cost_micros: 0,
                    max_wall_time_ms: 0,
                },
                usage: BudgetUsage::default(),
            };
        };
        if now_ms > 0 {
            budget.usage.elapsed_ms = now_ms.saturating_sub(budget.started_at_ms);
        }
        BudgetSnapshot {
            limits: budget.limits,
            usage: budget.usage,
        }
    }

    fn clear(&self, run_id: &str) {
        self.lock_runs().remove(run_id);
    }
}
