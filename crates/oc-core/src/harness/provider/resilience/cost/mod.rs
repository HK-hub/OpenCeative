//! 成本计算、进程内账本与遥测记账。
//!
//! 成本计算与目录定价解耦：`CostCalculator` 产出以微美元计的估算值，
//! `CostLedger` 负责累计，`CostRecorder` 把两者与遥测粘合。

mod calculator;
mod ledger;
mod recorder;

pub use calculator::{CatalogCostCalculator, CostCalculator, CostEstimate, CostSource};
pub use ledger::{CostLedger, CostSummary, InMemoryCostLedger, ModelCostSummary};
pub use recorder::CostRecorder;
