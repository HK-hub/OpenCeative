//! 配置键：Agent 运行时（harness/agent/provider/tools/execution/worktree/hooks/指令/恢复/权限/提问/租约）。

/// 配置键：执行环境选择（`native` 默认 / `sandboxed`）。
pub const KEY_EXECUTION_ENVIRONMENT: &str = "execution.environment";

/// 配置键：沙箱环境文件系统档位。
pub const KEY_EXECUTION_SANDBOX_FILESYSTEM: &str = "execution.sandbox.filesystem";

/// 配置键：沙箱后端（auto 或具体后端）。
pub const KEY_EXECUTION_SANDBOX_BACKEND: &str = "execution.sandbox.backend";

/// 配置键：沙箱网络档位。
pub const KEY_EXECUTION_SANDBOX_NETWORK: &str = "execution.sandbox.network";

/// 配置键：容器沙箱镜像。
pub const KEY_EXECUTION_SANDBOX_CONTAINER_IMAGE: &str = "execution.sandbox.container_image";

/// 配置键：容器运行时类（如 gVisor 的 runsc）。
pub const KEY_EXECUTION_SANDBOX_CONTAINER_RUNTIME: &str = "execution.sandbox.container_runtime";

/// 配置键：原生沙箱助手可执行文件路径。
pub const KEY_EXECUTION_SANDBOX_HELPER_PATH: &str = "execution.sandbox.helper_path";

/// 配置键：是否自动压缩上下文。
pub const KEY_HARNESS_AUTO_COMPACT: &str = "harness.auto_compact";

/// 配置键：是否在模型请求期间后台异步执行自动压缩。
pub const KEY_HARNESS_BACKGROUND_COMPACTION: &str = "harness.background_compaction";

/// 配置键：保留最近多少条工具结果不做裁剪。
pub const KEY_HARNESS_TOOL_RESULT_KEEP_RECENT: &str = "harness.tool_result_keep_recent";

/// 配置键：较早工具结果超过多少字符时裁剪为占位说明；0 表示关闭裁剪。
pub const KEY_HARNESS_TOOL_RESULT_PRUNE_CHARS: &str = "harness.tool_result_prune_chars";

/// 配置键：模型默认模型标识。
pub const KEY_HARNESS_DEFAULT_MODEL: &str = "harness.default_model";

/// 配置键：系统提示词。
/// 配置键：系统提示词模板标识。
pub const KEY_HARNESS_PROMPT_TEMPLATE: &str = "harness.prompt_template";

/// 配置键：用户身份/偏好提示词。
pub const KEY_HARNESS_IDENTITY_PROMPT: &str = "harness.identity_prompt";

/// 配置键：是否启用 ask_user_question 交互工具。
pub const KEY_QUESTION_ENABLED: &str = "question.enabled";

/// 配置键：ask_user_question 等待用户回答的超时（毫秒）。
pub const KEY_QUESTION_TIMEOUT_MS: &str = "question.timeout_ms";

/// 配置键：模型上下文窗口 token 上限。
pub const KEY_HARNESS_CONTEXT_WINDOW_TOKENS: &str = "harness.context_window_tokens";

/// 配置键：输出预留 token 数。
pub const KEY_HARNESS_RESERVE_TOKENS: &str = "harness.reserve_tokens";

/// 配置键：压缩保留最近消息 token 预算。
pub const KEY_HARNESS_KEEP_RECENT_TOKENS: &str = "harness.keep_recent_tokens";

/// 配置键：压缩摘要输入最大字符数。
pub const KEY_HARNESS_MAX_COMPACTION_INPUT_CHARS: &str = "harness.max_compaction_input_chars";

/// 配置键：压缩摘要专用模型；为空时使用当前 turn 模型。
pub const KEY_HARNESS_COMPACTION_MODEL: &str = "harness.compaction_model";

/// 配置键：是否启用 Prompt Cache 前缀策略。
pub const KEY_HARNESS_PROMPT_CACHE_ENABLED: &str = "harness.prompt_cache_enabled";

/// 配置键：是否在请求前调用 Provider 精确 token 计数。
pub const KEY_HARNESS_EXACT_TOKEN_COUNTING: &str = "harness.exact_token_counting";

/// 配置键：推理强度覆盖（minimal / low / medium / high / xhigh）。
pub const KEY_HARNESS_REASONING_EFFORT: &str = "harness.reasoning_effort";

/// 配置键：是否允许相邻只读工具调用并发执行。
pub const KEY_HARNESS_PARALLEL_TOOL_CALLS: &str = "harness.parallel_tool_calls";

/// 配置键：单批工具调用并发上限。
pub const KEY_HARNESS_MAX_PARALLEL_TOOL_CALLS: &str = "harness.max_parallel_tool_calls";

/// 配置键：Stop Hook 连续阻断续跑上限。
pub const KEY_HARNESS_STOP_HOOK_BLOCK_CAP: &str = "harness.stop_hook_block_cap";

/// 配置键：会话权限模式。
pub const KEY_PERMISSION_MODE: &str = "permission.mode";

/// 配置键：声明式权限规则列表（JSON 数组）。
pub const KEY_PERMISSION_RULES: &str = "permission.rules";

/// 配置键：审批请求默认有效期（毫秒）。
pub const KEY_PERMISSION_APPROVAL_TTL_MS: &str = "permission.approval_ttl_ms";

/// 配置键：命令 Hook 配置列表。
pub const KEY_HOOKS_COMMANDS: &str = "hooks.commands";

/// 配置键：Hook 总开关。
pub const KEY_HOOKS_ENABLED: &str = "hooks.enabled";

/// 配置键：阻塞监听器是否并行执行。
pub const KEY_HOOKS_PARALLEL_LISTENERS: &str = "hooks.parallel_listeners";

/// 配置键：后台 Hook 任务并发上限。
pub const KEY_HOOKS_MAX_BACKGROUND_TASKS: &str = "hooks.max_background_tasks";

/// 配置键：Hook 附加上下文单条字符上限。
pub const KEY_HOOKS_MAX_CONTEXT_CHARS: &str = "hooks.max_context_chars";

/// 配置键：Hook 监听器单次事件超时（毫秒）。
pub const KEY_HOOKS_LISTENER_TIMEOUT_MS: &str = "hooks.listener_timeout_ms";

/// 配置键：Hook 监听器超时后的失败策略。
pub const KEY_HOOKS_LISTENER_FAILURE_MODE: &str = "hooks.listener_failure_mode";

/// 配置键：Stop Hook 反馈的最大字符数。
pub const KEY_HOOKS_STOP_FEEDBACK_MAX_CHARS: &str = "hooks.stop_feedback_max_chars";

/// 配置键：RequestFinish Hook 在同一逻辑 Step 内最大重试次数。
pub const KEY_HOOKS_REQUEST_FINISH_MAX_RETRIES: &str = "hooks.request_finish_max_retries";

/// 配置键：项目指令向上检索目录层数。
pub const KEY_INSTRUCTIONS_MAX_DIRS: &str = "instructions.max_dirs";

/// 配置键：单个指令文件最大字节数。
pub const KEY_INSTRUCTIONS_MAX_FILE_BYTES: &str = "instructions.max_file_bytes";

/// 配置键：指令加载总字节预算。
pub const KEY_INSTRUCTIONS_MAX_TOTAL_BYTES: &str = "instructions.max_total_bytes";

/// 配置键：指令加载缓存工作区数量。
pub const KEY_INSTRUCTIONS_MAX_CACHED_WORKSPACES: &str = "instructions.max_cached_workspaces";

/// 配置键：单 turn 追踪的子目录数量上限。
pub const KEY_INSTRUCTIONS_MAX_TRACKED_DIRS: &str = "instructions.max_tracked_dirs";

/// 配置键：Worktree Git 命令超时（毫秒）。
pub const KEY_WORKTREE_GIT_TIMEOUT_MS: &str = "worktree.git_timeout_ms";

/// 配置键：Worktree GitHub CLI 超时（毫秒）。
pub const KEY_WORKTREE_GH_TIMEOUT_MS: &str = "worktree.gh_timeout_ms";

/// 配置键：多进程 worker 租约 TTL（毫秒）。
pub const KEY_LEASE_TTL_MS: &str = "runtime.lease_ttl_ms";

/// 配置键：多进程 worker 租约续约间隔（毫秒）。
pub const KEY_LEASE_RENEW_INTERVAL_MS: &str = "runtime.lease_renew_interval_ms";

/// 配置键：单次 Agent run 最大模型调用次数。
pub const KEY_AGENT_MAX_MODEL_CALLS: &str = "agent.max_model_calls";

/// 配置键：单次 Agent run 最大工具调用次数。
pub const KEY_AGENT_MAX_TOOL_CALLS: &str = "agent.max_tool_calls";

/// 配置键：单次 Agent run 输入+输出 token 上限。
pub const KEY_AGENT_MAX_TOTAL_TOKENS: &str = "agent.max_total_tokens";

/// 配置键：单次 Agent run 输出 token 上限。
pub const KEY_AGENT_MAX_OUTPUT_TOKENS: &str = "agent.max_output_tokens";

/// 配置键：单次 Agent run 估算成本上限（micro-USD）。
pub const KEY_AGENT_MAX_COST_MICROS: &str = "agent.max_cost_micros";

/// 配置键：单次 Agent run 墙钟时间上限（毫秒）。
pub const KEY_AGENT_MAX_WALL_TIME_MS: &str = "agent.max_wall_time_ms";

/// 配置键：命令超时毫秒数。
pub const KEY_TOOLS_COMMAND_TIMEOUT_MS: &str = "tools.command_timeout_ms";

/// 配置键：PTY 默认列数。
pub const KEY_TOOLS_COMMAND_PTY_COLS: &str = "tools.command_pty_cols";

/// 配置键：PTY 默认行数。
pub const KEY_TOOLS_COMMAND_PTY_ROWS: &str = "tools.command_pty_rows";

/// 配置键：PTY 输出内存捕获上限（字节）。
pub const KEY_TOOLS_COMMAND_PTY_MAX_CAPTURE_BYTES: &str = "tools.command_pty_max_capture_bytes";

/// 配置键：终端命令默认 shell。
pub const KEY_TOOLS_COMMAND_SHELL: &str = "tools.command_shell";

/// 配置键：终端 shell 可执行文件路径覆盖。
pub const KEY_TOOLS_COMMAND_SHELL_PATH: &str = "tools.command_shell_path";

/// 配置键：单次读取文件最大字节数。
pub const KEY_TOOLS_MAX_FILE_READ_BYTES: &str = "tools.max_file_read_bytes";

/// 配置键：目录列举最大条目数。
pub const KEY_TOOLS_MAX_LIST_ENTRIES: &str = "tools.max_list_entries";

/// 配置键：工具输出最大字符数。
pub const KEY_TOOLS_MAX_TOOL_OUTPUT_CHARS: &str = "tools.max_tool_output_chars";

/// 配置键：是否启用延迟工具与 `tool_search`。
pub const KEY_TOOLS_TOOL_SEARCH_ENABLED: &str = "tools.tool_search_enabled";

/// 配置键：延迟工具名称 glob 模式列表。
pub const KEY_TOOLS_DEFERRED_TOOLS: &str = "tools.deferred_tools";

/// 配置键：强制立即加载的工具名称 glob 模式列表。
pub const KEY_TOOLS_ALWAYS_LOAD_TOOLS: &str = "tools.always_load_tools";

/// 配置键：`tool_search` 默认返回数量。
pub const KEY_TOOLS_TOOL_SEARCH_DEFAULT_LIMIT: &str = "tools.tool_search_default_limit";

/// 配置键：后台任务单任务输出环上限（字节）。
pub const KEY_TOOLS_BACKGROUND_MAX_OUTPUT_BYTES: &str = "tools.background_max_output_bytes";

/// 配置键：后台任务并发上限。
pub const KEY_TOOLS_BACKGROUND_MAX_CONCURRENT: &str = "tools.background_max_concurrent";

/// 配置键：后台任务单次等待输出上限（毫秒）。
pub const KEY_TOOLS_BACKGROUND_MAX_WAIT_MS: &str = "tools.background_max_wait_ms";

/// 配置键：后台任务完成后是否自动注入结果并唤醒空闲会话。
pub const KEY_TOOLS_BACKGROUND_AUTO_DELIVER: &str = "tools.background_auto_deliver";

/// 配置键：是否启用任务级 Git worktree 管理工具。
pub const KEY_WORKTREE_ENABLED: &str = "worktree.enabled";

/// 配置键：网页抓取总超时毫秒数。
pub const KEY_TOOLS_WEB_FETCH_TIMEOUT_MS: &str = "tools.web_fetch.timeout_ms";

/// 配置键：网页抓取响应体最大字节数。
pub const KEY_TOOLS_WEB_FETCH_MAX_BYTES: &str = "tools.web_fetch.max_bytes";

/// 配置键：网页抓取输出最大字符数。
pub const KEY_TOOLS_WEB_FETCH_MAX_CHARS: &str = "tools.web_fetch.max_chars";

/// 配置键：网页抓取最大重定向次数。
pub const KEY_TOOLS_WEB_FETCH_MAX_REDIRECTS: &str = "tools.web_fetch.max_redirects";

/// 配置键：网页抓取 User-Agent。
pub const KEY_TOOLS_WEB_FETCH_USER_AGENT: &str = "tools.web_fetch.user_agent";

/// 配置键：Web 搜索 provider。
pub const KEY_TOOLS_WEB_SEARCH_PROVIDER: &str = "tools.web_search.provider";

/// 配置键：Web 搜索总超时毫秒数。
pub const KEY_TOOLS_WEB_SEARCH_TIMEOUT_MS: &str = "tools.web_search.timeout_ms";

/// 配置键：Web 搜索最大返回结果数。
pub const KEY_TOOLS_WEB_SEARCH_MAX_RESULTS: &str = "tools.web_search.max_results";

/// 配置键：auto 模式候选选择策略。
pub const KEY_TOOLS_WEB_SEARCH_AUTO_STRATEGY: &str = "tools.web_search.auto.strategy";

/// 配置键：auto 模式候选 provider 顺序。
pub const KEY_TOOLS_WEB_SEARCH_AUTO_ORDER: &str = "tools.web_search.auto.order";

/// 配置键：auto 模式 provider 失败后的冷却时间（毫秒，0 表示关闭）。
pub const KEY_TOOLS_WEB_SEARCH_AUTO_COOLDOWN_MS: &str = "tools.web_search.auto.cooldown_ms";

/// 配置键：auto 模式同一 provider 的额外重试次数。
pub const KEY_TOOLS_WEB_SEARCH_AUTO_MAX_RETRIES: &str = "tools.web_search.auto.max_retries";

/// 配置键：DuckDuckGo 搜索端点。
pub const KEY_TOOLS_WEB_SEARCH_DUCKDUCKGO_BASE_URL: &str = "tools.web_search.duckduckgo.base_url";

/// 配置键：Brave 搜索端点。
pub const KEY_TOOLS_WEB_SEARCH_BRAVE_BASE_URL: &str = "tools.web_search.brave.base_url";

/// 配置键：Brave Search API Key 凭据引用。
pub const KEY_TOOLS_WEB_SEARCH_BRAVE_API_KEY: &str = "tools.web_search.brave.api_key";

/// 配置键：Tavily 搜索端点。
pub const KEY_TOOLS_WEB_SEARCH_TAVILY_BASE_URL: &str = "tools.web_search.tavily.base_url";

/// 配置键：Tavily Search API Key 凭据引用。
pub const KEY_TOOLS_WEB_SEARCH_TAVILY_API_KEY: &str = "tools.web_search.tavily.api_key";

/// 配置键：Exa 搜索端点。
pub const KEY_TOOLS_WEB_SEARCH_EXA_BASE_URL: &str = "tools.web_search.exa.base_url";

/// 配置键：Exa Search API Key 凭据引用。
pub const KEY_TOOLS_WEB_SEARCH_EXA_API_KEY: &str = "tools.web_search.exa.api_key";

/// 配置键：Firecrawl 搜索端点。
pub const KEY_TOOLS_WEB_SEARCH_FIRECRAWL_BASE_URL: &str = "tools.web_search.firecrawl.base_url";

/// 配置键：Firecrawl Search API Key 凭据引用。
pub const KEY_TOOLS_WEB_SEARCH_FIRECRAWL_API_KEY: &str = "tools.web_search.firecrawl.api_key";

/// 配置键：Perplexity 搜索端点。
pub const KEY_TOOLS_WEB_SEARCH_PERPLEXITY_BASE_URL: &str = "tools.web_search.perplexity.base_url";

/// 配置键：Perplexity Search API Key 凭据引用。
pub const KEY_TOOLS_WEB_SEARCH_PERPLEXITY_API_KEY: &str = "tools.web_search.perplexity.api_key";

/// 配置键：OpenAI 兼容端点的 API Key 凭据引用。
pub const KEY_PROVIDER_OPENAI_API_KEY: &str = "provider.openai.api_key";

/// 配置键：模型协议适配器。
pub const KEY_PROVIDER_PROTOCOL: &str = "provider.protocol";

/// 配置键：OpenAI base URL。
pub const KEY_PROVIDER_OPENAI_BASE_URL: &str = "provider.openai.base_url";

/// 配置键：Anthropic API Key 凭据引用。
pub const KEY_PROVIDER_ANTHROPIC_API_KEY: &str = "provider.anthropic.api_key";

/// 配置键：Anthropic base URL。
pub const KEY_PROVIDER_ANTHROPIC_BASE_URL: &str = "provider.anthropic.base_url";

/// 配置键：是否启用 Provider 原生 Web Search 工具。
pub const KEY_PROVIDER_NATIVE_WEB_SEARCH: &str = "provider.native_web_search";

/// 配置键：OpenAI Responses Prompt Cache 保留策略。
pub const KEY_PROVIDER_PROMPT_CACHE_RETENTION: &str = "provider.prompt_cache_retention";

/// 配置键：自定义/覆盖模型目录条目（JSON 数组）。
pub const KEY_PROVIDER_MODEL_CATALOG: &str = "provider.model_catalog";

/// 配置键：Provider 初始请求后的最大重试次数。
pub const KEY_PROVIDER_RETRY_MAX_ATTEMPTS: &str = "provider.retry.max_attempts";

/// 配置键：Provider 指数退避基础延迟毫秒数。
pub const KEY_PROVIDER_RETRY_BASE_DELAY_MS: &str = "provider.retry.base_delay_ms";

/// 配置键：Provider 单次退避最大延迟毫秒数。
pub const KEY_PROVIDER_RETRY_MAX_DELAY_MS: &str = "provider.retry.max_delay_ms";

/// 配置键：是否启用本地 Provider 限流。
pub const KEY_PROVIDER_RATE_LIMIT_ENABLED: &str = "provider.rate_limit.enabled";

/// 配置键：每个限流维度的突发容量。
pub const KEY_PROVIDER_RATE_LIMIT_BURST_SIZE: &str = "provider.rate_limit.burst_size";

/// 配置键：限流准入最长等待毫秒数。
pub const KEY_PROVIDER_RATE_LIMIT_MAX_WAIT_MS: &str = "provider.rate_limit.max_wait_ms";

/// 配置键：启用的限流维度列表。
pub const KEY_PROVIDER_RATE_LIMIT_DIMENSIONS: &str = "provider.rate_limit.dimensions";

/// 配置键：是否启用 Provider 熔断。
pub const KEY_PROVIDER_CIRCUIT_BREAKER_ENABLED: &str = "provider.circuit_breaker.enabled";

/// 配置键：是否启用 Harness 级错误恢复。
pub const KEY_RECOVERY_ENABLED: &str = "recovery.enabled";

/// 配置键：输出截断首次升级的 token 上限。
pub const KEY_RECOVERY_ESCALATED_MAX_OUTPUT_TOKENS: &str = "recovery.escalated_max_output_tokens";

/// 配置键：输出截断续写次数。
pub const KEY_RECOVERY_MAX_OUTPUT_CONTINUATIONS: &str = "recovery.max_output_continuations";

/// 配置键：529 过载触发 fallback 的尝试阈值。
pub const KEY_RECOVERY_OVERLOAD_FALLBACK_THRESHOLD: &str = "recovery.overload_fallback_threshold";

/// 配置键：fallback 模型标识（空表示未配置）。
/// 配置键：过载 fallback 模型列表（按顺序尝试）。
pub const KEY_RECOVERY_FALLBACK_MODELS: &str = "recovery.fallback_models";

/// 配置键：同一工具参数连续失败阈值。
pub const KEY_RECOVERY_TOOL_FAILURE_THRESHOLD: &str = "recovery.tool_failure_threshold";

/// 配置键：流中断恢复次数。
pub const KEY_RECOVERY_MAX_STREAM_RETRIES: &str = "recovery.max_stream_retries";

/// 配置键：恢复重试基础延迟（毫秒）。
pub const KEY_RECOVERY_RETRY_BASE_DELAY_MS: &str = "recovery.retry_base_delay_ms";

/// 配置键：恢复重试最大延迟（毫秒）。
pub const KEY_RECOVERY_RETRY_MAX_DELAY_MS: &str = "recovery.retry_max_delay_ms";
