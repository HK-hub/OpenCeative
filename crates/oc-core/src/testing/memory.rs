//! 记忆子系统白盒测试：衰减、排序、脱敏、检索词切分与预算裁剪。

use crate::harness::memory::{
    DefaultMemoryRanker, ExponentialMemoryDecay, MEMORY_HEADER, MemoryDecayPolicy, MemoryDraft,
    MemoryEntry, MemoryKind, MemoryRanker, MemoryScope, MemorySnippet, MemoryTrust,
    MemoryWritePolicy, SecretMemoryPolicy, query_terms, redact_secrets, to_snippets,
    within_token_budget,
};

const DAY_MS: u64 = 86_400_000;
const NOW_MS: u64 = 1_700_000_000_000;

fn entry(id: &str, content: &str, importance: u8, pinned: bool, updated_at_ms: u64) -> MemoryEntry {
    MemoryEntry {
        id: id.to_owned(),
        scope: MemoryScope::Project,
        scope_id: "/workspace".to_owned(),
        kind: MemoryKind::Fact,
        content: content.to_owned(),
        importance,
        pinned,
        source: crate::harness::memory::MemorySource::Tool,
        trust: MemoryTrust::Verified,
        session_id: None,
        created_at_ms: updated_at_ms,
        updated_at_ms,
        last_used_at_ms: None,
        use_count: 0,
        semantic_score_permille: None,
    }
}

#[test]
fn decay_halves_after_one_half_life() {
    let decay = ExponentialMemoryDecay::new(10);
    let factor = decay.factor(10 * DAY_MS);
    assert!((factor - 0.5).abs() < 0.001, "实际衰减因子：{factor}");
    assert_eq!(decay.factor(0), 1.0);
}

#[test]
fn ranker_prefers_relevant_then_pinned_and_breaks_ties_by_id() {
    let ranker = DefaultMemoryRanker::new(ExponentialMemoryDecay::new(30));
    let candidates = vec![
        entry("c", "项目使用 SeaORM 管理数据库", 3, false, NOW_MS),
        entry("b", "无关的提交规范", 5, false, NOW_MS),
        entry("a", "任意", 5, true, NOW_MS),
    ];
    let ranked = ranker.rank(candidates, &["seaorm".to_owned()], NOW_MS);
    assert_eq!(ranked[0].entry.id, "a", "pinned 条目应排在最前");
    assert_eq!(ranked[1].entry.id, "c", "命中检索词的条目应其次");
    assert_eq!(ranked[2].entry.id, "b");

    let tied = ranker.rank(
        vec![
            entry("z", "同样内容", 3, false, NOW_MS),
            entry("y", "同样内容", 3, false, NOW_MS),
        ],
        &[],
        NOW_MS,
    );
    assert_eq!(tied[0].entry.id, "y", "同分必须按 id 升序，保证确定性");
}

#[test]
fn write_policy_rejects_empty_and_oversized_content_and_redacts_secrets() {
    let policy = SecretMemoryPolicy::new(64);
    let base = MemoryDraft {
        scope: MemoryScope::User,
        scope_id: "user".to_owned(),
        kind: MemoryKind::Preference,
        content: "   ".to_owned(),
        importance: 3,
        pinned: false,
        source: crate::harness::memory::MemorySource::Tool,
        trust: MemoryTrust::Verified,
        session_id: None,
    };
    assert!(policy.prepare(base.clone()).is_err());

    let too_long = MemoryDraft {
        content: "长".repeat(65),
        ..base.clone()
    };
    assert!(policy.prepare(too_long).is_err());

    let secret = MemoryDraft {
        content: "api_key=ghijklmnopqrstuvwx 只用于本地".to_owned(),
        ..base
    };
    let prepared = policy.prepare(secret).expect("脱敏后应可写入");
    assert!(!prepared.content.contains("mnopqrstuvwx"));
    assert!(prepared.content.contains("[REDACTED]"));
}

#[test]
fn redactor_handles_bearer_and_short_tokens() {
    let redacted = redact_secrets("Authorization: Bearer abcdefghijklmnop and token abc");
    assert!(redacted.contains("[REDACTED]"));
    assert!(redacted.contains("token abc"), "非凭据片段不应被改写");
}

#[test]
fn query_terms_split_latin_and_cjk_with_bounds() {
    assert_eq!(
        query_terms("用SeaORM做数据库迁移"),
        vec!["用", "seaorm", "做数据库迁移"]
    );
    assert_eq!(query_terms("a b c"), Vec::<String>::new(), "过短词被丢弃");
    let many = format!("{} {}", "词".repeat(5), "x".repeat(3));
    assert!(query_terms(&many).len() <= 8);
}

#[test]
fn budget_trimming_keeps_header_and_drops_overflow() {
    let snippets = vec![
        MemorySnippet {
            id: "1".to_owned(),
            scope: MemoryScope::Project,
            kind: MemoryKind::Fact,
            content: "第一条".to_owned(),
        },
        MemorySnippet {
            id: "2".to_owned(),
            scope: MemoryScope::Project,
            kind: MemoryKind::Fact,
            content: "第二条".to_owned(),
        },
    ];
    let estimate = |text: &str| text.chars().count() as u64;
    let bounded = within_token_budget(snippets.clone(), 30, estimate);
    assert_eq!(bounded.len(), 1, "预算不足时只保留首条");
    let header_cost = MEMORY_HEADER.chars().count() as u64;
    assert_eq!(
        within_token_budget(snippets, header_cost, estimate).len(),
        1,
        "预算仅够头部时仍应保留首条，避免召回为空"
    );
}

#[test]
fn to_snippets_preserves_order_and_fields() {
    let ranker = DefaultMemoryRanker::new(ExponentialMemoryDecay::new(30));
    let ranked = ranker.rank(
        vec![
            entry("b", "后写入", 5, false, NOW_MS),
            entry("a", "先写入", 1, false, NOW_MS),
        ],
        &[],
        NOW_MS,
    );
    let snippets = to_snippets(&ranked);
    assert_eq!(snippets.len(), 2);
    assert_eq!(snippets[0].id, ranked[0].entry.id);
}
