//! 配置中心键名、历史条数上限与共享常量。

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
/// 配置键：沙箱额外可写根（绝对路径列表）。
pub const KEY_EXECUTION_SANDBOX_EXTRA_WRITABLE_PATHS: &str =
    "execution.sandbox.extra_writable_paths";
/// 配置键：容器运行时类（如 gVisor 的 runsc）。
pub const KEY_EXECUTION_SANDBOX_CONTAINER_RUNTIME: &str = "execution.sandbox.container_runtime";
/// 配置键：原生沙箱助手可执行文件路径。
pub const KEY_EXECUTION_SANDBOX_HELPER_PATH: &str = "execution.sandbox.helper_path";
/// 配置键：microVM 沙箱出口白名单（主机名/IP 列表）。
pub const KEY_EXECUTION_SANDBOX_MICROVM_EGRESS_ALLOW: &str =
    "execution.sandbox.microvm_egress_allow";
/// 配置键：microVM 沙箱出口代理地址（HTTP(S) 代理 URL）。
pub const KEY_EXECUTION_SANDBOX_MICROVM_EGRESS_PROXY: &str =
    "execution.sandbox.microvm_egress_proxy";
/// 配置键：microVM guest agent 可执行文件路径。
pub const KEY_EXECUTION_SANDBOX_MICROVM_GUEST_AGENT_PATH: &str =
    "execution.sandbox.microvm_guest_agent_path";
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
/// 配置键：code 模式内置身份提示词。
pub const KEY_PROMPT_IDENTITY_CODE: &str = "prompt.identity.code";
/// 配置键：work 模式内置身份提示词。
pub const KEY_PROMPT_IDENTITY_WORK: &str = "prompt.identity.work";
/// 配置键：design 模式内置身份提示词。
pub const KEY_PROMPT_IDENTITY_DESIGN: &str = "prompt.identity.design";
/// 配置键：team 模式内置身份提示词。
pub const KEY_PROMPT_IDENTITY_TEAM: &str = "prompt.identity.team";
/// 配置键：general 内置身份提示词。
pub const KEY_PROMPT_IDENTITY_GENERAL: &str = "prompt.identity.general";
/// 配置键：code 模式系统提示词装配模板。
pub const KEY_PROMPT_ASSEMBLY_CODE: &str = "prompt.assembly.code";
/// 配置键：work 模式系统提示词装配模板。
pub const KEY_PROMPT_ASSEMBLY_WORK: &str = "prompt.assembly.work";
/// 配置键：design 模式系统提示词装配模板。
pub const KEY_PROMPT_ASSEMBLY_DESIGN: &str = "prompt.assembly.design";
/// 配置键：team 模式系统提示词装配模板。
pub const KEY_PROMPT_ASSEMBLY_TEAM: &str = "prompt.assembly.team";
/// 配置键：general 系统提示词装配模板。
pub const KEY_PROMPT_ASSEMBLY_GENERAL: &str = "prompt.assembly.general";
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
/// 配置键：会话待办条数上限。
pub const KEY_TODO_MAX_ITEMS: &str = "todo.max_items";
/// 配置键：待办内容最大字符数。
pub const KEY_TODO_MAX_CONTENT_CHARS: &str = "todo.max_content_chars";
/// 配置键：待办 active_form 最大字符数。
pub const KEY_TODO_MAX_ACTIVE_FORM_CHARS: &str = "todo.max_active_form_chars";
/// 配置键：Worktree Git 命令超时（毫秒）。
pub const KEY_WORKTREE_GIT_TIMEOUT_MS: &str = "worktree.git_timeout_ms";
/// 配置键：Worktree GitHub CLI 超时（毫秒）。
pub const KEY_WORKTREE_GH_TIMEOUT_MS: &str = "worktree.gh_timeout_ms";
/// 配置键：是否启用 Skill 技能注入。
pub const KEY_SKILLS_ENABLED: &str = "skills.enabled";
/// 配置键：单次注入技能片段的 token 预算。
pub const KEY_SKILLS_MAX_TOKENS: &str = "skills.max_tokens";
/// 配置键：是否启用技能搜索与索引省略提示。
pub const KEY_SKILLS_SEARCH_ENABLED: &str = "skills.search_enabled";
/// 配置键：技能搜索默认返回数量。
pub const KEY_SKILLS_SEARCH_DEFAULT_LIMIT: &str = "skills.search_default_limit";
/// 配置键：是否启用会话目标（Goal）子系统。
pub const KEY_GOAL_ENABLED: &str = "goal.enabled";
/// 配置键：active 目标在 turn 结束后是否自动续跑。
pub const KEY_GOAL_AUTO_CONTINUE: &str = "goal.auto_continue";
/// 配置键：新建目标的默认轮次上限。
pub const KEY_GOAL_MAX_TURNS: &str = "goal.max_turns";
/// 配置键：目标描述允许的最大字符数。
pub const KEY_GOAL_MAX_OBJECTIVE_CHARS: &str = "goal.max_objective_chars";
/// 配置键：模型报告 blocked 所需的最少目标轮数。
pub const KEY_GOAL_BLOCKED_AFTER_TURNS: &str = "goal.blocked_after_turns";
/// 配置键：连续无进展轮数达到该值后暂停目标。
pub const KEY_GOAL_NO_PROGRESS_TURNS: &str = "goal.no_progress_turns";
/// 配置键：新目标默认模型请求预算（0 表示不限制）。
pub const KEY_GOAL_MAX_REQUESTS: &str = "goal.max_requests";
/// 配置键：新目标默认活跃时间预算（毫秒，0 表示不限制）。
pub const KEY_GOAL_MAX_ACTIVE_TIME_MS: &str = "goal.max_active_time_ms";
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
/// 配置键：子代理开关。
pub const KEY_SUBAGENT_ENABLED: &str = "subagent.enabled";
/// 配置键：子代理嵌套委派深度上限。
pub const KEY_SUBAGENT_MAX_DEPTH: &str = "subagent.max_depth";
/// 配置键：并发子代理数量上限。
pub const KEY_SUBAGENT_MAX_CONCURRENT: &str = "subagent.max_concurrent";
/// 配置键：单个子代理模型调用次数上限。
pub const KEY_SUBAGENT_MAX_MODEL_CALLS: &str = "subagent.max_model_calls";
/// 配置键：Cron 调度开关。
pub const KEY_CRON_ENABLED: &str = "cron.enabled";
/// 配置键：活跃定时任务全局上限。
pub const KEY_CRON_MAX_SCHEDULES: &str = "cron.max_schedules";
/// 配置键：单次 tick 并发执行的定时任务上限。
pub const KEY_CRON_MAX_CONCURRENT: &str = "cron.max_concurrent";
/// 配置键：周期定时任务自动过期天数（0 表示不过期）。
pub const KEY_CRON_MAX_AGE_DAYS: &str = "cron.max_age_days";
/// 配置键：调度 worker 最大休眠间隔（毫秒）。
pub const KEY_CRON_POLL_INTERVAL_MS: &str = "cron.poll_interval_ms";
/// 配置键：停机恢复后是否补跑一次过期槽位。
pub const KEY_CRON_CATCH_UP: &str = "cron.catch_up";
/// 配置键：Cron 无人值守 turn 的审批策略（inherit/deny/allow）。
pub const KEY_CRON_UNATTENDED_APPROVAL: &str = "cron.unattended_approval";
/// 配置键：Sidecar 握手超时（毫秒）。
pub const KEY_SIDECAR_HANDSHAKE_TIMEOUT_MS: &str = "sidecar.handshake_timeout_ms";
/// 配置键：Sidecar 单次请求超时（毫秒）。
pub const KEY_SIDECAR_REQUEST_TIMEOUT_MS: &str = "sidecar.request_timeout_ms";
/// 配置键：Sidecar 最大自动重启次数。
pub const KEY_SIDECAR_MAX_RESTARTS: &str = "sidecar.max_restarts";
/// 配置键：Sidecar 重启退避（毫秒）。
pub const KEY_SIDECAR_RESTART_BACKOFF_MS: &str = "sidecar.restart_backoff_ms";
/// 配置键：是否启用 Agent Teams 工具与队友 worker。
pub const KEY_TEAM_ENABLED: &str = "team.enabled";
/// 配置键：一个团队允许的最大队友数量。
pub const KEY_TEAM_MAX_MEMBERS: &str = "team.max_members";
/// 配置键：单个队友每轮 turn 的模型调用上限。
pub const KEY_TEAM_MAX_MODEL_CALLS: &str = "team.max_model_calls";
/// 配置键：团队邮箱单条消息的最大字符数。
pub const KEY_TEAM_MAX_MESSAGE_CHARS: &str = "team.max_message_chars";
/// 配置键：team 中 teammate 审批是否冒泡到 lead 会话。
pub const KEY_TEAM_PERMISSION_BUBBLING: &str = "team.permission_bubbling";
/// 配置键：协作式关闭等待队友响应的宽限毫秒数。
pub const KEY_TEAM_SHUTDOWN_GRACE_MS: &str = "team.shutdown_grace_ms";
/// 配置键：计划审批请求的有效期毫秒数。
pub const KEY_TEAM_PLAN_APPROVAL_TIMEOUT_MS: &str = "team.plan_approval_timeout_ms";
/// 配置键：teammate 空闲时是否自动认领任务板上的可执行任务。
pub const KEY_TEAM_AUTO_CLAIM_TASKS: &str = "team.auto_claim_tasks";
/// 配置键：teammate 空闲轮询任务板与邮箱的间隔毫秒数。
pub const KEY_TEAM_IDLE_POLL_MS: &str = "team.idle_poll_ms";
/// 配置键：是否启用任务级 Git worktree 管理工具。
pub const KEY_WORKTREE_ENABLED: &str = "worktree.enabled";
/// 配置键：单次等待后台子代理的上限（毫秒）。
pub const KEY_SUBAGENT_MAX_WAIT_MS: &str = "subagent.max_wait_ms";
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
/// 配置键：MCP 服务器配置列表。
pub const KEY_MCP_SERVERS: &str = "mcp.servers";
/// 配置键：是否订阅 MCP 目录变化并自动刷新工具注册表。
pub const KEY_MCP_AUTO_REFRESH: &str = "mcp.auto_refresh";
/// 配置键：MCP 工具/资源/提示词列表分页上限。
pub const KEY_MCP_MAX_LIST_PAGES: &str = "mcp.max_list_pages";
/// 配置键：MCP 文本资源读取上限（字节）。
pub const KEY_MCP_RESOURCE_MAX_BYTES: &str = "mcp.resource_max_bytes";
/// 配置键：MCP Elicitation 等待用户响应超时（毫秒）。
pub const KEY_MCP_ELICITATION_TIMEOUT_MS: &str = "mcp.elicitation_timeout_ms";
/// 配置键：MCP 会话重启退避基准（毫秒）。
pub const KEY_MCP_RESTART_BASE_MS: &str = "mcp.restart_base_ms";
/// 配置键：MCP 会话重启退避上限（毫秒）。
pub const KEY_MCP_RESTART_MAX_MS: &str = "mcp.restart_max_ms";
/// 配置键：Provider 初始请求后的最大重试次数。
pub const KEY_PROVIDER_RETRY_MAX_ATTEMPTS: &str = "provider.retry.max_attempts";
/// 配置键：Provider 指数退避基础延迟毫秒数。
pub const KEY_PROVIDER_RETRY_BASE_DELAY_MS: &str = "provider.retry.base_delay_ms";
/// 配置键：Provider 单次退避最大延迟毫秒数。
pub const KEY_PROVIDER_RETRY_MAX_DELAY_MS: &str = "provider.retry.max_delay_ms";
/// 配置键：是否启用本地 Provider 限流。
pub const KEY_PROVIDER_RATE_LIMIT_ENABLED: &str = "provider.rate_limit.enabled";
/// 配置键：每个限流维度每秒补充的请求令牌数。
pub const KEY_PROVIDER_RATE_LIMIT_MAX_REQUESTS_PER_SECOND: &str =
    "provider.rate_limit.max_requests_per_second";
/// 配置键：每个限流维度的突发容量。
pub const KEY_PROVIDER_RATE_LIMIT_BURST_SIZE: &str = "provider.rate_limit.burst_size";
/// 配置键：限流准入最长等待毫秒数。
pub const KEY_PROVIDER_RATE_LIMIT_MAX_WAIT_MS: &str = "provider.rate_limit.max_wait_ms";
/// 配置键：启用的限流维度列表。
pub const KEY_PROVIDER_RATE_LIMIT_DIMENSIONS: &str = "provider.rate_limit.dimensions";
/// 配置键：是否启用 Provider 熔断。
pub const KEY_PROVIDER_CIRCUIT_BREAKER_ENABLED: &str = "provider.circuit_breaker.enabled";
/// 配置键：Provider 熔断连续失败阈值。
pub const KEY_PROVIDER_CIRCUIT_BREAKER_FAILURE_THRESHOLD: &str =
    "provider.circuit_breaker.failure_threshold";
/// 配置键：Provider 熔断打开后的冷却毫秒数。
pub const KEY_PROVIDER_CIRCUIT_BREAKER_OPEN_DURATION_MS: &str =
    "provider.circuit_breaker.open_duration_ms";
/// 配置键：Provider 熔断半开状态最大并发探测数。
pub const KEY_PROVIDER_CIRCUIT_BREAKER_HALF_OPEN_MAX_CALLS: &str =
    "provider.circuit_breaker.half_open_max_calls";
/// 配置键：Provider 熔断半开恢复所需连续成功数。
pub const KEY_PROVIDER_CIRCUIT_BREAKER_HALF_OPEN_SUCCESS_THRESHOLD: &str =
    "provider.circuit_breaker.half_open_success_threshold";
/// 历史查询默认条数上限。
pub const DEFAULT_CONFIG_HISTORY_LIMIT: u32 = 100;

/// 配置键：是否启用长期记忆召回与注入。
pub const KEY_MEMORY_ENABLED: &str = "memory.enabled";
/// 配置键：是否允许 remember/forget 工具写入与删除记忆。
pub const KEY_MEMORY_WRITE_ENABLED: &str = "memory.write_enabled";
/// 配置键：单次召回注入的最大记忆条数。
pub const KEY_MEMORY_RECALL_TOP_K: &str = "memory.recall.top_k";
/// 配置键：单次召回注入的最大 token 预算。
pub const KEY_MEMORY_RECALL_MAX_TOKENS: &str = "memory.recall.max_tokens";
/// 配置键：单条记忆允许的最大字符数。
pub const KEY_MEMORY_MAX_CONTENT_CHARS: &str = "memory.max_content_chars";
/// 配置键：记忆时间衰减半衰期（天）。
pub const KEY_MEMORY_DECAY_HALF_LIFE_DAYS: &str = "memory.decay_half_life_days";
/// 配置键：是否启用语义向量召回。
pub const KEY_MEMORY_SEMANTIC_ENABLED: &str = "memory.semantic.enabled";
/// 配置键：语义召回候选上限。
pub const KEY_MEMORY_SEMANTIC_CANDIDATE_LIMIT: &str = "memory.semantic.candidate_limit";
/// 配置键：Embedding API base URL。
pub const KEY_MEMORY_EMBEDDINGS_BASE_URL: &str = "memory.embeddings.base_url";
/// 配置键：Embedding 模型标识。
pub const KEY_MEMORY_EMBEDDINGS_MODEL: &str = "memory.embeddings.model";
/// 配置键：Embedding API Key 凭据引用。
pub const KEY_MEMORY_EMBEDDINGS_API_KEY: &str = "memory.embeddings.api_key";
/// 配置键：Embedding 请求超时（毫秒）。
pub const KEY_MEMORY_EMBEDDINGS_TIMEOUT_MS: &str = "memory.embeddings.timeout_ms";
/// 配置键：Embedding 单批文本数量。
pub const KEY_MEMORY_EMBEDDINGS_BATCH_SIZE: &str = "memory.embeddings.batch_size";
/// 配置键：是否在 turn 结束后自动提炼长期记忆。
pub const KEY_MEMORY_AUTO_EXTRACT_ENABLED: &str = "memory.auto_extract.enabled";
/// 配置键：单次自动提炼最多写入条数。
pub const KEY_MEMORY_AUTO_EXTRACT_MAX_ITEMS: &str = "memory.auto_extract.max_items";

/// 配置键：是否启用 Outbox 后台 worker。
pub const KEY_OUTBOX_ENABLED: &str = "outbox.enabled";
/// 配置键：Outbox worker 轮询间隔（毫秒）。
pub const KEY_OUTBOX_POLL_INTERVAL_MS: &str = "outbox.poll_interval_ms";
/// 配置键：Outbox 单批事件数量上限。
pub const KEY_OUTBOX_BATCH_SIZE: &str = "outbox.batch_size";
/// 配置键：Outbox 单事件最大投递尝试次数。
pub const KEY_OUTBOX_MAX_ATTEMPTS: &str = "outbox.max_attempts";
/// 配置键：Outbox 重试基础退避（毫秒）。
pub const KEY_OUTBOX_RETRY_BASE_DELAY_MS: &str = "outbox.retry_base_delay_ms";
/// 配置键：Outbox 重试最大退避（毫秒）。
pub const KEY_OUTBOX_RETRY_MAX_DELAY_MS: &str = "outbox.retry_max_delay_ms";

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

/// 配置键：是否启用 OpenTelemetry 遥测导出（默认关闭）。
pub const KEY_TELEMETRY_OTEL_ENABLED: &str = "telemetry.otel.enabled";
/// 配置键：OTLP/HTTP 基础端点（例如 `http://127.0.0.1:4318`）。
pub const KEY_TELEMETRY_OTEL_ENDPOINT: &str = "telemetry.otel.endpoint";
/// 配置键：OTel 资源属性 `service.name`。
pub const KEY_TELEMETRY_OTEL_SERVICE_NAME: &str = "telemetry.otel.service_name";
/// 配置键：附加到 OTLP HTTP 请求的头部（对象；值可用 credential: 引用）。
pub const KEY_TELEMETRY_OTEL_HEADERS: &str = "telemetry.otel.headers";
/// 配置键：写入 `gen_ai.provider.name` 的 provider 标识。
pub const KEY_TELEMETRY_OTEL_GENAI_PROVIDER_NAME: &str = "telemetry.otel.genai_provider_name";
/// 配置键：根 span 采样比例（百分比 0..=100）。
pub const KEY_TELEMETRY_OTEL_SAMPLE_RATIO_PERCENT: &str = "telemetry.otel.sample_ratio_percent";
/// 配置键：单次导出超时（毫秒）。
pub const KEY_TELEMETRY_OTEL_EXPORT_TIMEOUT_MS: &str = "telemetry.otel.export_timeout_ms";
/// 配置键：指标周期导出间隔（毫秒）。
pub const KEY_TELEMETRY_OTEL_EXPORT_INTERVAL_MS: &str = "telemetry.otel.export_interval_ms";

pub(super) const MAX_CONFIG_HISTORY_LIMIT: u32 = 1_000;
pub(super) const CREDENTIAL_REF_PREFIX: &str = "credential:";
