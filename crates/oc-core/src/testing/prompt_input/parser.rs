//! 命令、提及、代码围栏与模板参数解析的单测。

use crate::harness::prompt_input::{expand_command_template, parse_input};

#[test]
fn parse_command_only_at_message_start_and_without_extra_slashes() {
    let parsed = parse_input("  /review src/lib.rs \"missing tests\"");
    let command = parsed.command.expect("应识别斜杠命令");
    assert_eq!(command.name, "review");
    assert_eq!(command.args, "src/lib.rs \"missing tests\"");

    assert!(parse_input("/etc/hosts").command.is_none());
    assert!(parse_input("/ ").command.is_none());
    assert!(parse_input("//comment").command.is_none());
    assert!(parse_input("正文中的 /review").command.is_none());
    assert!(parse_input("/team:review x").command.is_some());
}

#[test]
fn parse_file_mentions_supports_quotes_ranges_and_boundaries() {
    let parsed = parse_input("请看 @src/main.rs 和 @\"docs/my file.md\"#L10-L20 以及 @docs#L2");
    let paths: Vec<_> = parsed
        .file_mentions
        .iter()
        .map(|mention| {
            (
                mention.path.as_str(),
                mention.line_range.map(|range| (range.start, range.end)),
            )
        })
        .collect();
    assert_eq!(
        paths,
        vec![
            ("src/main.rs", None),
            ("docs/my file.md", Some((10, Some(20)))),
            ("docs", Some((2, None))),
        ]
    );
}

#[test]
fn parse_file_mentions_ignores_emails_escapes_and_code() {
    let parsed = parse_input(
        "mail a@example.com 和 \\@escaped.rs\n`@inline.rs`\n```rs\n@fenced.rs\n```\n看@真实.rs",
    );
    let paths: Vec<_> = parsed
        .file_mentions
        .iter()
        .map(|mention| mention.path.as_str())
        .collect();
    assert_eq!(paths, vec!["真实.rs"]);
}

#[test]
fn parse_skill_mentions_only_lowercase_names_and_dedupes() {
    let parsed = parse_input(
        "用 $code-review 和 $code-review，忽略 $HOME $1 $Deploy，`$inline-skill`\n```\n$fenced-skill\n```\n用$deploy",
    );
    assert_eq!(
        parsed.skill_mentions,
        vec!["code-review".to_owned(), "deploy".to_owned()]
    );
}

#[test]
fn command_template_expands_arguments_without_recursive_substitution() {
    let expanded = expand_command_template(
        "Review $1 for $2 and note $ARGUMENTS",
        "src/lib.rs \"missing tests\" extra",
    );
    assert_eq!(
        expanded,
        "Review src/lib.rs for missing tests extra and note src/lib.rs \"missing tests\" extra"
    );
    assert_eq!(
        expand_command_template("Run", "a b"),
        "Run\n\nARGUMENTS: a b"
    );
    assert_eq!(
        expand_command_template("Image $1.", "[Image 1]"),
        "Image [Image 1]."
    );
    assert_eq!(
        expand_command_template("Literal $ARGUMENTS", "contains $1"),
        "Literal contains $1"
    );
}
