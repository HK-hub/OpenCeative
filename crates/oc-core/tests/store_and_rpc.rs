//! 验证 Core 的 SQLite 持久化、controller 租约、事件游标与 RPC 鉴权。

use std::fs;
use std::path::PathBuf;

use oc_core::{ConnectionState, CoreService, DEFAULT_EVENT_PAGE_LIMIT, SqliteDatabase};
use oc_protocol::{
    ClientInfo, ControllerClaimResult, ControllerMutationResult, CreateSessionParams, EventKind,
    HealthResult, InitializeParams, InitializeResult, ListEventsParams, PROTOCOL_VERSION,
    RequestId, RpcRequest, RuntimeStatus, WorktreeRef, capabilities, methods,
};

fn temp_root() -> PathBuf {
    let root =
        std::env::temp_dir().join(format!("opencreative-core-test-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&root).expect("temp root must be created");
    root
}

#[tokio::test]
async fn database_persists_sessions_controllers_and_event_cursors() {
    let root = temp_root();
    let project_path = root.join("project");
    let worktree_path = root.join("worktree-feature");
    fs::create_dir_all(&project_path).expect("project dir");

    let database = SqliteDatabase::open(root.join("core.db"))
        .await
        .expect("database opens");
    let repositories = database.repositories();
    let project = repositories
        .projects
        .add_project(
            project_path.to_string_lossy().into_owned(),
            "demo".to_owned(),
        )
        .await
        .expect("project is added");
    assert_eq!(
        project.path,
        fs::canonicalize(&project_path)
            .expect("canonical project path")
            .to_string_lossy()
    );

    let session = repositories
        .sessions
        .create_session(CreateSessionParams {
            project_id: project.id.clone(),
            title: "first session".to_owned(),
            mode: None,
            agent_profile: None,
            cwd: None,
            additional_dirs: Vec::new(),
            worktree: None,
        })
        .await
        .expect("session is created");
    assert_eq!(session.cwd, project.path);

    let branch_session = repositories
        .sessions
        .create_session(CreateSessionParams {
            project_id: project.id,
            title: "feature work".to_owned(),
            mode: None,
            agent_profile: None,
            cwd: None,
            additional_dirs: Vec::new(),
            worktree: Some(WorktreeRef {
                branch: "feat/protocol".to_owned(),
                base_branch: "main".to_owned(),
                path: worktree_path.to_string_lossy().into_owned(),
            }),
        })
        .await
        .expect("worktree session is created");
    assert_eq!(branch_session.cwd, worktree_path.to_string_lossy());
    assert_eq!(
        branch_session
            .worktree
            .as_ref()
            .map(|worktree| worktree.branch.as_str()),
        Some("feat/protocol")
    );

    let claim: ControllerClaimResult = repositories
        .controllers
        .claim_controller(&session.id, "client-a")
        .await
        .expect("first controller claim");
    assert!(claim.leased);
    assert_eq!(
        claim
            .controller
            .as_ref()
            .map(|controller| (controller.client_id.as_str(), controller.lease_epoch)),
        Some(("client-a", 1))
    );

    let conflict = repositories
        .controllers
        .claim_controller(&session.id, "client-b")
        .await
        .expect("conflicting claim is a valid result");
    assert!(!conflict.leased);
    assert_eq!(
        conflict
            .controller
            .as_ref()
            .map(|controller| controller.client_id.as_str()),
        Some("client-a")
    );

    let wrong_release = repositories
        .controllers
        .release_controller(&session.id, "client-b", 1)
        .await
        .expect("wrong client release is a valid result");
    assert!(!wrong_release.applied);

    let released: ControllerMutationResult = repositories
        .controllers
        .release_controller(&session.id, "client-a", 1)
        .await
        .expect("owner can release");
    assert!(released.applied);
    assert!(released.controller.is_none());

    let events = repositories
        .events
        .list_events(&session.id, 1, 1)
        .await
        .expect("events after first seq");
    assert_eq!(events.events.len(), 1);
    assert_eq!(events.events[0].seq, 2);
    assert_eq!(events.events[0].kind, EventKind::ControllerClaimed);
    assert_eq!(events.next_after_seq, 2);
    assert!(!events.requires_snapshot);

    let tail = repositories
        .events
        .list_events(&session.id, events.next_after_seq, DEFAULT_EVENT_PAGE_LIMIT)
        .await
        .expect("remaining events");
    assert_eq!(tail.events.len(), 1);
    assert_eq!(tail.events[0].seq, 3);
    assert_eq!(tail.events[0].kind, EventKind::ControllerReleased);
    assert_eq!(tail.next_after_seq, 3);
}

#[tokio::test]
async fn database_reopens_with_sessions_and_controllers_intact() {
    let root = temp_root();
    let project_path = root.join("project");
    fs::create_dir_all(&project_path).expect("project dir");
    let db_path = root.join("core.db");

    let (session_id, project_id) = {
        let database = SqliteDatabase::open(&db_path).await.expect("first open");
        let repositories = database.repositories();
        let project = repositories
            .projects
            .add_project(
                project_path.to_string_lossy().into_owned(),
                "demo".to_owned(),
            )
            .await
            .expect("project");
        let session = repositories
            .sessions
            .create_session(CreateSessionParams {
                project_id: project.id.clone(),
                title: "persisted".to_owned(),
                mode: None,
                agent_profile: None,
                cwd: None,
                additional_dirs: Vec::new(),
                worktree: None,
            })
            .await
            .expect("session");
        repositories
            .controllers
            .claim_controller(&session.id, "client-a")
            .await
            .expect("claim");
        (session.id, project.id)
    };

    let reopened = SqliteDatabase::open(&db_path).await.expect("second open");
    let repositories = reopened.repositories();
    let projects = repositories
        .projects
        .list_projects()
        .await
        .expect("projects");
    assert_eq!(projects.len(), 1);
    assert_eq!(projects[0].id, project_id);
    let sessions = repositories
        .sessions
        .list_sessions()
        .await
        .expect("sessions");
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].id, session_id);
    assert_eq!(
        sessions[0]
            .controller
            .as_ref()
            .map(|controller| controller.client_id.as_str()),
        Some("client-a")
    );
}

#[tokio::test]
async fn rpc_requires_valid_initialize_before_health() {
    let service = CoreService::new(
        SqliteDatabase::open_in_memory()
            .await
            .expect("memory database")
            .repositories(),
        "secret-token".to_owned(),
        "0.1.0".to_owned(),
    )
    .expect("core config is valid");
    let mut state = ConnectionState::default();

    let unauthorized = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(1),
                methods::RUNTIME_HEALTH,
                &serde_json::json!({}),
            )
            .expect("request"),
        )
        .await;
    assert_eq!(
        unauthorized.error.as_ref().map(|error| error.code),
        Some(oc_protocol::JsonRpcErrorCode::UNAUTHORIZED)
    );

    let wrong_token = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(2),
                methods::INITIALIZE,
                &InitializeParams {
                    protocol_version: PROTOCOL_VERSION.to_owned(),
                    client: ClientInfo {
                        name: "test".to_owned(),
                        version: "0.1.0".to_owned(),
                    },
                    capabilities: Vec::new(),
                    auth_token: "wrong-token".to_owned(),
                },
            )
            .expect("request"),
        )
        .await;
    assert_eq!(
        wrong_token.error.as_ref().map(|error| error.code),
        Some(oc_protocol::JsonRpcErrorCode::UNAUTHORIZED)
    );

    let wrong_version = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(3),
                methods::INITIALIZE,
                &InitializeParams {
                    protocol_version: "old".to_owned(),
                    client: ClientInfo {
                        name: "test".to_owned(),
                        version: "0.1.0".to_owned(),
                    },
                    capabilities: Vec::new(),
                    auth_token: "secret-token".to_owned(),
                },
            )
            .expect("request"),
        )
        .await;
    assert_eq!(
        wrong_version.error.as_ref().map(|error| error.code),
        Some(oc_protocol::JsonRpcErrorCode::PROTOCOL_VERSION_MISMATCH)
    );

    let initialized = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(4),
                methods::INITIALIZE,
                &InitializeParams {
                    protocol_version: PROTOCOL_VERSION.to_owned(),
                    client: ClientInfo {
                        name: "test".to_owned(),
                        version: "0.1.0".to_owned(),
                    },
                    capabilities: vec![capabilities::EVENTS_CURSOR.to_owned()],
                    auth_token: "secret-token".to_owned(),
                },
            )
            .expect("request"),
        )
        .await;
    let init_result: InitializeResult =
        serde_json::from_value(initialized.result.clone().expect("initialize succeeds"))
            .expect("initialize result");
    assert_eq!(init_result.protocol_version, PROTOCOL_VERSION);
    assert!(
        init_result
            .capabilities
            .contains(&capabilities::EVENTS_CURSOR.to_owned())
    );
    assert!(
        !serde_json::to_string(&initialized)
            .expect("serialize")
            .contains("secret-token")
    );

    let health = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(5),
                methods::RUNTIME_HEALTH,
                &serde_json::json!({}),
            )
            .expect("request"),
        )
        .await;
    let health: HealthResult =
        serde_json::from_value(health.result.expect("health succeeds")).expect("health result");
    assert_eq!(
        health,
        HealthResult {
            status: RuntimeStatus::Ready,
            database_ready: true,
            session_count: 0,
            sandboxed: false,
            execution_environment: "native".to_owned(),
        }
    );

    let list_events = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(6),
                methods::EVENT_LIST,
                &ListEventsParams {
                    session_id: "missing".to_owned(),
                    after_seq: 0,
                    limit: None,
                },
            )
            .expect("request"),
        )
        .await;
    assert_eq!(
        list_events.error.as_ref().map(|error| error.code),
        Some(oc_protocol::JsonRpcErrorCode::NOT_FOUND)
    );
}
