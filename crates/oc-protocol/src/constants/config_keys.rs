//! 客户端可读写的配置中心键名（供客户端避免魔法字符串）。
/// 默认模型 / 会话作用域模型覆盖键。
pub const HARNESS_DEFAULT_MODEL: &str = "harness.default_model";
/// 上下文窗口 token 上限（`/context` 展示与压缩预算共用）。
pub const CONTEXT_WINDOW_TOKENS: &str = "harness.context_window_tokens";
/// 权限模式键（会话/项目/用户作用域）。
pub const PERMISSION_MODE: &str = "permission.mode";
/// 声明式权限规则数组键（会话/项目/用户作用域）。
pub const PERMISSION_RULES: &str = "permission.rules";
