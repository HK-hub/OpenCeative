//! 设置提供者白盒测试：原子替换、失败保留、静态/派生提供者与启动覆盖。

use std::sync::Arc;

use crate::harness::settings::{
    HarnessSettings, LiveSettings, SettingsOverrides, SettingsProvider, TransformedSettings,
};

#[test]
fn live_settings_replaces_snapshot_and_increments_generation() {
    let live = LiveSettings::new(HarnessSettings::default()).expect("创建设置存储");
    assert_eq!(live.generation(), 1);
    let initial = live.snapshot();
    let mut next = initial.as_ref().clone();
    next.default_model = "model-b".to_owned();
    let generation = live.replace(next).expect("替换设置");
    assert_eq!(generation, 2);
    assert_eq!(live.generation(), 2);
    assert_eq!(live.snapshot().default_model, "model-b");
    assert_eq!(
        initial.default_model,
        HarnessSettings::default().default_model
    );
}

#[test]
fn live_settings_rejects_invalid_replace_and_keeps_previous_snapshot() {
    let live = LiveSettings::new(HarnessSettings::default()).expect("创建设置存储");
    let before = live.snapshot();
    let mut invalid = before.as_ref().clone();
    invalid.default_model = "   ".to_owned();
    assert!(live.replace(invalid).is_err());
    assert_eq!(live.generation(), 1);
    assert_eq!(live.snapshot().default_model, before.default_model);
}

#[test]
fn static_and_transformed_providers_track_expected_values() {
    let base = HarnessSettings::default();
    assert_eq!(base.snapshot().default_model, base.default_model);
    assert_eq!(base.generation(), 0);

    let live = Arc::new(LiveSettings::new(base.clone()).expect("创建设置存储"));
    let derived = TransformedSettings::new(live.clone(), |settings| {
        settings.prompt_override = Some("derived".to_owned());
    });
    assert_eq!(
        derived.snapshot().prompt_override.as_deref(),
        Some("derived")
    );

    let mut next = base;
    next.default_model = "model-c".to_owned();
    live.replace(next).expect("替换设置");
    assert_eq!(derived.snapshot().default_model, "model-c");
    assert_eq!(derived.generation(), 2);
}

#[test]
fn settings_overrides_apply_default_model() {
    let overrides = SettingsOverrides::new().with_default_model("override-model");
    assert!(overrides.has_default_model());
    let mut settings = HarnessSettings::default();
    overrides.apply(&mut settings);
    assert_eq!(settings.default_model, "override-model");

    let mut unchanged = HarnessSettings::default();
    SettingsOverrides::new().apply(&mut unchanged);
    assert_eq!(
        unchanged.default_model,
        HarnessSettings::default().default_model
    );
}
