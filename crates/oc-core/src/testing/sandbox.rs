//! 沙箱白盒测试：后端选择优先级、fail closed 与探测替身。

use std::collections::BTreeSet;
use std::sync::Arc;

use crate::harness::execution::sandbox::{
    BubblewrapBackend, ContainerBackend, ContainerRuntime, SandboxBackendId, SandboxProbe,
    SandboxRegistry,
};

struct StaticProbe(BTreeSet<SandboxBackendId>);

impl SandboxProbe for StaticProbe {
    fn available(&self, id: SandboxBackendId) -> bool {
        self.0.contains(&id)
    }
}

fn registry_with(available: &[SandboxBackendId]) -> SandboxRegistry {
    let mut registry = SandboxRegistry::empty();
    registry.insert(Arc::new(BubblewrapBackend));
    registry.insert(Arc::new(ContainerBackend::new(ContainerRuntime::Docker)));
    registry.with_probe(Arc::new(StaticProbe(available.iter().copied().collect())))
}

#[test]
fn auto_selection_skips_unavailable_backends() {
    let registry = registry_with(&[SandboxBackendId::Docker]);
    let selected = registry.select(None).expect("应选中 docker");
    assert_eq!(selected.id(), SandboxBackendId::Docker);
}

#[test]
fn explicit_selection_reports_missing_backend_with_diagnostics() {
    let registry = registry_with(&[SandboxBackendId::Docker]);
    let error = registry
        .select(Some(SandboxBackendId::Bubblewrap))
        .expect_err("不可用后端必须失败");
    let message = error.to_string();
    assert!(
        message.contains("bubblewrap"),
        "错误应包含后端名：{message}"
    );
    assert!(
        message.contains("bwrap"),
        "错误应说明依赖的可执行文件：{message}"
    );
}

#[test]
fn empty_registry_fails_closed_and_lists_probe_results() {
    let registry = SandboxRegistry::empty();
    let error = registry.select(None).expect_err("空注册表必须失败");
    let message = error.to_string();
    assert!(message.contains("未找到可用的沙箱后端"), "实际：{message}");
    assert!(message.contains("已探测"), "应附探测结果：{message}");
}

#[test]
fn backend_ids_round_trip_and_platform_gating() {
    for id in [
        SandboxBackendId::Bubblewrap,
        SandboxBackendId::Firejail,
        SandboxBackendId::SandboxExec,
        SandboxBackendId::Docker,
        SandboxBackendId::Podman,
    ] {
        assert_eq!(SandboxBackendId::parse(id.as_str()), Some(Some(id)));
    }
    assert_eq!(SandboxBackendId::parse("auto"), Some(None));
    assert_eq!(SandboxBackendId::parse("unknown"), None);
    assert!(
        !SandboxBackendId::SandboxExec.supported_on_current_platform() || cfg!(target_os = "macos")
    );
}
