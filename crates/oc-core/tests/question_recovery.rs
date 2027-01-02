//! 问题跨进程恢复集成测试：kill 后重启恢复待回答问题、补齐工具结果并唤醒续跑 turn。

mod common;

use std::fs;
use std::sync::Arc;
use std::time::Duration;

use common::harness_support::{final_response, tool_response};
use common::{TEST_AUTH_TOKEN, initialized_state, setup_session, temp_root};
use oc_core::domain::models::MessageDraft;
use oc_core::harness::question::{QuestionRecord, QuestionStatus};
use oc_core::harness::{ChatProvider, ChatRole, MockProvider};
use oc_core::{CoreService, Repositories, SqliteDatabase};
use oc_protocol::{
    AskQuestionAnswer, AskQuestionItem, AskQuestionOption, CreateSessionParams, EventKind,
    MessageRole, QuestionListParams, QuestionListResult, QuestionRespondParams,
    QuestionRespondResult, QuestionSelectionMode, RequestId, RpcRequest, RpcResponse, ToolCallSpec,
    TurnStartParams, methods, tools,
};
use serde_json::json;

fn question_args() -> String {
    json!({
        "questions": [{
            "id": "framework",
            "title": "桌面端框架选择",
            "description": "测试",
            "selection_mode": "single",
            "option_items": [
                {"id": "tauri", "title": "Tauri", "content": "体积小", "recommended": true},
                {"id": "electron", "title": "Electron", "content": "生态成熟", "recommended": false}
            ]
        }]
    })
    .to_string()
}

fn question_record(session_id: &str) -> QuestionRecord {
    QuestionRecord {
        id: "q-recovered".to_owned(),
        session_id: session_id.to_owned(),
        run_id: "run-old".to_owned(),
        turn_id: "turn-old".to_owned(),
        tool_call_id: "call-question".to_owned(),
        controller_epoch: Some(1),
        questions: vec![AskQuestionItem {
            id: "framework".to_owned(),
            title: "桌面端框架选择".to_owned(),
            description: String::new(),
            selection_mode: QuestionSelectionMode::Single,
            option_items: vec![AskQuestionOption {
                id: "tauri".to_owned(),
                title: "Tauri".to_owned(),
                content: String::new(),
                recommended: true,
            }],
        }],
        status: QuestionStatus::Pending,
        created_at_ms: 1_000,
        expires_at_ms: None,
    }
}

async fn call_rpc(
    service: &CoreService,
    state: &mut oc_core::ConnectionState,
    id: i64,
    method: &str,
    params: &impl serde::Serialize,
) -> RpcResponse {
    let params = serde_json::to_value(params).expect("序列化参数");
    service
        .handle(
            state,
            RpcRequest::from_params(RequestId::Integer(id), method, &params).expect("构造请求"),
        )
        .await
}

async fn list_questions(
    service: &CoreService,
    state: &mut oc_core::ConnectionState,
    session_id: &str,
) -> QuestionListResult {
    let response = call_rpc(
        service,
        state,
        99,
        methods::QUESTION_LIST,
        &QuestionListParams {
            session_id: session_id.to_owned(),
        },
    )
    .await;
    assert!(response.error.is_none(), "{response:?}");
    serde_json::from_value(response.result.expect("列表结果")).expect("解析列表")
}

async fn wait_for_assistant_message(repositories: &Repositories, session_id: &str, needle: &str) {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let messages = repositories
                .messages
                .list_messages(session_id)
                .await
                .expect("读取消息");
            if messages.iter().any(|message| {
                message.role == MessageRole::Assistant && message.content.contains(needle)
            }) {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("等待续跑 turn 输出");
}

#[tokio::test]
async fn killed_process_keeps_pending_question_and_resumes_on_restart() {
    let root = temp_root("oc-question-recovery");
    let project_dir = root.join("project");
    fs::create_dir_all(&project_dir).expect("创建项目目录");
    let database_path = root.join("core.db");
    let database = SqliteDatabase::open(&database_path)
        .await
        .expect("打开数据库");
    let repositories = database.repositories();
    let project = repositories
        .projects
        .add_project(
            project_dir.to_string_lossy().into_owned(),
            "recovery".to_owned(),
        )
        .await
        .expect("注册项目");
    let session = repositories
        .sessions
        .create_session(CreateSessionParams {
            project_id: project.id,
            title: "recovery".to_owned(),
            mode: None,
            agent_profile: None,
            cwd: None,
            additional_dirs: Vec::new(),
            worktree: None,
        })
        .await
        .expect("创建会话");
    let epoch = repositories
        .controllers
        .claim_controller(&session.id, "client-a")
        .await
        .expect("申请 controller")
        .controller
        .expect("controller")
        .lease_epoch;
    let provider1 = Arc::new(MockProvider::new(vec![
        tool_response("call-question", tools::ASK_USER_QUESTION, &question_args()),
        final_response("旧进程不应完成"),
    ]));
    let service1 = CoreService::with_provider(
        repositories.clone(),
        TEST_AUTH_TOKEN,
        "test",
        provider1.clone(),
    )
    .expect("CoreService");
    let turn_session = session.id.clone();
    let turn_task = {
        let service = service1.clone();
        tokio::spawn(async move {
            let mut state = initialized_state(&service).await;
            call_rpc(
                &service,
                &mut state,
                1,
                methods::TURN_START,
                &TurnStartParams {
                    attachments: Vec::new(),
                    session_id: turn_session,
                    client_id: "client-a".to_owned(),
                    lease_epoch: epoch,
                    prompt: "请询问我桌面框架".to_owned(),
                },
            )
            .await
        })
    };
    let mut state = initialized_state(&service1).await;
    let pending = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let listed = list_questions(&service1, &mut state, &session.id).await;
            if !listed.questions.is_empty() {
                break listed.questions[0].clone();
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("等待问题持久化");
    assert_eq!(pending.expires_at_ms, None, "默认问题不超时");
    assert_eq!(pending.questions[0].id, "framework");

    // 模拟 kill -9：中止等待中的 turn，丢弃内存中的 broker 与数据库连接。
    turn_task.abort();
    let _ = turn_task.await;
    drop(service1);
    drop(repositories);
    drop(database);

    let reopened = SqliteDatabase::open(&database_path)
        .await
        .expect("重启打开数据库");
    let repositories = reopened.repositories();
    let provider2 = Arc::new(MockProvider::new(vec![final_response("已根据回答继续")]));
    let provider_dyn: Arc<dyn ChatProvider> = provider2.clone();
    let service2 =
        CoreService::with_provider(repositories.clone(), TEST_AUTH_TOKEN, "test", provider_dyn)
            .expect("重新创建 CoreService");
    let report = service2.recover_turns().await.expect("恢复未完成 run");
    assert_eq!(report.recovered.len(), 1, "旧 run 必须标记终止");
    assert_eq!(
        service2.recover_questions().await.expect("过期问题清理"),
        0,
        "不超时的问题不得被关闭"
    );
    let mut state = initialized_state(&service2).await;
    let listed = list_questions(&service2, &mut state, &session.id).await;
    assert_eq!(listed.questions.len(), 1, "重启后仍可列出待回答问题");
    assert_eq!(listed.questions[0].id, pending.id);
    assert_eq!(listed.questions[0].expires_at_ms, None);

    let response = call_rpc(
        &service2,
        &mut state,
        2,
        methods::QUESTION_RESPOND,
        &QuestionRespondParams {
            session_id: session.id.clone(),
            question_id: pending.id.clone(),
            client_id: "client-a".to_owned(),
            lease_epoch: epoch,
            answers: vec![AskQuestionAnswer {
                question_id: "framework".to_owned(),
                selected_option_ids: vec!["tauri".to_owned()],
                custom_answer: None,
            }],
            supplement: Some("继续使用中文".to_owned()),
        },
    )
    .await;
    assert!(response.error.is_none(), "{response:?}");
    let responded: QuestionRespondResult =
        serde_json::from_value(response.result.expect("回答结果")).expect("解析结果");
    assert!(responded.resolved);

    wait_for_assistant_message(&repositories, &session.id, "已根据回答继续").await;
    assert!(
        list_questions(&service2, &mut state, &session.id)
            .await
            .questions
            .is_empty(),
        "回答后问题不再待处理"
    );

    let requests = provider2.recorded_requests();
    assert_eq!(requests.len(), 1, "恢复后应自动触发一次续跑模型调用");
    let tool_messages: Vec<_> = requests[0]
        .messages
        .iter()
        .filter(|message| message.role == ChatRole::Tool)
        .collect();
    assert_eq!(tool_messages.len(), 1);
    let tool_content = tool_messages[0].text().expect("工具结果文本");
    assert_eq!(
        tool_messages[0].tool_call_id.as_deref(),
        Some("call-question")
    );
    assert!(tool_content.contains("tauri"), "{tool_content}");
    assert!(tool_content.contains("继续使用中文"), "{tool_content}");

    let events = repositories
        .events
        .list_events(&session.id, 0, 100)
        .await
        .expect("读取事件")
        .events;
    assert!(
        events
            .iter()
            .any(|event| event.kind == EventKind::TurnFailed
                && event.payload["reason"] == "recovered_after_crash")
    );
    assert!(
        events
            .iter()
            .any(|event| event.kind == EventKind::QuestionResolved
                && event.payload["status"] == "resolved"
                && event.payload["question_id"] == pending.id.as_str())
    );
    assert!(
        events
            .iter()
            .any(|event| event.kind == EventKind::TurnCompleted
                && event.payload["content"] == "已根据回答继续"),
        "续跑 turn 必须完成并落库"
    );
}

#[tokio::test]
async fn recovered_answer_fills_missing_tool_results_for_same_assistant_message() {
    let root = temp_root("oc-question-repair");
    let (repositories, session_id) = common::setup_session(&root).await;
    repositories
        .messages
        .append_message(MessageDraft::text(
            &session_id,
            MessageRole::User,
            "检查文件并询问框架",
        ))
        .await
        .expect("写入用户消息");
    repositories
        .messages
        .append_message(MessageDraft::assistant(
            &session_id,
            "",
            Vec::new(),
            vec![
                ToolCallSpec {
                    id: "call-read".to_owned(),
                    name: "read_file".to_owned(),
                    arguments: r#"{"path":"a.txt"}"#.to_owned(),
                },
                ToolCallSpec {
                    id: "call-question".to_owned(),
                    name: tools::ASK_USER_QUESTION.to_owned(),
                    arguments: question_args(),
                },
                ToolCallSpec {
                    id: "call-write".to_owned(),
                    name: "write_file".to_owned(),
                    arguments: r#"{"path":"b.txt"}"#.to_owned(),
                },
            ],
        ))
        .await
        .expect("写入助手工具调用");
    repositories
        .messages
        .append_message(MessageDraft::tool(&session_id, "文件内容", "call-read"))
        .await
        .expect("写入已完成的工具结果");
    let epoch = repositories
        .controllers
        .claim_controller(&session_id, "client-a")
        .await
        .expect("申请 controller")
        .controller
        .expect("controller")
        .lease_epoch;
    let mut record = question_record(&session_id);
    record.controller_epoch = Some(epoch);
    repositories
        .questions
        .create_pending(record)
        .await
        .expect("写入待回答问题");
    let provider = Arc::new(MockProvider::new(vec![final_response("已补齐工具结果")]));
    let service = CoreService::with_provider(
        repositories.clone(),
        TEST_AUTH_TOKEN,
        "test",
        provider.clone(),
    )
    .expect("CoreService");
    let mut state = initialized_state(&service).await;
    let response = call_rpc(
        &service,
        &mut state,
        1,
        methods::QUESTION_RESPOND,
        &QuestionRespondParams {
            session_id: session_id.clone(),
            question_id: "q-recovered".to_owned(),
            client_id: "client-a".to_owned(),
            lease_epoch: epoch,
            answers: vec![AskQuestionAnswer {
                question_id: "framework".to_owned(),
                selected_option_ids: vec!["tauri".to_owned()],
                custom_answer: None,
            }],
            supplement: None,
        },
    )
    .await;
    assert!(response.error.is_none(), "{response:?}");
    wait_for_assistant_message(&repositories, &session_id, "已补齐工具结果").await;

    let requests = provider.recorded_requests();
    let messages = &requests[0].messages;
    let tool_messages: Vec<_> = messages
        .iter()
        .filter(|message| message.role == ChatRole::Tool)
        .collect();
    let call_ids: Vec<&str> = tool_messages
        .iter()
        .filter_map(|message| message.tool_call_id.as_deref())
        .collect();
    assert_eq!(
        call_ids,
        vec!["call-read", "call-question", "call-write"],
        "必须按原 tool_calls 顺序补齐缺失结果"
    );
    assert_eq!(tool_messages[0].text().as_deref(), Some("文件内容"));
    let question_result = tool_messages[1].text().expect("问题结果");
    assert!(question_result.contains("tauri"), "{question_result}");
    let interrupted = tool_messages[2].text().expect("中断占位结果");
    assert!(interrupted.contains("进程中断"), "{interrupted}");
}

#[tokio::test]
async fn expired_question_after_restart_writes_paired_tool_result() {
    let root = temp_root("oc-question-expired");
    let (repositories, session_id) = setup_session(&root).await;
    repositories
        .messages
        .append_message(MessageDraft::assistant(
            &session_id,
            "",
            Vec::new(),
            vec![ToolCallSpec {
                id: "call-question".to_owned(),
                name: tools::ASK_USER_QUESTION.to_owned(),
                arguments: question_args(),
            }],
        ))
        .await
        .expect("写入助手工具调用");
    let mut record = question_record(&session_id);
    record.expires_at_ms = Some(1);
    repositories
        .questions
        .create_pending(record)
        .await
        .expect("写入过期问题");
    let provider = Arc::new(MockProvider::new(vec![final_response("不应调用")]));
    let service =
        CoreService::with_provider(repositories.clone(), TEST_AUTH_TOKEN, "test", provider)
            .expect("CoreService");
    assert_eq!(
        service.recover_questions().await.expect("清理过期问题"),
        1,
        "过期问题必须被关闭"
    );
    let messages = repositories
        .messages
        .list_messages(&session_id)
        .await
        .expect("读取消息");
    let result = messages
        .iter()
        .find(|message| {
            message.role == MessageRole::Tool
                && message.tool_call_id.as_deref() == Some("call-question")
        })
        .expect("过期问题必须补齐工具结果");
    assert!(result.content.contains("过期"), "{}", result.content);
}
