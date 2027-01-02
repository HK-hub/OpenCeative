//! 模式标识常量（code/work/design/team）。
/// 编码模式。
pub const CODE: &str = "code";
/// 办公/写作模式。
pub const WORK: &str = "work";
/// 设计模式。
pub const DESIGN: &str = "design";
/// 团队协作模式。
pub const TEAM: &str = "team";
/// 未显式指定模式时的默认值。
pub const DEFAULT: &str = CODE;
/// 全部内置模式（顺序稳定）。
pub const ALL: [&str; 4] = [CODE, WORK, DESIGN, TEAM];

/// 判断模式标识是否为内置有效值。
pub fn is_valid(mode: &str) -> bool {
    ALL.contains(&mode)
}
