//! 系统提示词装配输入、输出、诊断与端口定义。

use crate::harness::context::{EnvironmentContext, ProjectInstructions};
use crate::harness::provider::ToolDefinition;
use crate::harness::skills::SkillMetadata;

use super::super::template::PromptVariables;

/// 单次系统提示词装配输入。
#[derive(Debug, Clone)]
pub struct PromptAssemblyInput {
    /// 会话标识（用于 section 缓存隔离）。
    pub session_id: String,
    /// 模式标识（code/work/design/team/general）。
    pub mode: String,
    /// 身份提示词。
    pub identity: String,
    /// 风格模板标识（`prompt_template`）。
    pub style_template: String,
    /// 装配模板（含 `{{section}}` 占位符）。
    pub assembly_template: String,
    /// 用户个人身份与偏好。
    pub user_identity: String,
    /// 工作区路径。
    pub workspace: String,
    /// 显式授权的附加工作目录（仅展示，不触发项目配置发现）。
    pub additional_dirs: Vec<String>,
    /// 运行平台。
    pub platform: String,
    /// 终端 shell。
    pub shell: String,
    /// 当前 UTC 日期。
    pub date: String,
    /// Git 分支/提交。
    pub git_branch: Option<String>,
    /// Git 脏状态。
    pub git_dirty: Option<bool>,
    /// 当前可见工具声明。
    pub tools: Vec<ToolDefinition>,
    /// 尚未加载的延迟工具数量（用于 tools section 提示）。
    pub deferred_tool_count: usize,
    /// 当前可见 Skill 索引。
    pub skills: Vec<SkillMetadata>,
    /// 因预算未列入技能索引的技能数量。
    pub omitted_skills: usize,
    /// 项目指令。
    pub project_instructions: Option<ProjectInstructions>,
}

/// 单个 section 的装配诊断。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptSectionTrace {
    /// section 名称。
    pub name: String,
    /// 是否产生内容。
    pub included: bool,
    /// 渲染后字符数。
    pub chars: usize,
}

/// 系统提示词装配结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptAssemblyOutput {
    /// 最终系统提示词。
    pub system_prompt: String,
    /// 各 section 诊断（按模板首次出现顺序）。
    pub sections: Vec<PromptSectionTrace>,
}

/// 系统提示词分节装配端口。
pub trait PromptAssembler: Send + Sync {
    /// 按模板装配系统提示词。
    fn assemble(&self, input: &PromptAssemblyInput) -> PromptAssemblyOutput;
}

/// 构造不带工具/Skill/项目指令的装配输入（设置预览与辅助场景使用）。
pub fn plain_assembly_input(
    session_id: &str,
    mode: &str,
    identity: &str,
    style_template: &str,
    assembly_template: &str,
    user_identity: &str,
    workspace: &str,
) -> PromptAssemblyInput {
    PromptAssemblyInput {
        session_id: session_id.to_owned(),
        mode: mode.to_owned(),
        identity: identity.to_owned(),
        style_template: style_template.to_owned(),
        assembly_template: assembly_template.to_owned(),
        user_identity: user_identity.to_owned(),
        workspace: workspace.to_owned(),
        additional_dirs: Vec::new(),
        platform: PromptVariables::detect_platform().to_owned(),
        shell: String::new(),
        date: PromptVariables::today_utc(),
        git_branch: None,
        git_dirty: None,
        tools: Vec::new(),
        deferred_tool_count: 0,
        skills: Vec::new(),
        omitted_skills: 0,
        project_instructions: None,
    }
}

/// 从环境上下文填充工作区、平台、shell、日期与 Git 字段。
pub fn apply_environment(input: &mut PromptAssemblyInput, environment: &EnvironmentContext) {
    if !environment.workspace.trim().is_empty() {
        input.workspace = environment.workspace.clone();
    }
    if !environment.platform.trim().is_empty() {
        input.platform = environment.platform.clone();
    }
    if !environment.shell.trim().is_empty() {
        input.shell = environment.shell.clone();
    }
    if !environment.date_utc.trim().is_empty() {
        input.date = environment.date_utc.clone();
    }
    input.git_branch = environment.git_branch.clone();
    input.git_dirty = environment.git_dirty;
}
