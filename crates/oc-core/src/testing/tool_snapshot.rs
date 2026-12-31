//! Step 工具快照单测：实例固定、过滤与缺失解析。

use std::sync::Arc;

use crate::harness::tools::{InMemoryToolRegistry, StepToolCatalog, ToolRegistry};

#[test]
fn step_tool_catalog_pins_registry_instances_and_filters() {
    let registry = InMemoryToolRegistry::builtin_code();
    let original = registry.get("read_file").expect("read_file 已注册");
    let snapshot = StepToolCatalog::capture(&registry);
    let pinned = snapshot.get("read_file").expect("快照包含 read_file");
    assert!(Arc::ptr_eq(&pinned.tool(), &original));
    assert_eq!(pinned.name(), "read_file");
    assert!(
        snapshot
            .entries()
            .iter()
            .any(|entry| entry.definition.name == "read_file")
    );

    let filtered = snapshot.filter(|entry| entry.definition.name == "glob");
    assert!(filtered.get("glob").is_some());
    assert!(filtered.get("read_file").is_none());
    assert_eq!(filtered.entries().len(), 1);
}
