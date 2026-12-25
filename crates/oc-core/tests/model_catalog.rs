//! 内置模型目录能力测试。

use oc_core::harness::provider::{ModelCatalog, ProviderProtocol, StaticModelCatalog};

#[test]
fn builtin_catalog_resolves_alias_and_reports_protocol() {
    let catalog = StaticModelCatalog::builtin();
    let model = catalog.resolve("default").expect("默认别名可解析");
    assert_eq!(model.id, "gpt-4o-mini");
    assert_eq!(model.provider, ProviderProtocol::OpenAiChat);
    assert!(model.capabilities.supports_tools);
    assert!(catalog.resolve("missing-model").is_err());
    assert!(!catalog.list().is_empty());
}
