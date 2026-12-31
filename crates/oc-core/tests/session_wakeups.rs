//! 会话唤醒 doorbell 仓储契约：幂等写入、稳定排序、原子取出与外键约束。

mod common;

use common::{setup_session, temp_root};
use oc_core::domain::repositories::WakeSource;

#[tokio::test]
async fn mark_list_take_and_sessions_are_stable_and_atomic() {
    let root = temp_root("oc-session-wakeups");
    let (repositories, session_id) = setup_session(&root).await;
    repositories
        .session_runner
        .mark_wake(&session_id, WakeSource::Subagent, 10)
        .await
        .expect("标记 Subagent");
    repositories
        .session_runner
        .mark_wake(&session_id, WakeSource::Background, 11)
        .await
        .expect("标记 Background");
    repositories
        .session_runner
        .mark_wake(&session_id, WakeSource::Background, 12)
        .await
        .expect("幂等重复标记");

    let wakes = repositories
        .session_runner
        .list_wakes(&session_id)
        .await
        .expect("列出唤醒来源");
    assert_eq!(
        wakes,
        vec![WakeSource::Background, WakeSource::Subagent],
        "按来源稳定排序且重复来源只保留一条"
    );
    assert_eq!(
        repositories
            .session_runner
            .list_wake_sessions()
            .await
            .expect("列出待恢复会话"),
        vec![session_id.clone()]
    );

    let taken = repositories
        .session_runner
        .take_wakes(&session_id)
        .await
        .expect("原子取出唤醒");
    assert_eq!(taken, wakes);
    assert!(
        repositories
            .session_runner
            .list_wakes(&session_id)
            .await
            .expect("取出后列表")
            .is_empty()
    );
    assert!(
        repositories
            .session_runner
            .list_wake_sessions()
            .await
            .expect("取出后会话")
            .is_empty()
    );
}

#[tokio::test]
async fn wake_source_strings_roundtrip_and_unknown_session_fails_closed() {
    let root = temp_root("oc-session-wakeups-invalid");
    let (repositories, _session_id) = setup_session(&root).await;
    for source in [
        WakeSource::Inbox,
        WakeSource::Background,
        WakeSource::Subagent,
        WakeSource::Team,
        WakeSource::Cron,
        WakeSource::QuestionResume,
    ] {
        assert_eq!(WakeSource::parse(source.as_str()), Some(source));
        assert!(source.priority() > 0);
    }
    let error = repositories
        .session_runner
        .mark_wake("missing-session", WakeSource::Inbox, 1)
        .await
        .expect_err("未知会话必须因外键失败");
    assert!(
        error.to_string().contains("数据库"),
        "外键错误应归类为存储错误：{error}"
    );
}
