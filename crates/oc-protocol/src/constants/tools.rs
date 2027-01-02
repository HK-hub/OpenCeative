//! 内置工具名称，策略、注册表与插件必须引用同一组常量。
/// 读取工作区文件。
pub const READ_FILE: &str = "read_file";
/// 创建或覆盖工作区文件。
pub const WRITE_FILE: &str = "write_file";
/// 按精确文本替换编辑文件。
pub const EDIT_FILE: &str = "edit_file";
/// 删除单个文件。
pub const DELETE_FILE: &str = "delete_file";
/// 移动或重命名文件。
pub const MOVE_FILE: &str = "move_file";
/// 列出目录内容。
pub const LIST_DIR: &str = "list_dir";
/// 按模式匹配路径。
pub const GLOB: &str = "glob";
/// 在工作区中检索文本。
pub const GREP: &str = "grep";
/// 启动本地进程执行命令。
pub const RUN_COMMAND: &str = "run_command";
/// 获取指定 URL 内容。
pub const WEB_FETCH: &str = "web_fetch";
/// 搜索公开网页。
pub const WEB_SEARCH: &str = "web_search";
/// 维护会话任务清单。
pub const TODO_WRITE: &str = "todo_write";
/// 写入或更新一条跨会话记忆。
pub const REMEMBER: &str = "remember";
/// 按标识删除一条记忆。
pub const FORGET: &str = "forget";
/// 搜索跨会话长期记忆。
pub const MEMORY_SEARCH: &str = "memory_search";
/// 按名称加载 Skill 完整指令（渐进式披露第二层）。
pub const LOAD_SKILL: &str = "load_skill";
/// 搜索并激活延迟工具（MCP/插件等）。
pub const TOOL_SEARCH: &str = "tool_search";
/// 搜索或列出模型可见技能（不返回正文）。
pub const SKILL_SEARCH: &str = "skill_search";
/// 向用户发起结构化问题并等待回答。
pub const ASK_USER_QUESTION: &str = "ask_user_question";
/// 读取当前会话目标状态。
pub const GET_GOAL: &str = "get_goal";
/// 在用户明确要求时创建会话目标。
pub const CREATE_GOAL: &str = "create_goal";
/// 更新目标状态（完成/阻塞/暂停）。
pub const UPDATE_GOAL: &str = "update_goal";
/// 按溢出引用分页读取被截断的完整工具输出。
pub const READ_SPILL: &str = "read_spill";
/// 创建一条会话任务（可带依赖）。
pub const TASK_CREATE: &str = "task_create";
/// 更新任务状态。
pub const TASK_UPDATE: &str = "task_update";
/// 列出会话任务。
pub const TASK_LIST: &str = "task_list";
/// 认领任务（指定任务或自动领取下一个可认领任务）。
pub const TASK_CLAIM: &str = "task_claim";
/// 删除一条任务（仍被其他任务依赖时拒绝）。
pub const TASK_DELETE: &str = "task_delete";
/// 创建任务级 Git worktree（可绑定 pending 任务）。
pub const CREATE_WORKTREE: &str = "create_worktree";
/// 移除任务级 Git worktree（默认拒绝脏工作区）。
pub const REMOVE_WORKTREE: &str = "remove_worktree";
/// 保留任务级 Git worktree（标记 kept）。
pub const KEEP_WORKTREE: &str = "keep_worktree";
/// 合并 worktree 分支到当前仓库分支。
pub const MERGE_WORKTREE: &str = "merge_worktree";
/// 为 worktree 分支创建 Pull Request。
pub const CREATE_WORKTREE_PR: &str = "create_worktree_pr";
/// 清理已无改动且未保留的 worktree。
pub const CLEANUP_WORKTREES: &str = "cleanup_worktrees";
/// 列出 MCP 服务器提供的资源（可按 server 过滤）。
pub const LIST_MCP_RESOURCES: &str = "list_mcp_resources";
/// 列出 MCP 服务器的资源 URI 模板（可按 server 过滤）。
pub const LIST_MCP_RESOURCE_TEMPLATES: &str = "list_mcp_resource_templates";
/// 按 URI 读取 MCP 资源内容。
pub const READ_MCP_RESOURCE: &str = "read_mcp_resource";
/// 列出 MCP 服务器提供的提示词模板（可按 server 过滤）。
pub const LIST_MCP_PROMPTS: &str = "list_mcp_prompts";
/// 获取 MCP 提示词渲染后的消息。
pub const GET_MCP_PROMPT: &str = "get_mcp_prompt";
/// 读取单条任务详情。
pub const TASK_GET: &str = "task_get";
/// 启动一个后台任务（长耗时命令）。
pub const BACKGROUND_START: &str = "background_start";
/// 列出当前会话的后台任务。
pub const BACKGROUND_LIST: &str = "background_list";
/// 读取后台任务输出的增量片段。
pub const BACKGROUND_OUTPUT: &str = "background_output";
/// 终止一个后台任务。
pub const BACKGROUND_KILL: &str = "background_kill";
/// 批量等待后台任务进入终态。
pub const BACKGROUND_WAIT: &str = "background_wait";
/// 委派一个独立上下文的子代理执行任务（可同步或后台）。
pub const SUBAGENT: &str = "subagent";
/// 列出当前会话创建的后台子代理及其状态。
pub const SUBAGENT_LIST: &str = "subagent_list";
/// 有界等待后台子代理结束并取回结果。
pub const SUBAGENT_WAIT: &str = "subagent_wait";
/// 终止一个运行中的后台子代理。
pub const SUBAGENT_KILL: &str = "subagent_kill";
/// 续聊一个已完成/空闲的子代理会话（复用其历史上下文）。
pub const SUBAGENT_RESUME: &str = "subagent_resume";
/// 创建一条定时提示词调度（cron 或一次性）。
pub const CRON_CREATE: &str = "cron_create";
/// 列出当前会话的定时任务。
pub const CRON_LIST: &str = "cron_list";
/// 删除当前会话的一条定时任务。
pub const CRON_DELETE: &str = "cron_delete";
/// 暂停当前会话的一条定时任务。
pub const CRON_PAUSE: &str = "cron_pause";
/// 恢复当前会话的一条已暂停定时任务。
pub const CRON_RESUME: &str = "cron_resume";
/// 更新当前会话的一条定时任务（表达式/提示词/时区/周期/名称）。
pub const CRON_UPDATE: &str = "cron_update";
/// 在当前 lead 会话下创建一个持久队友。
pub const SPAWN_TEAMMATE: &str = "spawn_teammate";
/// 向团队成员发送一条邮箱消息。
pub const SEND_MESSAGE: &str = "send_message";
/// 读取并消费当前会话的待处理邮箱消息。
pub const CHECK_INBOX: &str = "check_inbox";
/// 列出当前团队的 lead 与成员。
pub const TEAM_LIST: &str = "team_list";
/// lead 向指定 teammate 发起协作式关闭请求。
pub const SHUTDOWN_TEAMMATE: &str = "shutdown_teammate";
/// teammate 响应协作式关闭请求。
pub const SHUTDOWN_RESPONSE: &str = "shutdown_response";
/// teammate 提交计划并等待 lead 审批。
pub const SUBMIT_PLAN: &str = "submit_plan";
/// lead 批准或拒绝 teammate 提交的计划。
pub const PLAN_APPROVAL_RESPONSE: &str = "plan_approval_response";
