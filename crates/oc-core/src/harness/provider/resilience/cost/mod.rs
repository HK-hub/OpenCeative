//! 成本计算、账本端口、持久化适配与遥测记账。
//!
//! 成本计算与目录定价解耦：`CostCalculator` 产出以微美元计的估算值，
//! `CostLedger` 负责累计，`CostRecorder` 把两者与遥测粘合。

mod calculator;
mod error;
mod ledger;
mod persistent;
mod recorder;

pub use calculator::{CatalogCostCalculator, CostCalculator, CostEstimate, CostSource};
pub use error::{CostError, CostFuture};
pub use ledger::{
    CostLedger, CostSummary, InMemoryCostLedger, ModelCostSummary, aggregate_records,
};
pub use persistent::RepositoryCostLedger;
pub use recorder::{CostRecordRequest, CostRecorder};
