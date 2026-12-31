//! 沙箱后端注册表：显式选择与 `auto` 平台优先级探测。

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::harness::execution::types::ExecutionEnvironmentError;

use super::backends::{
    BubblewrapBackend, ContainerBackend, ContainerRuntime, FirejailBackend, GvisorBackend,
    KataBackend, LandlockBackend, SandboxExecBackend, WindowsAppContainerBackend,
    WindowsJobBackend,
};
use super::ports::{SandboxBackend, SandboxProbe};
use super::probe::PathSandboxProbe;
use super::types::SandboxBackendId;

const AUTO_PREFERENCE_LINUX: [SandboxBackendId; 4] = [
    SandboxBackendId::Bubblewrap,
    SandboxBackendId::Firejail,
    SandboxBackendId::Docker,
    SandboxBackendId::Podman,
];
const AUTO_PREFERENCE_MACOS: [SandboxBackendId; 3] = [
    SandboxBackendId::SandboxExec,
    SandboxBackendId::Docker,
    SandboxBackendId::Podman,
];
const AUTO_PREFERENCE_OTHER: [SandboxBackendId; 2] =
    [SandboxBackendId::Docker, SandboxBackendId::Podman];
const AUTO_PREFERENCE_WINDOWS: [SandboxBackendId; 4] = [
    SandboxBackendId::WindowsAppContainer,
    SandboxBackendId::WindowsJob,
    SandboxBackendId::Docker,
    SandboxBackendId::Podman,
];

/// 沙箱后端注册表。
#[derive(Clone)]
pub struct SandboxRegistry {
    backends: BTreeMap<SandboxBackendId, Arc<dyn SandboxBackend>>,
    probe: Arc<dyn SandboxProbe>,
    preference: Vec<SandboxBackendId>,
}

impl Default for SandboxRegistry {
    fn default() -> Self {
        Self::empty()
    }
}

impl SandboxRegistry {
    /// 空注册表：任何后端都不可用（用于测试与禁用场景）。
    pub fn empty() -> Self {
        Self {
            backends: BTreeMap::new(),
            probe: Arc::new(PathSandboxProbe),
            preference: platform_preference(),
        }
    }

    /// 内置注册表：注册全部 CLI 后端并按平台给出 `auto` 顺序。
    pub fn builtin() -> Self {
        let mut registry = Self::empty();
        registry.insert(Arc::new(BubblewrapBackend));
        registry.insert(Arc::new(FirejailBackend));
        registry.insert(Arc::new(LandlockBackend));
        registry.insert(Arc::new(SandboxExecBackend));
        registry.insert(Arc::new(ContainerBackend::new(ContainerRuntime::Docker)));
        registry.insert(Arc::new(ContainerBackend::new(ContainerRuntime::Podman)));
        registry.insert(Arc::new(GvisorBackend));
        registry.insert(Arc::new(KataBackend));
        registry.insert(Arc::new(WindowsJobBackend));
        registry.insert(Arc::new(WindowsAppContainerBackend));
        registry
    }

    /// 替换探测实现（测试替身）。
    pub fn with_probe(mut self, probe: Arc<dyn SandboxProbe>) -> Self {
        self.probe = probe;
        self
    }

    /// 注册或替换后端。
    pub fn insert(&mut self, backend: Arc<dyn SandboxBackend>) {
        self.backends.insert(backend.id(), backend);
    }

    /// 当前可用的后端（按 `auto` 优先级排序）。
    pub fn available(&self) -> Vec<SandboxBackendId> {
        self.preference
            .iter()
            .copied()
            .filter(|id| self.is_available(*id))
            .collect()
    }

    /// 选择后端：显式选择必须可用；`None` 表示 `auto`。
    pub fn select(
        &self,
        requested: Option<SandboxBackendId>,
    ) -> Result<Arc<dyn SandboxBackend>, ExecutionEnvironmentError> {
        match requested {
            Some(id) => {
                if !self.is_available(id) {
                    return Err(ExecutionEnvironmentError::Unavailable(format!(
                        "沙箱后端不可用：{}（需要可执行文件 {}）；当前可用后端：{:?}",
                        id.as_str(),
                        id.binary_name(),
                        self.available()
                    )));
                }
                self.backends.get(&id).cloned().ok_or_else(|| {
                    ExecutionEnvironmentError::Unavailable(format!(
                        "沙箱后端未注册：{}",
                        id.as_str()
                    ))
                })
            }
            None => self
                .available()
                .into_iter()
                .find_map(|id| self.backends.get(&id).cloned())
                .ok_or_else(|| {
                    ExecutionEnvironmentError::Unavailable(format!(
                        "未找到可用的沙箱后端；已探测：{:?}",
                        self.probe_report()
                    ))
                }),
        }
    }

    fn is_available(&self, id: SandboxBackendId) -> bool {
        self.backends.contains_key(&id) && self.probe.available(id)
    }

    fn probe_report(&self) -> Vec<(SandboxBackendId, bool)> {
        self.preference
            .iter()
            .copied()
            .map(|id| (id, self.is_available(id)))
            .collect()
    }
}

fn platform_preference() -> Vec<SandboxBackendId> {
    if cfg!(target_os = "linux") {
        AUTO_PREFERENCE_LINUX.to_vec()
    } else if cfg!(target_os = "macos") {
        AUTO_PREFERENCE_MACOS.to_vec()
    } else if cfg!(windows) {
        AUTO_PREFERENCE_WINDOWS.to_vec()
    } else {
        AUTO_PREFERENCE_OTHER.to_vec()
    }
}
