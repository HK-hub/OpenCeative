//! 默认解析器入口的边界校验单测。

use std::fs;
use std::sync::Arc;

use crate::harness::prompt_input::{
    DefaultPromptInputResolver, FileCommandCatalog, PromptInputError, PromptInputRequest,
    PromptInputResolver, PromptInputSettings,
};
use crate::harness::skills::FileSkillCatalog;
use crate::harness::tools::StdWorkspaceFs;

#[test]
fn resolver_rejects_oversized_command_arguments_for_builtin_commands() {
    let root = std::env::temp_dir().join(format!("oc-prompt-resolver-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&root).expect("创建临时目录");
    let resolver = DefaultPromptInputResolver::new(
        Arc::new(FileSkillCatalog::default()),
        Arc::new(FileCommandCatalog::with_user_root(
            root.join("user-commands"),
        )),
        Arc::new(StdWorkspaceFs),
    );
    let request = PromptInputRequest {
        text: "/help oversized-args".to_owned(),
        attachments: Vec::new(),
        cwd: root.clone(),
        additional_dirs: Vec::new(),
        settings: PromptInputSettings {
            max_command_args_chars: 4,
            ..PromptInputSettings::default()
        },
    };
    let error = resolver.resolve(request).expect_err("超长命令参数应被拒绝");
    assert_eq!(error, PromptInputError::CommandArgsTooLong { max: 4 });
    let _ = fs::remove_dir_all(root);
}
