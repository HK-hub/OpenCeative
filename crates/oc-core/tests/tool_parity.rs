//! 工具能力对齐测试：grep 上下文/分页、glob 限额、edit 换行适配、read 二进制拒绝、
//! run_command 超时覆盖与 read_spill 分页读取。

mod common;

use std::fs;
use std::sync::Arc;

use common::temp_root;
use oc_core::harness::settings::MAX_COMMAND_TIMEOUT_MS;
use oc_core::harness::{
    BuiltinToolDeps, HarnessSettings, InMemoryToolRegistry, NativeExecutionEnvironment,
    ToolContext, ToolError, ToolRegistry,
};
use oc_protocol::tools;
use serde_json::json;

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
async fn read_file_rejects_binary_content() {
    let root = temp_root("oc-read-binary");
    fs::write(root.join("bin.dat"), [0_u8, 1, 2, 3]).expect("写入二进制文件");
    let registry = InMemoryToolRegistry::builtin_code();
    let tool = registry.get(tools::READ_FILE).expect("read_file");
    let error = tool
        .execute(&context(&root), json!({"path": "bin.dat"}))
        .await
        .expect_err("二进制文件必须拒绝按文本读取");
    assert!(matches!(error, ToolError::BinaryFile(_)), "{error:?}");
}

#[tokio::test]
async fn edit_file_adapts_line_endings_and_rejects_noop() {
    let root = temp_root("oc-edit-eol");
    fs::write(root.join("crlf.txt"), "a\r\nb\r\nc\r\n").expect("写入 CRLF 文件");
    let registry = InMemoryToolRegistry::builtin_code();
    let edit = registry.get(tools::EDIT_FILE).expect("edit_file");
    let ctx = context(&root);
    edit.execute(
        &ctx,
        json!({"path": "crlf.txt", "old_string": "b\n", "new_string": "B\nX\n"}),
    )
    .await
    .expect("LF 编辑应适配 CRLF 文件");
    assert_eq!(
        fs::read_to_string(root.join("crlf.txt")).expect("读取结果"),
        "a\r\nB\r\nX\r\nc\r\n"
    );

    fs::write(root.join("lf.txt"), "one\ntwo\n").expect("写入 LF 文件");
    edit.execute(
        &ctx,
        json!({"path": "lf.txt", "old_string": "one\r\n", "new_string": "ONE\r\n"}),
    )
    .await
    .expect("CRLF 编辑应适配 LF 文件");
    assert_eq!(
        fs::read_to_string(root.join("lf.txt")).expect("读取结果"),
        "ONE\ntwo\n"
    );

    let error = edit
        .execute(
            &ctx,
            json!({"path": "lf.txt", "old_string": "two", "new_string": "two"}),
        )
        .await
        .expect_err("无变化编辑必须拒绝");
    assert!(matches!(error, ToolError::InvalidArguments(_)));
}

#[tokio::test]
async fn grep_supports_context_windows_pagination_and_multi_glob() {
    let root = temp_root("oc-grep-parity");
    fs::write(root.join("a.txt"), "one\ntarget\nafter\n").expect("写入 a.txt");
    fs::write(root.join("b.rs"), "target\n").expect("写入 b.rs");
    fs::write(root.join("c.md"), "target\n").expect("写入 c.md");
    let registry = InMemoryToolRegistry::builtin_code();
    let grep = registry.get(tools::GREP).expect("grep");
    let ctx = context(&root);

    let window = grep
        .execute(
            &ctx,
            json!({
                "pattern": "target",
                "path": "a.txt",
                "before_context": 1,
                "after_context": 0
            }),
        )
        .await
        .expect("上下文窗口检索");
    assert!(
        window.content.contains("a.txt-1- one"),
        "{}",
        window.content
    );
    assert!(
        window.content.contains("a.txt:2: target"),
        "{}",
        window.content
    );
    assert!(!window.content.contains("after"), "{}", window.content);

    let plain = grep
        .execute(
            &ctx,
            json!({"pattern": "target", "path": "a.txt", "line_numbers": false}),
        )
        .await
        .expect("无行号输出");
    assert!(plain.content.contains("a.txt: target"), "{}", plain.content);
    assert!(!plain.content.contains("a.txt:2:"), "{}", plain.content);

    let paged = grep
        .execute(
            &ctx,
            json!({
                "pattern": "target",
                "glob": "**/*.txt, **/*.rs",
                "offset": 1,
                "head_limit": 1
            }),
        )
        .await
        .expect("分页与多 glob 检索");
    assert!(
        paged.content.contains("b.rs:1: target"),
        "{}",
        paged.content
    );
    assert!(!paged.content.contains("a.txt"), "{}", paged.content);

    let limited = grep
        .execute(
            &ctx,
            json!({
                "pattern": "target",
                "glob": "**/*.txt, **/*.rs",
                "head_limit": 1
            }),
        )
        .await
        .expect("head_limit 截断");
    assert!(
        limited.content.contains("a.txt:2: target"),
        "{}",
        limited.content
    );
    assert!(!limited.content.contains("b.rs"), "{}", limited.content);
    assert!(
        limited.content.contains("输出已截断"),
        "{}",
        limited.content
    );

    let unlimited = grep
        .execute(
            &ctx,
            json!({"pattern": "target", "glob": "**/*.txt **/*.rs **/*.md", "head_limit": 0}),
        )
        .await
        .expect("head_limit=0 检索");
    assert!(
        unlimited.content.contains("a.txt:2:"),
        "{}",
        unlimited.content
    );
    assert!(
        unlimited.content.contains("b.rs:1:"),
        "{}",
        unlimited.content
    );
    assert!(
        unlimited.content.contains("c.md:1:"),
        "{}",
        unlimited.content
    );
}

#[tokio::test]
async fn glob_supports_explicit_limit_and_rejects_zero() {
    let root = temp_root("oc-glob-limit");
    for name in ["a.rs", "b.rs", "c.rs"] {
        fs::write(root.join(name), "fn main() {}").expect("写入文件");
    }
    let registry = InMemoryToolRegistry::builtin_code();
    let glob = registry.get(tools::GLOB).expect("glob");
    let ctx = context(&root);
    let limited = glob
        .execute(&ctx, json!({"pattern": "**/*.rs", "limit": 2}))
        .await
        .expect("limit 生效");
    assert_eq!(
        limited
            .content
            .lines()
            .filter(|line| line.ends_with(".rs"))
            .count(),
        2
    );
    assert!(limited.content.contains("输出已截断"));
    let error = glob
        .execute(&ctx, json!({"pattern": "**/*.rs", "limit": 0}))
        .await
        .expect_err("limit=0 必须拒绝");
    assert!(matches!(error, ToolError::InvalidArguments(_)));
}

#[tokio::test]
async fn run_command_validates_timeout_override_bounds() {
    let root = temp_root("oc-command-timeout");
    let registry = InMemoryToolRegistry::builtin_code();
    let command = registry.get(tools::RUN_COMMAND).expect("run_command");
    let ctx = context(&root);
    let zero = command
        .execute(
            &ctx,
            json!({"program": "echo", "args": ["x"], "timeout_ms": 0}),
        )
        .await
        .expect_err("timeout_ms=0 必须拒绝");
    assert!(matches!(zero, ToolError::InvalidArguments(_)));
    let too_large = command
        .execute(
            &ctx,
            json!({"program": "echo", "args": ["x"], "timeout_ms": MAX_COMMAND_TIMEOUT_MS + 1}),
        )
        .await
        .expect_err("超过上限的 timeout_ms 必须拒绝");
    assert!(matches!(too_large, ToolError::InvalidArguments(_)));
}

#[tokio::test]
async fn read_spill_tool_reads_paginated_output() {
    let repositories = common::in_memory_repositories().await;
    let content = "0123456789ABCDEFGHIJ";
    let spill = repositories
        .spills
        .save(Some("session"), "grep", content.to_owned())
        .await
        .expect("保存溢出内容");
    let registry = InMemoryToolRegistry::builtin_code_with_deps(BuiltinToolDeps {
        spills: Some(Arc::clone(&repositories.spills)),
        ..BuiltinToolDeps::default()
    });
    let tool = registry.get(tools::READ_SPILL).expect("read_spill");
    let root = temp_root("oc-spill-read");
    let ctx = context(&root);
    let first = tool
        .execute(
            &ctx,
            json!({"id": format!("spill:{}", spill.id), "offset": 0, "limit": 10}),
        )
        .await
        .expect("读取第一页");
    assert!(!first.is_error, "{}", first.content);
    assert!(first.content.contains("0..10 / 20"), "{}", first.content);
    assert!(
        first.content.contains("下一页 offset=10"),
        "{}",
        first.content
    );
    assert!(first.content.ends_with("0123456789"), "{}", first.content);

    let second = tool
        .execute(&ctx, json!({"id": spill.id, "offset": 10, "limit": 10}))
        .await
        .expect("读取第二页");
    assert!(second.content.contains("10..20 / 20"), "{}", second.content);
    assert!(second.content.contains("已到末尾"), "{}", second.content);
    assert!(second.content.ends_with("ABCDEFGHIJ"), "{}", second.content);

    let missing = tool
        .execute(&ctx, json!({"id": "missing"}))
        .await
        .expect("未知 id 执行成功但返回工具错误");
    assert!(missing.is_error);
    assert!(missing.content.contains("未找到"));
}
