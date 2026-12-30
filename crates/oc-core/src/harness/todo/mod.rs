//! 会话级待办清单：持久化端口、内存适配器与上下文渲染。

mod memory;
mod render;

pub use memory::InMemorySessionTodoRepository;
pub use render::render_todo_list;

/// 单个会话最多保存的待办条数。
pub const MAX_TODO_ITEMS: usize = 100;
/// 单条待办内容的最大字符数。
pub const MAX_TODO_CONTENT_CHARS: usize = 500;
/// 单条待办进行时描述的最大字符数。
pub const MAX_TODO_ACTIVE_FORM_CHARS: usize = 200;
