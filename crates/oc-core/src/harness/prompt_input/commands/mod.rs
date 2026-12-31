//! 斜杠命令目录：内置命令由解析器处理，自定义命令从用户/项目目录加载。

mod catalog;
mod frontmatter;
mod types;

pub use catalog::{CommandCatalog, FileCommandCatalog};
pub use types::{CommandDefinition, CommandSource};
