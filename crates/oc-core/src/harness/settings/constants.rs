//! Harness 设置的默认值与上限常量。

/// 未配置模型时使用的默认模型标识。
pub const DEFAULT_MODEL_ID: &str = "gpt-4o-mini";
/// 单条本地命令的默认超时时间（毫秒）。
pub const DEFAULT_COMMAND_TIMEOUT_MS: u64 = 120_000;
/// 单次命令工具调用允许指定的最大超时时间（毫秒，10 分钟）。
pub const MAX_COMMAND_TIMEOUT_MS: u64 = 600_000;
/// 单次 `read_file` 默认最多读取的字节数。
pub const DEFAULT_MAX_FILE_READ_BYTES: usize = 256 * 1024;
/// 工具输出进入模型上下文前允许保留的最大字符数。
pub const DEFAULT_MAX_TOOL_OUTPUT_CHARS: usize = 32 * 1024;
/// `list_dir` 默认最多返回的目录项数量。
pub const DEFAULT_MAX_LIST_ENTRIES: usize = 1_000;
/// 默认模型上下文窗口估算上限（token）。
pub const DEFAULT_CONTEXT_WINDOW_TOKENS: u64 = 128_000;
/// 默认保留给模型输出与工具结果的 token 预算。
pub const DEFAULT_RESERVE_TOKENS: u64 = 16_000;
/// 压缩时尽量保留的最近消息 token 预算。
pub const DEFAULT_KEEP_RECENT_TOKENS: u64 = 20_000;
/// 压缩摘要输入文本的最大字符数。
pub const DEFAULT_MAX_COMPACTION_INPUT_CHARS: usize = 64 * 1024;
/// 投影到模型前保留的最近工具结果条数（不做裁剪）。
pub const DEFAULT_TOOL_RESULT_KEEP_RECENT: usize = 6;
/// 保留最近工具结果条数的上限。
pub const MAX_TOOL_RESULT_KEEP_RECENT: usize = 100;
/// 较早工具结果裁剪阈值（字符数）；0 表示关闭裁剪。
pub const DEFAULT_TOOL_RESULT_PRUNE_CHARS: usize = 4_000;
/// 工具结果裁剪阈值上限（字符数）。
pub const MAX_TOOL_RESULT_PRUNE_CHARS: usize = 1_000_000;
/// 单批工具调用默认并发上限。
pub const DEFAULT_MAX_PARALLEL_TOOL_CALLS: usize = 4;
/// 单批工具调用允许的最大并发上限。
pub const MAX_PARALLEL_TOOL_CALLS: usize = 16;
/// Stop Hook 连续阻断续跑默认上限（对齐 Qwen Code `DEFAULT_STOP_HOOK_BLOCK_CAP`）。
pub const DEFAULT_STOP_HOOK_BLOCK_CAP: usize = 8;
/// Stop Hook 连续阻断续跑最大上限（对齐 Qwen Code `MAX_STOP_HOOK_BLOCK_CAP`）。
pub const MAX_STOP_HOOK_BLOCK_CAP: usize = 100;
/// 压缩专用模型标识最大字符数。
pub const MAX_COMPACTION_MODEL_CHARS: usize = 256;
/// 网页抓取默认总超时（毫秒）。
pub const DEFAULT_WEB_FETCH_TIMEOUT_MS: u64 = 30_000;
/// 网页抓取响应体默认最大字节数。
pub const DEFAULT_WEB_FETCH_MAX_BYTES: usize = 5_000_000;
/// 网页抓取输出默认最大字符数。
pub const DEFAULT_WEB_FETCH_MAX_CHARS: usize = 100_000;
/// 网页抓取默认最大重定向次数。
pub const DEFAULT_WEB_FETCH_MAX_REDIRECTS: u32 = 10;
/// 网页抓取默认 User-Agent。
pub const DEFAULT_WEB_FETCH_USER_AGENT: &str =
    "OpenCreative/0.1 (+https://github.com/HK-hub/OpenCeative)";
/// 网页抓取允许的最大重定向次数。
pub const MAX_WEB_FETCH_REDIRECTS: u32 = 50;
/// 网页抓取 User-Agent 允许的最大字节数。
pub const MAX_WEB_FETCH_USER_AGENT_LENGTH: usize = 512;
