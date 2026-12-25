//! 审批风险等级到稳定中文标签的映射。

use oc_protocol::ApprovalRisk;

const RISK_LOW: &str = "低";
const RISK_MEDIUM: &str = "中";
const RISK_HIGH: &str = "高";

/// 将审批风险转换为稳定文本。
pub fn risk_label(risk: ApprovalRisk) -> &'static str {
    match risk {
        ApprovalRisk::Low => RISK_LOW,
        ApprovalRisk::Medium => RISK_MEDIUM,
        ApprovalRisk::High => RISK_HIGH,
    }
}
