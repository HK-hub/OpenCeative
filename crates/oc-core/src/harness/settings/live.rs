//! 可热替换的运行期设置存储：基于 `arc-swap` 发布不可变快照。

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use arc_swap::ArcSwap;

use super::model::HarnessSettings;
use super::{HarnessSettingsError, SettingsProvider};

const INITIAL_GENERATION: u64 = 1;

/// 原子设置存储：单写多读，替换前校验，失败保留上一代快照。
pub struct LiveSettings {
    current: ArcSwap<HarnessSettings>,
    generation: AtomicU64,
}

impl LiveSettings {
    /// 以初始设置创建存储；设置非法时返回校验错误。
    pub fn new(initial: HarnessSettings) -> Result<Self, HarnessSettingsError> {
        initial.validate()?;
        Ok(Self {
            current: ArcSwap::from_pointee(initial),
            generation: AtomicU64::new(INITIAL_GENERATION),
        })
    }

    /// 校验并原子替换当前快照，返回替换后的代际号。
    ///
    /// 非法设置不会触碰已发布快照；并发替换时以最后一次成功 `store` 为准。
    pub fn replace(&self, next: HarnessSettings) -> Result<u64, HarnessSettingsError> {
        next.validate()?;
        self.current.store(Arc::new(next));
        Ok(self.generation.fetch_add(1, Ordering::SeqCst) + 1)
    }
}

impl SettingsProvider for LiveSettings {
    fn snapshot(&self) -> Arc<HarnessSettings> {
        self.current.load_full()
    }

    fn generation(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }
}
