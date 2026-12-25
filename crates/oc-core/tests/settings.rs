//! Harness 设置默认值与校验测试。

use oc_core::harness::settings::HarnessSettings;

#[test]
fn default_harness_settings_are_valid() {
    assert!(HarnessSettings::default().validate().is_ok());
}
