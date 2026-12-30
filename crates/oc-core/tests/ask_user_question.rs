//! AskUserQuestion 代理测试：校验、取消/超时、事件持久化与错误路径。

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::{setup_session, temp_root};
use oc_core::harness::clock::{ManualClock, UuidIdGenerator};
use oc_core::harness::question::{QuestionBroker, QuestionError, QuestionGateway, QuestionRequest};
use oc_protocol::{
    AskQuestionAnswer, AskQuestionItem, AskQuestionOption, EventKind, QuestionSelectionMode,
};

fn questions() -> Vec<AskQuestionItem> {
    vec![
        AskQuestionItem {
            id: "framework".to_owned(),
            title: "桌面端框架选择".to_owned(),
            description: "需要确定 Electron 或 Tauri".to_owned(),
            selection_mode: QuestionSelectionMode::Single,
            option_items: vec![
                AskQuestionOption {
                    id: "electron".to_owned(),
                    title: "Electron".to_owned(),
                    content: "生态成熟".to_owned(),
                    recommended: false,
                },
                AskQuestionOption {
                    id: "tauri".to_owned(),
                    title: "Tauri".to_owned(),
                    content: "体积更小".to_owned(),
                    recommended: true,
                },
            ],
        },
        AskQuestionItem {
            id: "platforms".to_owned(),
            title: "首发平台".to_owned(),
            description: String::new(),
            selection_mode: QuestionSelectionMode::Multiple,
            option_items: vec![
                AskQuestionOption {
                    id: "windows".to_owned(),
                    title: "Windows".to_owned(),
                    content: String::new(),
                    recommended: true,
                },
                AskQuestionOption {
                    id: "macos".to_owned(),
                    title: "macOS".to_owned(),
                    content: String::new(),
                    recommended: false,
                },
            ],
        },
    ]
}

fn request(session_id: &str, timeout_ms: Option<u64>) -> QuestionRequest {
    QuestionRequest {
        session_id: session_id.to_owned(),
        run_id: "run-1".to_owned(),
        turn_id: "turn-1".to_owned(),
        tool_call_id: "call-1".to_owned(),
        controller_epoch: None,
        timeout_ms,
        questions: questions(),
    }
}

async fn wait_pending(broker: &QuestionBroker) {
    tokio::time::timeout(Duration::from_secs(5), async {
        while broker.pending_count() == 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("等待待回答问题组");
}

#[tokio::test]
async fn broker_resolves_answers_and_persists_events() {
    let root = temp_root("oc-question-broker");
    let (repositories, session_id) = setup_session(&root).await;
    let broker = Arc::new(QuestionBroker::new(
        &repositories,
        Arc::new(ManualClock::new(1_000)),
        Arc::new(UuidIdGenerator),
    ));
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    let waiter = {
        let broker = Arc::clone(&broker);
        let request = request(&session_id, None);
        tokio::spawn(async move { broker.ask(request, cancel_rx).await })
    };
    wait_pending(&broker).await;
    let listed = broker.list(&session_id).await.expect("列出待回答问题");
    assert_eq!(listed.len(), 1);
    let question_id = listed[0].id.clone();
    assert_eq!(listed[0].questions, questions());
    assert_eq!(listed[0].expires_at_ms, None);

    let answers = vec![
        AskQuestionAnswer {
            question_id: "framework".to_owned(),
            selected_option_ids: vec!["tauri".to_owned()],
            custom_answer: None,
        },
        AskQuestionAnswer {
            question_id: "platforms".to_owned(),
            selected_option_ids: vec!["windows".to_owned(), "macos".to_owned()],
            custom_answer: Some("后续支持 Linux".to_owned()),
        },
    ];
    let resolved = broker
        .resolve(
            &session_id,
            &question_id,
            1,
            &answers,
            Some("补充：优先中文界面"),
        )
        .await
        .expect("提交答案");
    assert!(resolved.is_resolved());
    let result = waiter.await.expect("等待任务可 join").expect("问题已解决");
    assert_eq!(result.answers.len(), 2);
    assert_eq!(result.answers[0].selected_option_ids, vec!["tauri"]);
    assert_eq!(result.answers[1].selected_option_ids.len(), 2);
    assert_eq!(
        result.answers[1].custom_answer.as_deref(),
        Some("后续支持 Linux")
    );
    assert_eq!(result.supplement.as_deref(), Some("补充：优先中文界面"));
    assert_eq!(broker.pending_count(), 0);
    assert!(
        broker
            .list(&session_id)
            .await
            .expect("列出待回答问题")
            .is_empty()
    );

    let events = repositories
        .events
        .list_events(&session_id, 0, 20)
        .await
        .expect("读取事件")
        .events;
    let requested = events
        .iter()
        .find(|event| event.kind == EventKind::QuestionRequested)
        .expect("记录 question_requested");
    assert_eq!(requested.payload["question_id"], question_id);
    assert_eq!(requested.payload["tool_call_id"], "call-1");
    assert_eq!(
        requested.payload["questions"].as_array().map(Vec::len),
        Some(2)
    );
    assert!(requested.payload["expires_at_ms"].is_null());
    let resolved_event = events
        .iter()
        .find(|event| event.kind == EventKind::QuestionResolved)
        .expect("记录 question_resolved");
    assert_eq!(resolved_event.payload["status"], "resolved");
    assert_eq!(resolved_event.payload["supplement"], "补充：优先中文界面");
    assert_eq!(
        resolved_event.payload["answers"].as_array().map(Vec::len),
        Some(2)
    );
}

#[tokio::test]
async fn broker_rejects_invalid_answers_without_dropping_pending() {
    let root = temp_root("oc-question-validation");
    let (repositories, session_id) = setup_session(&root).await;
    let broker = Arc::new(QuestionBroker::new(
        &repositories,
        Arc::new(ManualClock::new(1_000)),
        Arc::new(UuidIdGenerator),
    ));
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    let waiter = {
        let broker = Arc::clone(&broker);
        let request = request(&session_id, None);
        tokio::spawn(async move { broker.ask(request, cancel_rx).await })
    };
    wait_pending(&broker).await;
    let question_id = broker.list(&session_id).await.expect("列出待回答问题")[0]
        .id
        .clone();

    let too_many_for_single = vec![
        AskQuestionAnswer {
            question_id: "framework".to_owned(),
            selected_option_ids: vec!["electron".to_owned(), "tauri".to_owned()],
            custom_answer: None,
        },
        AskQuestionAnswer {
            question_id: "platforms".to_owned(),
            selected_option_ids: vec!["windows".to_owned()],
            custom_answer: None,
        },
    ];
    let error = broker
        .resolve(&session_id, &question_id, 1, &too_many_for_single, None)
        .await
        .expect_err("单选多选应拒绝");
    assert!(matches!(error, QuestionError::InvalidAnswers(_)));
    assert_eq!(broker.pending_count(), 1, "非法答案不得移除待回答状态");

    let missing_question = vec![too_many_for_single[0].clone()];
    let error = broker
        .resolve(&session_id, &question_id, 1, &missing_question, None)
        .await
        .expect_err("漏答问题应拒绝");
    assert!(matches!(error, QuestionError::InvalidAnswers(_)));

    let unknown_option = vec![
        AskQuestionAnswer {
            question_id: "framework".to_owned(),
            selected_option_ids: vec!["missing".to_owned()],
            custom_answer: None,
        },
        too_many_for_single[1].clone(),
    ];
    let error = broker
        .resolve(&session_id, &question_id, 1, &unknown_option, None)
        .await
        .expect_err("未知选项应拒绝");
    assert!(matches!(error, QuestionError::InvalidAnswers(_)));

    let custom_only = vec![
        AskQuestionAnswer {
            question_id: "framework".to_owned(),
            selected_option_ids: Vec::new(),
            custom_answer: Some("改用 Flutter".to_owned()),
        },
        AskQuestionAnswer {
            question_id: "platforms".to_owned(),
            selected_option_ids: Vec::new(),
            custom_answer: Some("全平台".to_owned()),
        },
    ];
    let resolved = broker
        .resolve(&session_id, &question_id, 1, &custom_only, None)
        .await
        .expect("自定义答案应接受");
    assert!(resolved.is_resolved());
    let result = waiter.await.expect("join").expect("已解决");
    assert_eq!(
        result.answers[0].custom_answer.as_deref(),
        Some("改用 Flutter")
    );
}

#[tokio::test]
async fn broker_records_cancelled_and_expired_events() {
    let root = temp_root("oc-question-cancel");
    let (repositories, session_id) = setup_session(&root).await;
    let broker = Arc::new(QuestionBroker::new(
        &repositories,
        Arc::new(ManualClock::new(1_000)),
        Arc::new(UuidIdGenerator),
    ));
    let (cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    let waiter = {
        let broker = Arc::clone(&broker);
        let request = request(&session_id, None);
        tokio::spawn(async move { broker.ask(request, cancel_rx).await })
    };
    wait_pending(&broker).await;
    cancel_tx.send(true).expect("发送取消");
    let error = waiter.await.expect("join").expect_err("取消应失败");
    assert!(matches!(error, QuestionError::Cancelled));
    assert_eq!(broker.pending_count(), 0);

    let expiring = broker
        .ask(
            request(&session_id, Some(20)),
            tokio::sync::watch::channel(false).1,
        )
        .await
        .expect_err("超时应失败");
    assert!(matches!(expiring, QuestionError::Expired));
    assert_eq!(broker.pending_count(), 0);

    let events = repositories
        .events
        .list_events(&session_id, 0, 20)
        .await
        .expect("读取事件")
        .events;
    let statuses: Vec<&str> = events
        .iter()
        .filter(|event| event.kind == EventKind::QuestionResolved)
        .filter_map(|event| event.payload["status"].as_str())
        .collect();
    assert_eq!(statuses, vec!["cancelled", "expired"]);
}
