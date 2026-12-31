//! 会话级待办清单：持久化端口、内存适配器与上下文渲染。

mod memory;
mod render;
mod settings;

pub use memory::InMemorySessionTodoRepository;
pub use render::render_todo_list;
pub use settings::{
    DEFAULT_TODO_MAX_ACTIVE_FORM_CHARS, DEFAULT_TODO_MAX_CONTENT_CHARS, DEFAULT_TODO_MAX_ITEMS,
    MAX_TODO_MAX_ACTIVE_FORM_CHARS, MAX_TODO_MAX_CONTENT_CHARS, MAX_TODO_MAX_ITEMS, TodoSettings,
};
