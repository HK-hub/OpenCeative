//! code 模式默认策略规则。
//!
//! 只读工具默认放行；写入、删除、移动与命令执行默认进入审批；
//! 未知工具继续按风险等级兜底，高风险不会静默放行。

use oc_protocol::tools;

use super::rules::PolicyRule;
use super::types::PolicyAction;

const DEFAULT_PRIORITY: i32 = 0;
const READ_ONLY_TOOLS: [&str; 6] = [
    tools::READ_FILE,
    tools::LIST_DIR,
    tools::GLOB,
    tools::GREP,
    tools::TODO_WRITE,
    tools::LOAD_SKILL,
];
const MUTATING_TOOLS: [&str; 5] = [
    tools::WRITE_FILE,
    tools::EDIT_FILE,
    tools::DELETE_FILE,
    tools::MOVE_FILE,
    tools::RUN_COMMAND,
];
const MEMORY_TOOLS: [&str; 2] = [tools::REMEMBER, tools::FORGET];
const TASK_TOOLS: [&str; 5] = [
    tools::TASK_CREATE,
    tools::TASK_GET,
    tools::TASK_UPDATE,
    tools::TASK_LIST,
    tools::TASK_CLAIM,
];
/// 后台任务管理工具：只读/终止操作默认放行；启动仍按风险等级进入审批。
const BACKGROUND_MANAGEMENT_TOOLS: [&str; 3] = [
    tools::BACKGROUND_LIST,
    tools::BACKGROUND_OUTPUT,
    tools::BACKGROUND_KILL,
];
/// 子代理委派工具：消耗模型预算并可能修改工作区，默认进入审批。
const SUBAGENT_DELEGATION_TOOLS: [&str; 1] = [tools::SUBAGENT];
/// 后台子代理管理工具：查询/等待/终止当前会话的子代理，默认放行。
const SUBAGENT_MANAGEMENT_TOOLS: [&str; 3] = [
    tools::SUBAGENT_LIST,
    tools::SUBAGENT_WAIT,
    tools::SUBAGENT_KILL,
];
/// 定时任务创建工具：安排未来自动执行 turn，默认进入审批。
const CRON_CREATE_TOOLS: [&str; 1] = [tools::CRON_CREATE];
/// 定时任务查询/删除工具：仅操作当前会话的调度，默认放行。
const CRON_MANAGEMENT_TOOLS: [&str; 2] = [tools::CRON_LIST, tools::CRON_DELETE];
/// 团队创建工具：启动持久队友并消耗模型预算，默认进入审批。
const TEAM_CREATE_TOOLS: [&str; 1] = [tools::SPAWN_TEAMMATE];
/// 团队关闭工具：结束持久队友的参与，默认进入审批。
const TEAM_SHUTDOWN_TOOLS: [&str; 1] = [tools::SHUTDOWN_TEAMMATE];
/// 团队协作工具：当前团队内消息、收件箱与成员列表，默认放行。
const TEAM_MANAGEMENT_TOOLS: [&str; 6] = [
    tools::SEND_MESSAGE,
    tools::CHECK_INBOX,
    tools::TEAM_LIST,
    tools::SHUTDOWN_RESPONSE,
    tools::SUBMIT_PLAN,
    tools::PLAN_APPROVAL_RESPONSE,
];

/// 构造 code 模式默认声明式规则集合。
pub fn default_code_rules() -> Vec<PolicyRule> {
    let mut rules = default_rules(&READ_ONLY_TOOLS, PolicyAction::Allow, "只读工具");
    rules.extend(default_rules(
        &MUTATING_TOOLS,
        PolicyAction::Ask,
        "变更型工具",
    ));
    rules.extend(default_rules(
        &MEMORY_TOOLS,
        PolicyAction::Allow,
        "本地记忆工具",
    ));
    rules.extend(default_rules(
        &TASK_TOOLS,
        PolicyAction::Allow,
        "本地任务板工具",
    ));
    rules.extend(default_rules(
        &BACKGROUND_MANAGEMENT_TOOLS,
        PolicyAction::Allow,
        "后台任务管理工具",
    ));
    rules.extend(default_rules(
        &SUBAGENT_DELEGATION_TOOLS,
        PolicyAction::Ask,
        "子代理委派工具",
    ));
    rules.extend(default_rules(
        &SUBAGENT_MANAGEMENT_TOOLS,
        PolicyAction::Allow,
        "后台子代理管理工具",
    ));
    rules.extend(default_rules(
        &CRON_CREATE_TOOLS,
        PolicyAction::Ask,
        "定时任务创建工具",
    ));
    rules.extend(default_rules(
        &CRON_MANAGEMENT_TOOLS,
        PolicyAction::Allow,
        "定时任务管理工具",
    ));
    rules.extend(default_rules(
        &TEAM_CREATE_TOOLS,
        PolicyAction::Ask,
        "团队创建工具",
    ));
    rules.extend(default_rules(
        &TEAM_SHUTDOWN_TOOLS,
        PolicyAction::Ask,
        "团队关闭工具",
    ));
    rules.extend(default_rules(
        &TEAM_MANAGEMENT_TOOLS,
        PolicyAction::Allow,
        "团队协作工具",
    ));
    rules
}

fn default_rules(tools: &[&str], action: PolicyAction, kind: &str) -> Vec<PolicyRule> {
    tools
        .iter()
        .enumerate()
        .map(|(index, tool)| {
            let prefix = match action {
                PolicyAction::Allow => "default:allow",
                PolicyAction::Ask => "default:ask",
                PolicyAction::Deny => "default:deny",
            };
            let reason = match action {
                PolicyAction::Allow => format!("{kind} {tool} 默认放行"),
                PolicyAction::Ask => format!("{kind} {tool} 需要人工审批"),
                PolicyAction::Deny => format!("{kind} {tool} 默认拒绝"),
            };
            PolicyRule::tool(format!("{prefix}:{index}:{tool}"), *tool, action, reason)
                .with_priority(DEFAULT_PRIORITY)
        })
        .collect()
}
