//! 工具注册表与内置工具装配。

use std::collections::BTreeMap;
use std::sync::{Arc, RwLock};

use crate::domain::repositories::SpillRepository;
use crate::harness::background::BackgroundTaskManager;
use crate::harness::goal::GoalManager;
use crate::harness::memory::{MemoryRetriever, MemoryStore};
use crate::harness::provider::ToolDefinition;
use crate::harness::question::QuestionGateway;
use crate::harness::search::{RipgrepSearch, SearchBackend};
use crate::harness::skills::SkillCatalog;
use crate::harness::todo::InMemorySessionTodoRepository;
use crate::harness::web::{
    CompositeWebSearchBackend, ReqwestWebFetcher, WebFetcher, WebSearchBackend,
};

use super::ask_user_question::AskUserQuestionTool;
use super::background::{
    BackgroundKillTool, BackgroundListTool, BackgroundOutputTool, BackgroundStartTool,
    BackgroundWaitTool,
};
use super::command::RunCommandTool;
use super::contract::{Tool, ToolRegistry, ToolSpec};
use super::delete::DeleteFileTool;
use super::edit::EditFileTool;
use super::fs::{StdWorkspaceFs, WorkspaceFs};
use super::glob::GlobTool;
use super::goal::{CreateGoalTool, GetGoalTool, UpdateGoalTool};
use super::grep::GrepTool;
use super::list::ListDirTool;
use super::load_skill::LoadSkillTool;
use super::memory::{ForgetTool, MemorySearchTool, RememberTool};
use super::move_file::MoveFileTool;
use super::read::ReadFileTool;
use super::read_spill::ReadSpillTool;
use super::tasks::{
    TaskClaimTool, TaskCreateTool, TaskDeleteTool, TaskGetTool, TaskListTool, TaskUpdateTool,
};
use super::todo::TodoWriteTool;
use super::web::{WebFetchTool, WebSearchTool};
use super::write::WriteFileTool;

/// 内置工具装配依赖：文件系统、搜索与 Web 端口均通过端口注入。
#[derive(Clone)]
pub struct BuiltinToolDeps {
    /// 工作区文件系统端口。
    pub fs: Arc<dyn WorkspaceFs>,
    /// 工作区搜索端口。
    pub search: Arc<dyn SearchBackend>,
    /// 网页抓取端口。
    pub web_fetcher: Arc<dyn WebFetcher>,
    /// Web 搜索端口。
    pub web_search: Arc<dyn WebSearchBackend>,
    /// 长期记忆写入端口；为空时不注册 remember/forget 工具。
    pub memory: Option<Arc<dyn MemoryStore>>,
    /// 长期记忆检索端口；为空时不注册 memory_search 工具。
    pub memory_retriever: Option<Arc<dyn MemoryRetriever>>,
    /// 技能目录端口；为空时不注册 load_skill 工具。
    pub skills: Option<Arc<dyn SkillCatalog>>,
    /// 会话任务仓储；为空时不注册 task_* 工具。
    pub tasks: Option<Arc<dyn crate::domain::repositories::TaskRepository>>,
    /// 会话待办仓储；独立装配时默认使用内存实现，Harness 注入 SQLite 实现。
    pub todos: Arc<dyn crate::domain::repositories::SessionTodoRepository>,
    /// 后台任务管理端口；为空时不注册 background_* 工具。
    pub background: Option<Arc<dyn BackgroundTaskManager>>,
    /// 用户提问网关端口；为空时不注册 ask_user_question 工具。
    pub question: Option<Arc<dyn QuestionGateway>>,
    /// 溢出内容仓储；为空时不注册 read_spill 工具。
    pub spills: Option<Arc<dyn SpillRepository>>,
    /// 会话目标管理端口；为空时不注册 get_goal/create_goal/update_goal 工具。
    pub goals: Option<Arc<dyn GoalManager>>,
}

impl Default for BuiltinToolDeps {
    fn default() -> Self {
        Self {
            fs: Arc::new(StdWorkspaceFs),
            search: Arc::new(RipgrepSearch),
            web_fetcher: Arc::new(ReqwestWebFetcher::new()),
            web_search: Arc::new(CompositeWebSearchBackend::builtin()),
            memory: None,
            memory_retriever: None,
            skills: None,
            tasks: None,
            todos: Arc::new(InMemorySessionTodoRepository::new()),
            background: None,
            question: None,
            spills: None,
            goals: None,
        }
    }
}

/// 内存工具注册表实现。
#[derive(Clone, Default)]
pub struct InMemoryToolRegistry {
    tools: Arc<RwLock<BTreeMap<String, Arc<dyn Tool>>>>,
}

impl InMemoryToolRegistry {
    /// 创建空注册表。
    pub fn new() -> Self {
        Self::default()
    }

    /// 使用默认端口装配首批 code 模式本地工具。
    pub fn builtin_code() -> Self {
        Self::builtin_code_with_deps(BuiltinToolDeps::default())
    }

    /// 使用自定义搜索后端装配内置工具（文件系统使用标准实现）。
    pub fn builtin_code_with_search(search: Arc<dyn SearchBackend>) -> Self {
        Self::builtin_code_with_deps(BuiltinToolDeps {
            search,
            ..BuiltinToolDeps::default()
        })
    }

    /// 使用显式依赖装配首批 code 模式本地工具。
    pub fn builtin_code_with_deps(deps: BuiltinToolDeps) -> Self {
        let registry = Self::new();
        registry.register_builtin_tools(deps);
        registry
    }

    /// 把内置工具注册到当前注册表（组合根可先建表再注入依赖）。
    pub fn register_builtin_tools(&self, deps: BuiltinToolDeps) {
        let BuiltinToolDeps {
            fs,
            search,
            web_fetcher,
            web_search,
            memory,
            memory_retriever,
            skills,
            tasks,
            todos,
            background,
            question,
            spills,
            goals,
        } = deps;
        let tools = base_tools(fs, search, web_fetcher, web_search, todos)
            .into_iter()
            .chain(feature_tools(FeatureToolDeps {
                memory,
                memory_retriever,
                skills,
                tasks,
                background,
                question,
                spills,
                goals,
            }));
        for tool in tools {
            ToolRegistry::register(self, tool);
        }
    }

    /// 以链式方式追加一个工具。
    pub fn with_tool(self, tool: Arc<dyn Tool>) -> Self {
        ToolRegistry::register(&self, tool);
        self
    }
}

struct FeatureToolDeps {
    memory: Option<Arc<dyn MemoryStore>>,
    memory_retriever: Option<Arc<dyn MemoryRetriever>>,
    skills: Option<Arc<dyn SkillCatalog>>,
    tasks: Option<Arc<dyn crate::domain::repositories::TaskRepository>>,
    background: Option<Arc<dyn BackgroundTaskManager>>,
    question: Option<Arc<dyn QuestionGateway>>,
    spills: Option<Arc<dyn SpillRepository>>,
    goals: Option<Arc<dyn GoalManager>>,
}

fn base_tools(
    fs: Arc<dyn WorkspaceFs>,
    search: Arc<dyn SearchBackend>,
    web_fetcher: Arc<dyn WebFetcher>,
    web_search: Arc<dyn WebSearchBackend>,
    todos: Arc<dyn crate::domain::repositories::SessionTodoRepository>,
) -> Vec<Arc<dyn Tool>> {
    vec![
        Arc::new(ReadFileTool::new(Arc::clone(&fs))),
        Arc::new(WriteFileTool::new(Arc::clone(&fs))),
        Arc::new(EditFileTool::new(Arc::clone(&fs))),
        Arc::new(DeleteFileTool::new(Arc::clone(&fs))),
        Arc::new(MoveFileTool::new(Arc::clone(&fs))),
        Arc::new(ListDirTool::new(Arc::clone(&fs))),
        Arc::new(GlobTool::new(Arc::clone(&search))),
        Arc::new(GrepTool::new(search)),
        Arc::new(RunCommandTool),
        Arc::new(TodoWriteTool::new(todos)),
        Arc::new(WebFetchTool::new(web_fetcher)),
        Arc::new(WebSearchTool::new(web_search)),
    ]
}

fn feature_tools(deps: FeatureToolDeps) -> Vec<Arc<dyn Tool>> {
    let mut tools: Vec<Arc<dyn Tool>> = Vec::new();
    if let Some(store) = deps.memory {
        tools.push(Arc::new(RememberTool::new(Arc::clone(&store))));
        tools.push(Arc::new(ForgetTool::new(store)));
    }
    if let Some(retriever) = deps.memory_retriever {
        tools.push(Arc::new(MemorySearchTool::new(retriever)));
    }
    if let Some(catalog) = deps.skills {
        tools.push(Arc::new(LoadSkillTool::new(catalog)));
    }
    if let Some(repository) = deps.tasks {
        tools.push(Arc::new(TaskCreateTool::new(Arc::clone(&repository))));
        tools.push(Arc::new(TaskGetTool::new(Arc::clone(&repository))));
        tools.push(Arc::new(TaskUpdateTool::new(Arc::clone(&repository))));
        tools.push(Arc::new(TaskClaimTool::new(Arc::clone(&repository))));
        tools.push(Arc::new(TaskListTool::new(Arc::clone(&repository))));
        tools.push(Arc::new(TaskDeleteTool::new(repository)));
    }
    if let Some(manager) = deps.background {
        tools.push(Arc::new(BackgroundStartTool::new(Arc::clone(&manager))));
        tools.push(Arc::new(BackgroundListTool::new(Arc::clone(&manager))));
        tools.push(Arc::new(BackgroundOutputTool::new(Arc::clone(&manager))));
        tools.push(Arc::new(BackgroundKillTool::new(Arc::clone(&manager))));
        tools.push(Arc::new(BackgroundWaitTool::new(manager)));
    }
    if let Some(gateway) = deps.question {
        tools.push(Arc::new(AskUserQuestionTool::new(gateway)));
    }
    if let Some(spills) = deps.spills {
        tools.push(Arc::new(ReadSpillTool::new(spills)));
    }
    if let Some(goals) = deps.goals {
        tools.push(Arc::new(GetGoalTool::new(Arc::clone(&goals))));
        tools.push(Arc::new(CreateGoalTool::new(Arc::clone(&goals))));
        tools.push(Arc::new(UpdateGoalTool::new(goals)));
    }
    tools
}

impl ToolRegistry for InMemoryToolRegistry {
    fn register(&self, tool: Arc<dyn Tool>) {
        self.tools
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(tool.name().to_owned(), tool);
    }

    fn unregister(&self, name: &str) -> bool {
        self.tools
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(name)
            .is_some()
    }

    fn get(&self, name: &str) -> Option<Arc<dyn Tool>> {
        self.tools
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(name)
            .cloned()
    }

    fn definitions(&self) -> Vec<ToolDefinition> {
        self.tools
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .values()
            .map(|tool| ToolDefinition {
                name: tool.name().to_owned(),
                description: tool.description().to_owned(),
                parameters: tool.parameters_schema(),
            })
            .collect()
    }

    fn specs(&self) -> Vec<ToolSpec> {
        self.tools
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .values()
            .map(|tool| tool.spec())
            .collect()
    }

    fn names(&self) -> Vec<String> {
        self.tools
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .keys()
            .cloned()
            .collect()
    }

    fn snapshot(&self) -> Vec<Arc<dyn Tool>> {
        self.tools
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .values()
            .cloned()
            .collect()
    }
}
