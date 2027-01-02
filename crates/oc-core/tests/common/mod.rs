//! `oc-core` 集成测试共享夹具。
//!
//! 按 `docs/standards/testing.md`，跨测试文件复用的 mock、临时目录、会话初始化
//! 与断言辅助统一收敛到 `tests/common/`，各领域测试文件通过 `mod common;` 引入。

#![allow(dead_code)]

pub mod config_support;
pub mod cron_support;
pub mod eval_support;
pub mod goal_support;
pub mod harness_support;
pub mod mcp;
pub mod mcp_handlers;
pub mod overflow_support;
pub mod subagent_support;
pub mod team_approval_support;
pub mod team_support;
pub mod telemetry_otel;
pub mod web_search;
pub mod worktree_support;

use std::fs;
use std::path::{Path, PathBuf};

use oc_core::{ConnectionState, CoreService, Repositories, SqliteDatabase};
use oc_protocol::{
    ClientInfo, CreateSessionParams, InitializeParams, PROTOCOL_VERSION, RequestId, RpcRequest,
    capabilities, methods,
};

/// 测试用 Core 认证令牌。
pub const TEST_AUTH_TOKEN: &str = "secret-token";

/// 创建带随机后缀的临时测试根目录。
pub fn temp_root(prefix: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("{prefix}-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&root).expect("创建临时测试目录");
    root
}

/// 打开内存数据库并返回仓储集合。
pub async fn in_memory_repositories() -> Repositories {
    SqliteDatabase::open_in_memory()
        .await
        .expect("打开内存库")
        .repositories()
}

/// 创建数据库、注册 `demo` 项目并创建一个测试会话。
pub async fn setup_session(root: &Path) -> (Repositories, String) {
    let project_path = root.join("project");
    fs::create_dir_all(&project_path).expect("创建项目目录");
    let database = SqliteDatabase::open(root.join("core.db"))
        .await
        .expect("打开数据库");
    let repositories = database.repositories();
    let project = repositories
        .projects
        .add_project(
            project_path.to_string_lossy().into_owned(),
            "demo".to_owned(),
        )
        .await
        .expect("注册项目");
    let session = repositories
        .sessions
        .create_session(CreateSessionParams {
            project_id: project.id,
            title: "test".to_owned(),
            mode: None,
            agent_profile: None,
            cwd: None,
            additional_dirs: Vec::new(),
            worktree: None,
        })
        .await
        .expect("创建会话");
    (repositories, session.id)
}

/// 以包含 turn 与审批能力的客户端身份完成 `initialize` 握手。
pub async fn initialized_state(service: &CoreService) -> ConnectionState {
    let mut state = ConnectionState::default();
    let response = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(1),
                methods::INITIALIZE,
                &InitializeParams {
                    protocol_version: PROTOCOL_VERSION.to_owned(),
                    client: ClientInfo {
                        name: "test-client".to_owned(),
                        version: "0.1.0".to_owned(),
                    },
                    capabilities: vec![
                        capabilities::AGENT_TURN.to_owned(),
                        capabilities::TOOL_APPROVAL.to_owned(),
                    ],
                    auth_token: TEST_AUTH_TOKEN.to_owned(),
                },
            )
            .expect("构造 initialize 请求"),
        )
        .await;
    assert!(response.error.is_none(), "initialize 应成功");
    state
}
