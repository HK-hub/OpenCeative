//! 配置键：产品功能（memory/prompt/skills/mcp/cron/outbox/sidecar/telemetry/goal/team/subagent/todo 与共享常量）。

/// 配置键：沙箱额外可写根（绝对路径列表）。
pub const KEY_EXECUTION_SANDBOX_EXTRA_WRITABLE_PATHS: &str =
    "execution.sandbox.extra_writable_paths";

/// 配置键：microVM 沙箱出口白名单（主机名/IP 列表）。
pub const KEY_EXECUTION_SANDBOX_MICROVM_EGRESS_ALLOW: &str =
    "execution.sandbox.microvm_egress_allow";

/// 配置键：microVM 沙箱出口代理地址（HTTP(S) 代理 URL）。
pub const KEY_EXECUTION_SANDBOX_MICROVM_EGRESS_PROXY: &str =
    "execution.sandbox.microvm_egress_proxy";

/// 配置键：microVM guest agent 可执行文件路径。
pub const KEY_EXECUTION_SANDBOX_MICROVM_GUEST_AGENT_PATH: &str =
    "execution.sandbox.microvm_guest_agent_path";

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

/// 配置键：会话待办条数上限。
pub const KEY_TODO_MAX_ITEMS: &str = "todo.max_items";

/// 配置键：待办内容最大字符数。
pub const KEY_TODO_MAX_CONTENT_CHARS: &str = "todo.max_content_chars";

/// 配置键：待办 active_form 最大字符数。
pub const KEY_TODO_MAX_ACTIVE_FORM_CHARS: &str = "todo.max_active_form_chars";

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

/// 配置键：单次等待后台子代理的上限（毫秒）。
pub const KEY_SUBAGENT_MAX_WAIT_MS: &str = "subagent.max_wait_ms";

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

/// 配置键：每个限流维度每秒补充的请求令牌数。
pub const KEY_PROVIDER_RATE_LIMIT_MAX_REQUESTS_PER_SECOND: &str =
    "provider.rate_limit.max_requests_per_second";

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

/// 配置键：是否允许 TUI `!` 用户 Shell 模式。
pub const KEY_SHELL_ENABLED: &str = "shell.enabled";

/// 配置键：用户 Shell 单条命令允许的最大字符数。
pub const KEY_SHELL_MAX_COMMAND_CHARS: &str = "shell.max_command_chars";

/// 配置键：单个会话同时运行的 Shell 命令数量上限。
pub const KEY_SHELL_MAX_CONCURRENT_PER_SESSION: &str = "shell.max_concurrent_per_session";

/// 配置键：是否启用 `/btw` 一次性侧问。
pub const KEY_SIDE_QUESTION_ENABLED: &str = "side_question.enabled";

/// 配置键：侧问问题允许的最大字符数。
pub const KEY_SIDE_QUESTION_MAX_QUESTION_CHARS: &str = "side_question.max_question_chars";

/// 配置键：侧问单次模型输出 token 上限。
pub const KEY_SIDE_QUESTION_MAX_OUTPUT_TOKENS: &str = "side_question.max_output_tokens";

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

pub(crate) const MAX_CONFIG_HISTORY_LIMIT: u32 = 1_000;

pub(crate) const CREDENTIAL_REF_PREFIX: &str = "credential:";
