//! Cassette 存储端口与内存/文件实现。

use std::collections::BTreeMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use super::error::CassetteError;
use super::types::{Cassette, CassetteId};

/// Cassette 端口异步结果类型。
pub type CassetteFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Cassette 持久化端口。
pub trait CassetteStore: Send + Sync {
    /// 读取指定 Cassette；不存在返回 `None`。
    fn load(&self, id: &CassetteId) -> CassetteFuture<'_, Result<Option<Cassette>, CassetteError>>;
    /// 原子覆盖保存 Cassette。
    fn save(&self, cassette: &Cassette) -> CassetteFuture<'_, Result<(), CassetteError>>;
}

/// 进程内 Cassette 存储，用于白盒测试与临时录制。
#[derive(Debug, Default)]
pub struct InMemoryCassetteStore {
    cassettes: Mutex<BTreeMap<String, Cassette>>,
}

impl InMemoryCassetteStore {
    /// 创建空内存存储。
    pub fn new() -> Self {
        Self::default()
    }
}

impl CassetteStore for InMemoryCassetteStore {
    fn load(&self, id: &CassetteId) -> CassetteFuture<'_, Result<Option<Cassette>, CassetteError>> {
        let id = id.clone();
        Box::pin(async move {
            let cassettes = self
                .cassettes
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let cassette = cassettes.get(id.as_str()).cloned();
            if let Some(cassette) = &cassette {
                cassette.validate(&id)?;
            }
            Ok(cassette)
        })
    }

    fn save(&self, cassette: &Cassette) -> CassetteFuture<'_, Result<(), CassetteError>> {
        let cassette = cassette.clone();
        Box::pin(async move {
            let id = CassetteId::new(cassette.id.clone())?;
            cassette.validate(&id)?;
            self.cassettes
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .insert(cassette.id.clone(), cassette);
            Ok(())
        })
    }
}

/// 以 `<root>/<id>.json` 保存 Cassette 的文件存储。
#[derive(Debug, Clone)]
pub struct FileCassetteStore {
    root: Arc<PathBuf>,
}

impl FileCassetteStore {
    /// 使用指定根目录创建文件存储；目录在首次保存时创建。
    pub fn new(root: impl AsRef<Path>) -> Self {
        Self {
            root: Arc::new(root.as_ref().to_path_buf()),
        }
    }

    /// 返回根目录。
    pub fn root(&self) -> &Path {
        self.root.as_path()
    }

    fn path_for(&self, id: &CassetteId) -> PathBuf {
        self.root.join(format!("{}.json", id.as_str()))
    }
}

impl CassetteStore for FileCassetteStore {
    fn load(&self, id: &CassetteId) -> CassetteFuture<'_, Result<Option<Cassette>, CassetteError>> {
        let path = self.path_for(id);
        let id = id.clone();
        Box::pin(async move {
            let bytes = match tokio::fs::read(&path).await {
                Ok(bytes) => bytes,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
                Err(error) => return Err(CassetteError::Io(error.to_string())),
            };
            let cassette: Cassette = serde_json::from_slice(&bytes)
                .map_err(|error| CassetteError::Json(error.to_string()))?;
            cassette.validate(&id)?;
            Ok(Some(cassette))
        })
    }

    fn save(&self, cassette: &Cassette) -> CassetteFuture<'_, Result<(), CassetteError>> {
        let cassette = cassette.clone();
        let root = Arc::clone(&self.root);
        Box::pin(async move {
            let id = CassetteId::new(cassette.id.clone())?;
            cassette.validate(&id)?;
            tokio::fs::create_dir_all(root.as_path())
                .await
                .map_err(|error| CassetteError::Io(error.to_string()))?;
            let path = root.join(format!("{}.json", id.as_str()));
            let tmp = root.join(format!("{}.json.tmp", id.as_str()));
            let bytes = serde_json::to_vec_pretty(&cassette)
                .map_err(|error| CassetteError::Json(error.to_string()))?;
            tokio::fs::write(&tmp, bytes)
                .await
                .map_err(|error| CassetteError::Io(error.to_string()))?;
            if tokio::fs::rename(&tmp, &path).await.is_err() {
                // Windows 不允许 rename 覆盖既有文件；先删除目标再重试。
                let _ = tokio::fs::remove_file(&path).await;
                tokio::fs::rename(&tmp, &path)
                    .await
                    .map_err(|error| CassetteError::Io(error.to_string()))?;
            }
            Ok(())
        })
    }
}
