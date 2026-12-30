//! 把配置中心解析结果中显式覆盖的字段叠加到基础设置上。

use crate::harness::settings::HarnessSettings;

/// 仅用与代码默认值不同的字段覆盖 `base`，保留调用方传入的自定义基线。
pub(super) fn overlay_explicit(base: &mut HarnessSettings, resolved: &HarnessSettings) {
    let defaults = HarnessSettings::default();
    macro_rules! overlay {
        ($($field:ident),+ $(,)?) => {
            $(
                if resolved.$field != defaults.$field {
                    base.$field = resolved.$field.clone();
                }
            )+
        };
    }
    overlay!(
        default_model,
        prompt_template,
        identity_prompt,
        prompt_override,
        agent,
        command_timeout_ms,
        command_pty_cols,
        command_pty_rows,
        command_pty_max_capture_bytes,
        command_shell,
        command_shell_path,
        max_file_read_bytes,
        max_tool_output_chars,
        max_list_entries,
        auto_compact,
        context_window_tokens,
        reserve_tokens,
        keep_recent_tokens,
        max_compaction_input_chars,
        compaction_model,
        tool_result_keep_recent,
        tool_result_prune_chars,
        prompt_cache_enabled,
        exact_token_counting,
        parallel_tool_calls,
        max_parallel_tool_calls,
        stop_hook_block_cap,
        background,
        subagent,
        cron,
        team,
        worktree,
        mcp,
        outbox,
        recovery,
        telemetry,
        skills,
        memory,
        web_fetch_timeout_ms,
        web_fetch_max_bytes,
        web_fetch_max_chars,
        web_fetch_max_redirects,
        web_fetch_user_agent,
        web_search,
        permission,
        hooks,
        prompts,
        question,
        tool_search,
        goal,
    );
}
