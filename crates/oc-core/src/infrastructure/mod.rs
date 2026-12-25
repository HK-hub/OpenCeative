//! 基础设施层：所有具体 IO、ORM 与数据库适配器。
//!
//! 该层实现 `domain::repositories` 中的接口，向上只暴露组合根需要的
//! 数据库句柄与仓储实现。

pub mod persistence;
