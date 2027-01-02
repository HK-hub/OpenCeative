//! Harness 组合根子模块：运行时默认适配器、工具注册、执行器与 `Harness` 装配。

pub(crate) mod builders;
mod harness;
mod loop_subsystem;
mod parts;
mod tools;

pub(crate) use builders::build_environment_resolver;
pub use harness::Harness;
