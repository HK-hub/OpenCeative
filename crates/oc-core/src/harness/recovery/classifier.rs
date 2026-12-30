//! 默认失败分类器。

use crate::harness::error::HarnessError;
use crate::harness::provider::ProviderErrorKind;

use super::ports::FailureClassifier;
use super::types::FailureKind;

/// 默认分类器：错误种类与 finish reason 的稳定映射。
#[derive(Debug, Default, Clone, Copy)]
pub struct DefaultFailureClassifier;

impl FailureClassifier for DefaultFailureClassifier {
    fn classify_error(&self, error: &HarnessError) -> FailureKind {
        match error {
            HarnessError::Provider(error) => match error.kind() {
                ProviderErrorKind::RateLimited => FailureKind::RateLimited,
                ProviderErrorKind::UsageLimited => FailureKind::UsageLimited,
                ProviderErrorKind::Overloaded => FailureKind::Overloaded,
                ProviderErrorKind::CircuitOpen => FailureKind::CircuitOpen,
                ProviderErrorKind::Transient => FailureKind::Transient,
                ProviderErrorKind::Timeout => FailureKind::Timeout,
                ProviderErrorKind::StreamAborted => FailureKind::StreamAborted,
                ProviderErrorKind::ContextOverflow => FailureKind::ContextOverflow,
                ProviderErrorKind::Auth => FailureKind::Auth,
                ProviderErrorKind::InvalidRequest => FailureKind::InvalidRequest,
                ProviderErrorKind::Protocol => FailureKind::Protocol,
                ProviderErrorKind::Cancelled => FailureKind::Cancelled,
                ProviderErrorKind::NotConfigured | ProviderErrorKind::Cassette => {
                    FailureKind::Configuration
                }
            },
            HarnessError::EmptyModelResponse => FailureKind::EmptyResponse,
            HarnessError::ToolFailureLoop { .. } => FailureKind::ToolFailureLoop,
            HarnessError::Cancelled => FailureKind::Cancelled,
            HarnessError::BudgetExceeded(_) => FailureKind::BudgetExhausted,
            HarnessError::Store(_) => FailureKind::Storage,
            HarnessError::Settings(_) | HarnessError::AgentSettings(_) => {
                FailureKind::Configuration
            }
            HarnessError::HookBlocked { .. } => FailureKind::HookBlocked,
            _ => FailureKind::Unknown,
        }
    }

    fn classify_finish_reason(&self, reason: Option<&str>) -> Option<FailureKind> {
        let reason = reason?.trim().to_ascii_lowercase();
        match reason.as_str() {
            "length" | "max_tokens" | "max_output_tokens" | "max_output_token" => {
                Some(FailureKind::MaxOutputTokens)
            }
            "content_filter" | "content_blocked" | "refusal" => Some(FailureKind::ContentBlocked),
            _ => None,
        }
    }
}
