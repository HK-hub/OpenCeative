//! 记忆工具类别：`remember` / `forget`，共享 `MemoryStore` 端口。

mod forget;
mod remember;

pub use forget::ForgetTool;
pub use remember::RememberTool;
