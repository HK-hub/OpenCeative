//! 评测存储工厂：每个评测场景获得独立的内存 SQLite 仓储集合。
//!
//! 内存库复用生产 baseline 迁移与种子初始化路径，保证评测与真实运行时
//! 使用完全一致的 schema 与仓储实现，同时场景之间不共享任何持久化状态。

use crate::domain::repositories::Repositories;
use crate::harness::eval::{EvalError, EvalFuture, EvalStoreFactory};

use super::SqliteDatabase;

/// 评测用内存 SQLite 存储工厂。
#[derive(Debug, Default, Clone, Copy)]
pub struct InMemoryEvalStoreFactory;

impl EvalStoreFactory for InMemoryEvalStoreFactory {
    fn create(&self) -> EvalFuture<'_, Result<Repositories, EvalError>> {
        Box::pin(async move {
            let database = SqliteDatabase::open_in_memory()
                .await
                .map_err(|error| EvalError::Store(error.to_string()))?;
            Ok(database.repositories())
        })
    }
}
