//! 内置 code/work/design/team 四类模式能力包。

use oc_protocol::tools;

use super::types::ModeCapability;

const DEFAULT_AGENT_PROFILE: &str = "react";

/// 返回全部内置模式能力包（顺序稳定）。
pub fn builtin_modes() -> Vec<ModeCapability> {
    vec![code_mode(), work_mode(), design_mode(), team_mode()]
}

fn code_mode() -> ModeCapability {
    ModeCapability {
        id: oc_protocol::modes::CODE.to_owned(),
        description: "编码模式：完整本地开发、检索、命令与协作工具".to_owned(),
        prompt_template: "code".to_owned(),
        default_agent_profile: DEFAULT_AGENT_PROFILE.to_owned(),
        allowed_tools: None,
        ui_surface: Some("code".to_owned()),
    }
}

fn work_mode() -> ModeCapability {
    ModeCapability {
        id: oc_protocol::modes::WORK.to_owned(),
        description: "办公与写作模式：文档读写、资料检索、记忆与任务板".to_owned(),
        prompt_template: "work".to_owned(),
        default_agent_profile: DEFAULT_AGENT_PROFILE.to_owned(),
        allowed_tools: Some(strings(&[
            tools::READ_FILE,
            tools::WRITE_FILE,
            tools::EDIT_FILE,
            tools::DELETE_FILE,
            tools::MOVE_FILE,
            tools::LIST_DIR,
            tools::GLOB,
            tools::GREP,
            tools::WEB_FETCH,
            tools::WEB_SEARCH,
            tools::TODO_WRITE,
            tools::ASK_USER_QUESTION,
            tools::REMEMBER,
            tools::FORGET,
            tools::MEMORY_SEARCH,
            tools::LOAD_SKILL,
            tools::TOOL_SEARCH,
            tools::SKILL_SEARCH,
            tools::TASK_CREATE,
            tools::TASK_GET,
            tools::TASK_UPDATE,
            tools::TASK_CLAIM,
            tools::TASK_LIST,
            tools::GET_GOAL,
            tools::CREATE_GOAL,
            tools::UPDATE_GOAL,
        ])),
        ui_surface: Some("work".to_owned()),
    }
}

fn design_mode() -> ModeCapability {
    ModeCapability {
        id: oc_protocol::modes::DESIGN.to_owned(),
        description: "设计模式：设计资料检索、界面文件编辑、构建命令与待办管理".to_owned(),
        prompt_template: "design".to_owned(),
        default_agent_profile: DEFAULT_AGENT_PROFILE.to_owned(),
        allowed_tools: Some(strings(&[
            tools::READ_FILE,
            tools::WRITE_FILE,
            tools::EDIT_FILE,
            tools::DELETE_FILE,
            tools::MOVE_FILE,
            tools::LIST_DIR,
            tools::GLOB,
            tools::GREP,
            tools::RUN_COMMAND,
            tools::WEB_FETCH,
            tools::WEB_SEARCH,
            tools::TODO_WRITE,
            tools::ASK_USER_QUESTION,
            tools::REMEMBER,
            tools::FORGET,
            tools::MEMORY_SEARCH,
            tools::LOAD_SKILL,
            tools::TOOL_SEARCH,
            tools::SKILL_SEARCH,
            tools::BACKGROUND_START,
            tools::BACKGROUND_LIST,
            tools::BACKGROUND_OUTPUT,
            tools::BACKGROUND_KILL,
            tools::GET_GOAL,
            tools::CREATE_GOAL,
            tools::UPDATE_GOAL,
        ])),
        ui_surface: Some("design".to_owned()),
    }
}

fn team_mode() -> ModeCapability {
    ModeCapability {
        id: oc_protocol::modes::TEAM.to_owned(),
        description: "团队模式：共享任务板、队友编排、子代理与完整协作工具".to_owned(),
        prompt_template: "code".to_owned(),
        default_agent_profile: DEFAULT_AGENT_PROFILE.to_owned(),
        allowed_tools: None,
        ui_surface: Some("team".to_owned()),
    }
}

fn strings(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}
