//! 压缩触发策略白盒测试：阈值、溢出恢复、禁用策略与配置构建。

use crate::harness::compaction::{
    CompactionReason, CompactionSignal, CompactionTrigger, DisabledCompactionTrigger,
    ThresholdCompactionTrigger, build_compaction_trigger,
};
use crate::harness::settings::HarnessSettings;

#[test]
fn threshold_trigger_switches_between_auto_and_overflow_reasons() {
    let trigger = ThresholdCompactionTrigger;
    assert_eq!(
        trigger.evaluate(CompactionSignal::BeforeModelRequest {
            estimated_tokens: 99,
            input_limit_tokens: 100,
        }),
        None
    );
    assert_eq!(
        trigger.evaluate(CompactionSignal::BeforeModelRequest {
            estimated_tokens: 100,
            input_limit_tokens: 100,
        }),
        Some(CompactionReason::AutoThreshold)
    );
    assert_eq!(
        trigger.evaluate(CompactionSignal::ProviderOverflow),
        Some(CompactionReason::OverflowRecovery)
    );
}

#[test]
fn disabled_trigger_never_compacts() {
    let trigger = DisabledCompactionTrigger;
    assert_eq!(
        trigger.evaluate(CompactionSignal::BeforeModelRequest {
            estimated_tokens: u64::MAX,
            input_limit_tokens: 1,
        }),
        None
    );
    assert_eq!(trigger.evaluate(CompactionSignal::ProviderOverflow), None);
}

#[test]
fn builder_applies_auto_compact_switch_and_effective_limit() {
    let enabled = build_compaction_trigger(&HarnessSettings {
        auto_compact: true,
        context_window_tokens: 1_000,
        reserve_tokens: 200,
        ..HarnessSettings::default()
    });
    assert_eq!(
        enabled.evaluate(CompactionSignal::BeforeModelRequest {
            estimated_tokens: 799,
            input_limit_tokens: 800,
        }),
        None
    );
    assert_eq!(
        enabled.evaluate(CompactionSignal::BeforeModelRequest {
            estimated_tokens: 800,
            input_limit_tokens: 800,
        }),
        Some(CompactionReason::AutoThreshold)
    );
    assert_eq!(
        enabled.evaluate(CompactionSignal::ProviderOverflow),
        Some(CompactionReason::OverflowRecovery)
    );

    let disabled = build_compaction_trigger(&HarnessSettings {
        auto_compact: false,
        ..HarnessSettings::default()
    });
    assert_eq!(disabled.evaluate(CompactionSignal::ProviderOverflow), None);
}
