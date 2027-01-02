//! 持久化模型账单仓储：明细、过滤汇总、重启恢复与外键约束。

mod common;

use common::temp_root;
use oc_core::domain::models::{CostQuery, ModelCallKind, ModelCallRecord};
use oc_core::domain::repositories::Repositories;
use oc_core::harness::provider::CostSource;
use oc_core::{SqliteDatabase, StoreError};
use oc_protocol::CreateSessionParams;

fn sample_record(id: &str, project_id: &str, session_id: &str, model: &str) -> ModelCallRecord {
    ModelCallRecord {
        id: id.to_owned(),
        project_id: project_id.to_owned(),
        session_id: session_id.to_owned(),
        run_id: Some("run-1".to_owned()),
        turn_id: Some("turn-1".to_owned()),
        kind: ModelCallKind::Conversation,
        provider: "openai_chat".to_owned(),
        model: model.to_owned(),
        input_tokens: 100,
        output_tokens: 50,
        cache_read_tokens: 20,
        cache_write_tokens: 10,
        input_cost_micros: 22,
        output_cost_micros: 23,
        total_cost_micros: 45,
        cost_source: CostSource::Catalog,
        latency_ms: 25,
        created_at_ms: 1_000,
    }
}

async fn create_project_session(repos: &Repositories, name: &str) -> (String, String) {
    let project_path =
        std::env::temp_dir().join(format!("oc-billing-{name}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&project_path).expect("创建项目目录");
    let project = repos
        .projects
        .add_project(project_path.to_string_lossy().into_owned(), name.to_owned())
        .await
        .expect("注册项目");
    let session = repos
        .sessions
        .create_session(CreateSessionParams {
            project_id: project.id.clone(),
            title: format!("session-{name}"),
            mode: None,
            agent_profile: None,
            cwd: None,
            additional_dirs: Vec::new(),
            worktree: None,
        })
        .await
        .expect("创建会话");
    (project.id, session.id)
}

#[tokio::test]
async fn model_call_repository_aggregates_filters_and_survives_restart() {
    let root = temp_root("opencreative-billing-repo");
    let database_path = root.join("billing.db");
    let expected_total;
    {
        let database = SqliteDatabase::open(&database_path)
            .await
            .expect("打开文件库");
        let repos = database.repositories();
        let (project_a, session_a) = create_project_session(&repos, "a").await;
        let (project_b, session_b) = create_project_session(&repos, "b").await;
        let first = sample_record("call-1", &project_a, &session_a, "gpt-4o-mini");
        let mut second = sample_record("call-2", &project_a, &session_a, "unknown-model");
        second.input_tokens = 10;
        second.output_tokens = 10;
        second.cache_read_tokens = 0;
        second.cache_write_tokens = 0;
        second.input_cost_micros = 0;
        second.output_cost_micros = 0;
        second.total_cost_micros = 0;
        second.cost_source = CostSource::UnknownModel;
        second.created_at_ms = 2_000;
        let mut third = sample_record("call-3", &project_b, &session_b, "claude-sonnet-4-5");
        third.input_tokens = 200;
        third.output_tokens = 100;
        third.cache_read_tokens = 50;
        third.cache_write_tokens = 0;
        third.input_cost_micros = 1_050;
        third.output_cost_micros = 1_050;
        third.total_cost_micros = 2_100;
        third.created_at_ms = 3_000;
        for record in [first, second, third] {
            repos.model_calls.record(record).await.expect("写入账单");
        }

        let all = repos
            .model_calls
            .summary(CostQuery::default())
            .await
            .expect("全量汇总");
        assert_eq!(all.requests, 3);
        assert_eq!(all.input_tokens, 310);
        assert_eq!(all.output_tokens, 160);
        assert_eq!(all.cache_read_tokens, 70);
        assert_eq!(all.cache_write_tokens, 10);
        assert_eq!(all.total_cost_micros, 2_145);
        assert_eq!(all.catalog_priced_requests, 2);
        assert_eq!(all.unknown_pricing_requests, 1);
        assert_eq!(all.by_model.len(), 3);
        assert_eq!(all.by_model["gpt-4o-mini"].total_cost_micros, 45);
        expected_total = all.total_cost_micros;

        let by_session = repos
            .model_calls
            .summary(CostQuery {
                session_id: Some(session_a.clone()),
                ..CostQuery::default()
            })
            .await
            .expect("按会话汇总");
        assert_eq!(by_session.requests, 2);
        assert_eq!(by_session.unknown_pricing_requests, 1);

        let by_project = repos
            .model_calls
            .summary(CostQuery {
                project_id: Some(project_b.clone()),
                ..CostQuery::default()
            })
            .await
            .expect("按项目汇总");
        assert_eq!(by_project.requests, 1);
        assert_eq!(by_project.total_cost_micros, 2_100);

        let by_model = repos
            .model_calls
            .summary(CostQuery {
                model: Some("unknown-model".to_owned()),
                ..CostQuery::default()
            })
            .await
            .expect("按模型汇总");
        assert_eq!(by_model.requests, 1);
        assert_eq!(by_model.total_cost_micros, 0);

        let by_time = repos
            .model_calls
            .summary(CostQuery {
                from_ms: Some(1_500),
                to_ms: Some(2_500),
                ..CostQuery::default()
            })
            .await
            .expect("按时间汇总");
        assert_eq!(by_time.requests, 1);
        assert_eq!(by_time.input_tokens, 10);

        let session_records = repos
            .model_calls
            .list_by_session(&session_a)
            .await
            .expect("列明细");
        assert_eq!(session_records.len(), 2);
        assert_eq!(session_records[0].id, "call-1");
        assert_eq!(session_records[1].id, "call-2");
        assert_eq!(session_records[0].run_id.as_deref(), Some("run-1"));
        assert_eq!(session_records[0].kind, ModelCallKind::Conversation);
        assert_eq!(session_records[0].cache_read_tokens, 20);
        assert_eq!(session_records[0].cache_write_tokens, 10);
    }

    let reopened = SqliteDatabase::open(&database_path)
        .await
        .expect("重启后重新打开");
    let summary = reopened
        .repositories()
        .model_calls
        .summary(CostQuery::default())
        .await
        .expect("重启后汇总");
    assert_eq!(summary.requests, 3);
    assert_eq!(summary.total_cost_micros, expected_total);
}

#[tokio::test]
async fn model_call_repository_rejects_unknown_session() {
    let repos = SqliteDatabase::open_in_memory()
        .await
        .expect("内存库")
        .repositories();
    let error = repos
        .model_calls
        .record(sample_record(
            "orphan",
            "missing-project",
            "missing-session",
            "gpt-4o-mini",
        ))
        .await
        .expect_err("未知会话必须拒绝");
    assert!(matches!(error, StoreError::SessionNotFound(_)));
}
