//! 内置示例技能：无需文件系统即可被索引与加载，用户/项目同名技能可覆盖。

use std::collections::BTreeMap;
use std::path::PathBuf;

use super::types::{SkillDocument, SkillMetadata, SkillScope};

const CODE_REVIEW_BODY: &str = r#"# Code Review

在审查代码时：

1. 先读取变更文件与相邻调用方，确认真实行为而不是只看 diff。
2. 检查正确性、并发/取消、错误处理、权限与敏感信息泄漏。
3. 按严重程度列出问题，并给出文件路径、行号与可验证的修复建议。
4. 不修改文件，除非用户明确要求修复。
"#;

const RELEASE_NOTES_BODY: &str = r#"# Release Notes

生成发布说明时：

1. 按新增、修复、变更、安全分组。
2. 只引用已提交或已合并的变更，不臆造版本号与日期。
3. 对破坏性变更明确标注迁移步骤。
"#;

/// 返回全部内置技能文档。
pub(super) fn builtin_documents() -> Vec<SkillDocument> {
    vec![
        document(
            "code-review",
            "审查代码改动并输出带文件位置与严重程度的问题清单",
            &["read_file", "grep", "glob", "list_dir"],
            CODE_REVIEW_BODY,
        ),
        document(
            "release-notes",
            "根据仓库变更生成分组发布说明与迁移提示",
            &["read_file", "grep", "run_command"],
            RELEASE_NOTES_BODY,
        ),
    ]
}

/// 按名称获取内置技能。
pub(super) fn builtin_document(name: &str) -> Option<SkillDocument> {
    builtin_documents()
        .into_iter()
        .find(|document| document.metadata.name == name)
}

fn document(name: &str, description: &str, allowed_tools: &[&str], body: &str) -> SkillDocument {
    SkillDocument {
        metadata: SkillMetadata {
            name: name.to_owned(),
            description: description.to_owned(),
            scope: SkillScope::Builtin,
            dir: PathBuf::from(format!("builtin:{name}")),
            entry_file: PathBuf::from(format!("builtin:{name}/SKILL.md")),
            allowed_tools: allowed_tools
                .iter()
                .map(|tool| (*tool).to_owned())
                .collect(),
            metadata: BTreeMap::new(),
            license: Some("MIT".to_owned()),
            compatibility: Some("opencreative>=0.1".to_owned()),
            model: None,
            disable_model_invocation: false,
        },
        body: body.to_owned(),
    }
}
