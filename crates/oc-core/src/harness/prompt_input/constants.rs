//! 提示词输入语法与边界常量。

/// 斜杠命令前缀。
pub(crate) const COMMAND_PREFIX: char = '/';
/// 文件提及前缀。
pub(crate) const FILE_MENTION_PREFIX: char = '@';
/// Skill 提及前缀。
pub(crate) const SKILL_MENTION_PREFIX: char = '$';
/// 内置帮助命令名。
pub(crate) const BUILTIN_COMMAND_HELP: &str = "help";
/// 内置 Skill 命令名。
pub(crate) const BUILTIN_COMMAND_SKILL: &str = "skill";
/// 命令模板参数占位符。
const ARGUMENTS_TOKEN: &str = "ARGUMENTS";
/// 无占位符时追加参数的前缀。
pub(crate) const ARGUMENTS_FALLBACK_HEADER: &str = "\n\nARGUMENTS: ";
/// 用户命令根目录名。
pub(crate) const APP_DIR: &str = ".opencreative";
/// 命令子目录名。
pub(crate) const COMMANDS_DIR: &str = "commands";
/// 命令文件扩展名。
pub(crate) const COMMAND_EXTENSION: &str = "md";
/// 嵌套命令路径映射分隔符。
pub(crate) const COMMAND_NESTED_SEPARATOR: char = ':';
/// 命令目录最大递归深度。
pub(crate) const MAX_COMMAND_DEPTH: usize = 4;
/// 单次加载的最大命令数量。
pub(crate) const MAX_COMMANDS: usize = 128;
/// 单个命令文件最大字节数。
pub(crate) const MAX_COMMAND_FILE_BYTES: usize = 64 * 1024;
/// 文件行范围单次最大跨度。
pub(crate) const MAX_LINE_RANGE_SPAN: u64 = 2_000;
/// 二进制嗅探字节数。
pub(crate) const BINARY_SNIFF_BYTES: usize = 8_192;
/// 输入解析错误稳定失败码。
pub(crate) const PROMPT_INPUT_FAILURE_CODE: &str = "prompt_input_error";

/// 判断字符是否可作为命令名首字符。
pub(crate) const fn is_command_name_start(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
}

/// 判断字节是否可作为命令名后续字符。
pub(crate) const fn is_command_name_continue(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.' | b':')
}

/// 判断字符是否属于 `$ARGUMENTS` 占位符后的合法边界。
pub(crate) const fn is_placeholder_boundary(byte: u8) -> bool {
    !(byte.is_ascii_alphanumeric() || byte == b'_')
}

/// 模板参数名。
pub(crate) const fn arguments_token() -> &'static str {
    ARGUMENTS_TOKEN
}

/// 允许在 `$` 前出现的字节（拒绝 ASCII 标识符延续与环境变量写法）。
pub(crate) const fn is_skill_boundary_byte(byte: u8) -> bool {
    !(byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'$' | b'\\' | b'/'))
}

/// 允许在 `@` 前出现的字节。
pub(crate) const fn is_file_boundary_byte(byte: u8) -> bool {
    !(byte.is_ascii_alphanumeric()
        || matches!(
            byte,
            b'_' | b'.' | b'-' | b'+' | b'%' | b'\\' | b'@' | b'$' | b'/'
        ))
}
