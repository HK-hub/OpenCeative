//! 存储兼容门面：持有数据库句柄与仓储集合，方法只做转发。

mod config_adapter;
mod config_facade;
mod conversation_facade;
mod facade;
mod runtime_facade;

pub use facade::Store;
