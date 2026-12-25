//! 内置护栏：路径越界与危险命令快速拒绝。

mod dangerous_command;
mod path_escape;

pub use dangerous_command::DangerousCommandGuardrail;
pub use path_escape::PathEscapeGuardrail;
