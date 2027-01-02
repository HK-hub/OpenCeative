//! 用户问题组仓储契约测试：持久化、状态条件迁移与跨重启读取。

mod common;

use common::{setup_session, temp_root};
use oc_core::SqliteDatabase;
use oc_core::domain::repositories::QuestionTransition;
use oc_core::harness::question::{QuestionRecord, QuestionStatus};
use oc_protocol::{AskQuestionItem, AskQuestionOption, QuestionSelectionMode};

fn question() -> AskQuestionItem {
    AskQuestionItem {
        id: "framework".to_owned(),
        title: "桌面端框架".to_owned(),
        description: String::new(),
        selection_mode: QuestionSelectionMode::Single,
        option_items: vec![AskQuestionOption {
            id: "tauri".to_owned(),
            title: "Tauri".to_owned(),
            content: String::new(),
            recommended: true,
        }],
    }
}

fn record(session_id: &str, id: &str, expires_at_ms: Option<u64>) -> QuestionRecord {
    QuestionRecord {
        id: id.to_owned(),
        session_id: session_id.to_owned(),
        run_id: "run-1".to_owned(),
        turn_id: "turn-1".to_owned(),
        tool_call_id: "call-1".to_owned(),
        controller_epoch: Some(7),
        questions: vec![question()],
        status: QuestionStatus::Pending,
        created_at_ms: 1_000,
        expires_at_ms,
    }
}

#[tokio::test]
async fn question_repository_persists_across_database_reopen() {
    let root = temp_root("oc-question-repo");
    let database_path = root.join("core.db");
    let database = SqliteDatabase::open(&database_path)
        .await
        .expect("打开数据库");
    let repositories = database.repositories();
    let project = repositories
        .projects
        .add_project(root.to_string_lossy().into_owned(), "question".to_owned())
        .await
        .expect("注册项目");
    let session = repositories
        .sessions
        .create_session(oc_protocol::CreateSessionParams {
            project_id: project.id,
            title: "question".to_owned(),
            mode: None,
            agent_profile: None,
            cwd: None,
            additional_dirs: Vec::new(),
            worktree: None,
        })
        .await
        .expect("创建会话");
    let pending = record(&session.id, "q-1", None);
    repositories
        .questions
        .create_pending(pending.clone())
        .await
        .expect("写入待回答问题");
    drop(database);

    let reopened = SqliteDatabase::open(&database_path)
        .await
        .expect("重新打开数据库");
    let repositories = reopened.repositories();
    let loaded = repositories
        .questions
        .get_pending("q-1")
        .await
        .expect("读取待回答问题")
        .expect("问题存在");
    assert_eq!(loaded, pending);
    assert_eq!(loaded.expires_at_ms, None, "默认记录不超时");
    let listed = repositories
        .questions
        .list_pending(&session.id)
        .await
        .expect("列出问题");
    assert_eq!(listed.len(), 1);
    assert_eq!(
        repositories
            .questions
            .list_all_pending()
            .await
            .expect("列出全部问题")
            .len(),
        1
    );

    let transition = repositories
        .questions
        .mark_resolved("q-1", "[]", Some("补充"), 2_000)
        .await
        .expect("标记已解决");
    assert_eq!(transition, QuestionTransition::Resolved);
    assert!(
        repositories
            .questions
            .get_pending("q-1")
            .await
            .expect("读取已解决问题")
            .is_none()
    );
    assert_eq!(
        repositories
            .questions
            .mark_resolved("q-1", "[]", None, 2_100)
            .await
            .expect("重复解决"),
        QuestionTransition::AlreadyClosed
    );
    assert_eq!(
        repositories
            .questions
            .mark_resolved("missing", "[]", None, 2_100)
            .await
            .expect("不存在"),
        QuestionTransition::NotFound
    );
}

#[tokio::test]
async fn question_repository_mark_closed_only_transitions_pending() {
    let root = temp_root("oc-question-repo-close");
    let (repositories, session_id) = setup_session(&root).await;
    repositories
        .questions
        .create_pending(record(&session_id, "q-2", Some(5_000)))
        .await
        .expect("写入问题");
    assert!(
        repositories
            .questions
            .mark_closed("q-2", QuestionStatus::Expired, 5_000)
            .await
            .expect("标记过期")
    );
    assert!(
        !repositories
            .questions
            .mark_closed("q-2", QuestionStatus::Cancelled, 5_100)
            .await
            .expect("重复关闭")
    );
    assert!(
        repositories
            .questions
            .list_pending(&session_id)
            .await
            .expect("列出 pending")
            .is_empty()
    );
}
