//! 文案层与权限模式枚举的行为测试。
//!
//! 关键约束：文案必须双语齐全、占位符替换可控、提示在渲染时才绑定语言。

use oc_tui::app::permission_mode::PermissionMode;
use oc_tui::i18n::{Arg, Locale, LocalizedText, Text, text};

/// 同一文案键在中英 locale 下必须给出不同且非空的结果。
#[test]
fn notices_render_in_both_locales() {
    let notice = LocalizedText::new(Text::NoticeNoActiveSession);
    let zh = notice.render(Locale::ZhCn);
    let en = notice.render(Locale::EnUs);
    assert!(!zh.is_empty());
    assert!(!en.is_empty());
    assert_ne!(zh, en, "提示必须真正双语化");
    assert_eq!(zh, "当前没有活动会话");
    assert_eq!(en, "no active session");
}

/// 占位符按索引替换，嵌套键先解析再注入。
#[test]
fn placeholders_resolve_nested_keys() {
    let rendered = LocalizedText::with_args(
        Text::FailureLine,
        vec![Arg::key(Text::CtxCompact), Arg::literal("boom")],
    )
    .render(Locale::ZhCn);
    assert_eq!(rendered, "压缩上下文失败：boom");
    let english = LocalizedText::failure(Text::CtxCompact, "boom").render(Locale::EnUs);
    assert_eq!(english, "compact context failed: boom");
}

/// 状态详情分段在渲染时解析嵌套文本，切换语言不残留旧文案。
#[test]
fn nested_segments_follow_current_locale() {
    let part = |label: Text, value: &str| {
        Arg::nested(LocalizedText::with_args(
            Text::StatusPart,
            vec![Arg::key(label), Arg::literal(value)],
        ))
    };
    let notice = LocalizedText::with_args(
        Text::StatusDetailLine,
        (0..8)
            .map(|index| {
                if index == 0 {
                    part(Text::LabelSession, "s-1")
                } else if index == 1 {
                    part(Text::LabelMode, "code")
                } else {
                    Arg::nested(LocalizedText::new(Text::NoBilling))
                }
            })
            .collect(),
    );
    assert_eq!(
        notice.render(Locale::ZhCn),
        "会话 s-1 | 模式 code | 暂无账单 | 暂无账单 | 暂无账单 | 暂无账单 | 暂无账单 | 暂无账单"
    );
    assert_eq!(
        notice.render(Locale::EnUs),
        "session s-1 | mode code | no billing data | no billing data | no billing data | no billing data | no billing data | no billing data"
    );
}

/// 未知占位索引保持原样，避免静默吞掉模板。
#[test]
fn unknown_placeholder_is_preserved() {
    let rendered = LocalizedText::with_literal(Text::CostSummary, "3").render(Locale::ZhCn);
    assert!(rendered.contains("{1}"), "缺失参数应保留占位符：{rendered}");
}

/// 语言标识可解析、可切换、可回写配置值。
#[test]
fn locale_roundtrip_and_labels() {
    assert_eq!(Locale::parse("zh_CN"), Some(Locale::ZhCn));
    assert_eq!(Locale::parse(" EN-US "), Some(Locale::EnUs));
    assert_eq!(Locale::parse("fr"), None);
    assert_eq!(Locale::default(), Locale::ZhCn);
    assert_eq!(Locale::ZhCn.toggle().as_str(), "en-US");
    assert_eq!(Locale::EnUs.toggle().as_str(), "zh-CN");
}

/// 提问浮层的模板键在中英下均有值且包含操作提示。
#[test]
fn question_templates_cover_both_locales() {
    for key in [
        Text::QuestionFooterHint,
        Text::QuestionCustomPrefix,
        Text::QuestionSupplementPrefix,
        Text::HelpLineComposer,
        Text::HelpLineNavigation,
        Text::HelpLineEditing,
        Text::TranscriptTitle,
    ] {
        assert!(!text(Locale::ZhCn, key).is_empty());
        assert!(!text(Locale::EnUs, key).is_empty());
    }
    assert_eq!(text(Locale::ZhCn, Text::QuestionModeSingle), "单选");
    assert_eq!(text(Locale::EnUs, Text::QuestionModeMultiple), "multiple");
}

/// 权限模式解析与循环必须与 Core 配置取值一致。
#[test]
fn permission_mode_parses_cycles_and_matches_core() {
    assert_eq!(PermissionMode::Default.as_str(), "default");
    assert_eq!(
        PermissionMode::parse("accept_edits"),
        Some(PermissionMode::AcceptEdits)
    );
    assert_eq!(PermissionMode::parse(" plan "), Some(PermissionMode::Plan));
    assert_eq!(PermissionMode::parse("unknown"), None);
    assert_eq!(PermissionMode::Default.next(), PermissionMode::AcceptEdits);
    assert_eq!(PermissionMode::Bypass.next(), PermissionMode::Default);
    let values: Vec<&str> = PermissionMode::all()
        .iter()
        .map(|mode| mode.as_str())
        .collect();
    assert_eq!(values, vec!["default", "accept_edits", "plan", "bypass"]);
}

/// 翻译表拆分后由遍历 `Text::ALL` 保证每个键在两种语言下都有非空文案。
#[test]
fn every_text_key_has_non_empty_translation_in_both_locales() {
    assert!(!Text::ALL.is_empty());
    for key in Text::ALL {
        let zh = text(Locale::ZhCn, *key);
        let en = text(Locale::EnUs, *key);
        assert!(!zh.is_empty(), "缺少中文文案：{key:?}");
        assert!(!en.is_empty(), "缺少英文文案：{key:?}");
    }
}
