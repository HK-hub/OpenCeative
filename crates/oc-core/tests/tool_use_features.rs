//! 工具层 P1 能力测试：read_file 行范围、grep 输出模式/多行/类型、edit_file 原子多编辑。

use std::fs;
use std::sync::Arc;

use oc_core::harness::{
    HarnessSettings, InMemoryToolRegistry, NativeExecutionEnvironment, ToolContext, ToolRegistry,
};
use oc_protocol::tools;
use serde_json::json;

fn temp_workspace(prefix: &str) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("{prefix}-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&root).expect("创建工作区");
    root
}

fn context(cwd: &std::path::Path) -> ToolContext {
    let (_tx, rx) = tokio::sync::watch::channel(false);
    ToolContext::new(
        cwd,
        Arc::new(HarnessSettings::default()),
        rx,
        Arc::new(NativeExecutionEnvironment),
    )
    .expect("构造工具上下文")
}

#[tokio::test]
async fn read_file_supports_line_range_and_line_numbers() {
    let root = temp_workspace("oc-read-range");
    fs::write(root.join("demo.txt"), "one\ntwo\nthree\nfour\n").expect("写入文件");
    let registry = InMemoryToolRegistry::builtin_code();
    let tool = registry.get(tools::READ_FILE).expect("read_file");
    let ctx = context(&root);
    let output = tool
        .execute(
            &ctx,
            json!({"path": "demo.txt", "start_line": 2, "end_line": 3, "line_numbers": true}),
        )
        .await
        .expect("读取成功");
    assert!(output.content.contains("     2\ttwo"));
    assert!(output.content.contains("     3\tthree"));
    assert!(!output.content.contains("one"));
    let invalid = tool
        .execute(
            &ctx,
            json!({"path": "demo.txt", "start_line": 3, "end_line": 2}),
        )
        .await;
    assert!(invalid.is_err(), "非法行范围必须拒绝");
}

#[tokio::test]
async fn grep_supports_output_modes_multiline_and_file_type() {
    let root = temp_workspace("oc-grep-modes");
    fs::write(root.join("a.rs"), "foo\nbar\nneedle\n").expect("写入 rust 文件");
    fs::write(root.join("b.py"), "foo\nbar\nfoo\n").expect("写入 python 文件");
    let registry = InMemoryToolRegistry::builtin_code();
    let tool = registry.get(tools::GREP).expect("grep");
    let ctx = context(&root);

    let files = tool
        .execute(
            &ctx,
            json!({"pattern": "foo", "output_mode": "files_with_matches"}),
        )
        .await
        .expect("文件列表模式");
    assert!(files.content.contains("a.rs"));
    assert!(files.content.contains("b.py"));
    let counts = tool
        .execute(&ctx, json!({"pattern": "foo", "output_mode": "count"}))
        .await
        .expect("计数模式");
    assert!(counts.content.contains("b.py:2"), "{}", counts.content);
    let typed = tool
        .execute(&ctx, json!({"pattern": "foo", "type": "rust"}))
        .await
        .expect("类型过滤");
    assert!(typed.content.contains("a.rs"));
    assert!(!typed.content.contains("b.py"));
    let multiline = tool
        .execute(
            &ctx,
            json!({"pattern": "foo\\nbar", "multiline": true, "path": "a.rs"}),
        )
        .await
        .expect("多行匹配");
    assert!(multiline.content.contains("foo"), "{}", multiline.content);
}

#[tokio::test]
async fn edit_file_applies_multi_edits_atomically() {
    let root = temp_workspace("oc-edit-batch");
    let path = root.join("demo.txt");
    fs::write(&path, "alpha beta gamma").expect("写入文件");
    let registry = InMemoryToolRegistry::builtin_code();
    let tool = registry.get(tools::EDIT_FILE).expect("edit_file");
    let ctx = context(&root);
    let failure = tool
        .execute(
            &ctx,
            json!({
                "path": "demo.txt",
                "edits": [
                    {"old_string": "alpha", "new_string": "ALPHA"},
                    {"old_string": "missing", "new_string": "x"}
                ]
            }),
        )
        .await;
    assert!(failure.is_err(), "任一编辑失败必须整体失败");
    assert_eq!(
        fs::read_to_string(&path).expect("读取文件"),
        "alpha beta gamma",
        "失败时不得产生部分写入"
    );
    let success = tool
        .execute(
            &ctx,
            json!({
                "path": "demo.txt",
                "edits": [
                    {"old_string": "alpha", "new_string": "ALPHA"},
                    {"old_string": "gamma", "new_string": "GAMMA"}
                ]
            }),
        )
        .await
        .expect("多编辑成功");
    assert!(!success.is_error, "{}", success.content);
    assert_eq!(
        fs::read_to_string(&path).expect("读取文件"),
        "ALPHA beta GAMMA"
    );
}
