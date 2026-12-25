//! 验证本地工作区工具：基于 ripgrep 引擎的 grep/glob（正则/字面、忽略规则、
//! 隐藏文件、glob 过滤、上下文、限额、取消与可替换 `SearchBackend`），以及
//! 编辑工具的精确替换与歧义保护。

mod common;

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use common::temp_root;
use oc_core::harness::search::{
    GlobRequest, GlobResult, GrepLine, GrepRequest, GrepResult, SearchBackend, SearchError,
    SearchFuture,
};
use oc_core::harness::{
    HarnessSettings, InMemoryToolRegistry, NativeExecutionEnvironment, ToolContext, ToolError,
    ToolRegistry,
};
use serde_json::json;
use tokio::sync::watch;

fn setup_workspace() -> ToolContext {
    let root = temp_root("opencreative-search-test");
    fs::create_dir_all(root.join("src/nested")).expect("创建 src 目录");
    fs::create_dir_all(root.join("ignored")).expect("创建 ignored 目录");
    fs::create_dir_all(root.join("target")).expect("创建 target 目录");
    fs::create_dir_all(root.join("vendor")).expect("创建 vendor 目录");
    fs::create_dir_all(root.join(".hidden")).expect("创建隐藏目录");
    fs::create_dir_all(root.join(".git")).expect("创建 .git 目录");
    fs::create_dir_all(root.join("rgskip-dir")).expect("创建 rgignore 目录");
    fs::write(
        root.join("src/main.rs"),
        "fn main() {\n    println!(\"hello\");\n}\n",
    )
    .expect("写入 main.rs");
    fs::write(root.join("src/lib.rs"), "pub fn greet() {}\n").expect("写入 lib.rs");
    fs::write(
        root.join("src/nested/notes.txt"),
        "todo: fix hello world\nsecond line\nthird line\n",
    )
    .expect("写入 notes.txt");
    fs::write(root.join("ignored/generated.rs"), "fn main() {}\n").expect("写入 ignored");
    fs::write(root.join("target/out.txt"), "hello build\n").expect("写入 target");
    fs::write(root.join("vendor/skip.txt"), "hello skip\n").expect("写入 vendor");
    fs::write(root.join(".hidden/secret.txt"), "hello hidden\n").expect("写入隐藏文件");
    fs::write(root.join("rgskip.txt"), "hello rgskip\n").expect("写入 rgignore 文件");
    fs::write(root.join("rgskip-dir/skip.txt"), "hello rgskip dir\n")
        .expect("写入 rgignore 目录文件");
    fs::write(root.join(".gitignore"), "ignored/\ntarget/\n").expect("写入 .gitignore");
    fs::write(root.join(".ignore"), "vendor/\n").expect("写入 .ignore");
    fs::write(root.join(".rgignore"), "rgskip.txt\nrgskip-dir/\n").expect("写入 .rgignore");
    fs::write(root.join("bin.dat"), [b'h', b'e', b'l', b'l', b'o', 0, 1]).expect("写入二进制文件");
    let (_tx, rx) = watch::channel(false);
    ToolContext::new(
        &root,
        Arc::new(HarnessSettings::default()),
        rx,
        Arc::new(NativeExecutionEnvironment),
    )
    .expect("创建工具上下文")
}

#[tokio::test]
async fn grep_uses_ripgrep_engine_with_regex_literal_context_and_ignore_rules() {
    let context = setup_workspace();
    let registry = InMemoryToolRegistry::builtin_code();
    let grep = registry.get("grep").expect("grep 已注册");

    let output = grep
        .execute(&context, json!({"pattern": "h[ae]llo"}))
        .await
        .expect("grep 执行成功");
    assert!(
        output.content.contains("src/main.rs:2:"),
        "实际输出：{}",
        output.content
    );
    assert!(
        output.content.contains("src/nested/notes.txt:1:"),
        "实际输出：{}",
        output.content
    );
    assert!(
        output.content.contains(".hidden/secret.txt:1:"),
        "默认应检索隐藏文件：{}",
        output.content
    );
    assert!(!output.content.contains("ignored/generated.rs"));
    assert!(!output.content.contains("target/out.txt"));
    assert!(!output.content.contains("vendor/skip.txt"));
    assert!(!output.content.contains("rgskip.txt"));
    assert!(!output.content.contains("rgskip-dir/skip.txt"));
    assert!(!output.content.contains("bin.dat"));

    let literal = grep
        .execute(&context, json!({"pattern": "h[ae]llo", "literal": true}))
        .await
        .expect("字面检索成功");
    assert_eq!(literal.content, "未匹配到内容");

    let filtered = grep
        .execute(&context, json!({"pattern": "fn main", "glob": "**/*.rs"}))
        .await
        .expect("glob 过滤成功");
    assert!(filtered.content.contains("src/main.rs:1:"));
    assert!(!filtered.content.contains("src/nested/notes.txt"));
    assert!(!filtered.content.contains("ignored/generated.rs"));

    let with_context = grep
        .execute(
            &context,
            json!({"pattern": "hello", "path": "src/nested", "context": 1}),
        )
        .await
        .expect("上下文检索成功");
    assert!(
        with_context
            .content
            .contains("notes.txt:1: todo: fix hello world"),
        "实际输出：{}",
        with_context.content
    );
    assert!(
        with_context.content.contains("notes.txt-2- second line"),
        "实际输出：{}",
        with_context.content
    );

    let single_file = grep
        .execute(
            &context,
            json!({"pattern": "println", "path": "src/main.rs"}),
        )
        .await
        .expect("单文件检索成功");
    assert!(
        single_file.content.starts_with("main.rs:2: "),
        "实际输出：{}",
        single_file.content
    );
    let single_file_filtered = grep
        .execute(
            &context,
            json!({"pattern": "println", "path": "src/main.rs", "glob": "**/*.rs"}),
        )
        .await
        .expect("单文件 glob 过滤成功");
    assert!(single_file_filtered.content.contains("main.rs:2:"));
    let single_file_excluded = grep
        .execute(
            &context,
            json!({"pattern": "println", "path": "src/main.rs", "glob": "**/*.txt"}),
        )
        .await
        .expect("单文件 glob 排除成功");
    assert_eq!(single_file_excluded.content, "未匹配到内容");

    let case_insensitive = grep
        .execute(
            &context,
            json!({"pattern": "HELLO", "case_sensitive": false, "glob": "src/main.rs"}),
        )
        .await
        .expect("忽略大小写检索成功");
    assert!(case_insensitive.content.contains("src/main.rs:2:"));

    let invalid_pattern = grep
        .execute(&context, json!({"pattern": "("}))
        .await
        .expect_err("非法正则应失败");
    assert!(matches!(invalid_pattern, ToolError::InvalidArguments(_)));

    let invalid_glob = grep
        .execute(&context, json!({"pattern": "fn", "glob": "src/[unclosed"}))
        .await
        .expect_err("非法 glob 应失败");
    assert!(matches!(invalid_glob, ToolError::InvalidArguments(_)));
}

#[tokio::test]
async fn grep_respects_line_limit_and_cancellation() {
    let context = setup_workspace();
    let root: PathBuf = context.cwd.clone();
    fs::write(
        root.join("many.txt"),
        "needle 1\nneedle 2\nneedle 3\nneedle 4\nneedle 5\n",
    )
    .expect("写入测试文件");
    let (_tx, rx) = watch::channel(false);
    let settings = Arc::new(HarnessSettings {
        max_list_entries: 3,
        ..HarnessSettings::default()
    });
    let limited_context =
        ToolContext::new(&root, settings, rx, Arc::new(NativeExecutionEnvironment))
            .expect("创建限额上下文");
    let registry = InMemoryToolRegistry::builtin_code();
    let grep = registry.get("grep").expect("grep 已注册");
    let output = grep
        .execute(
            &limited_context,
            json!({"pattern": "needle", "path": "many.txt"}),
        )
        .await
        .expect("grep 执行成功");
    assert!(
        output.content.contains("输出已截断"),
        "应标记截断：{}",
        output.content
    );
    assert_eq!(
        output
            .content
            .lines()
            .filter(|line| line.starts_with("many.txt:"))
            .count(),
        3
    );

    let (_tx, cancelled) = watch::channel(true);
    let cancelled_context = ToolContext::new(
        &root,
        Arc::new(HarnessSettings::default()),
        cancelled,
        Arc::new(NativeExecutionEnvironment),
    )
    .expect("创建取消上下文");
    let error = grep
        .execute(&cancelled_context, json!({"pattern": "needle"}))
        .await
        .expect_err("已取消应失败");
    assert!(matches!(error, ToolError::Cancelled));
}

#[tokio::test]
async fn glob_tool_respects_ignore_rules_hidden_option_and_limit() {
    let context = setup_workspace();
    let registry = InMemoryToolRegistry::builtin_code();
    let glob = registry.get("glob").expect("glob 已注册");

    let output = glob
        .execute(&context, json!({"pattern": "**/*.rs"}))
        .await
        .expect("glob 执行成功");
    assert!(output.content.contains("src/main.rs"));
    assert!(output.content.contains("src/lib.rs"));
    assert!(
        !output.content.contains("ignored/generated.rs"),
        "应遵循 .gitignore：{}",
        output.content
    );
    assert!(!output.content.contains(".hidden"));

    let hidden = glob
        .execute(&context, json!({"pattern": "**/*.txt", "hidden": true}))
        .await
        .expect("包含隐藏文件成功");
    assert!(hidden.content.contains(".hidden/secret.txt"));
    assert!(hidden.content.contains("src/nested/notes.txt"));
    assert!(!hidden.content.contains("target/out.txt"));
    assert!(!hidden.content.contains("vendor/skip.txt"));
    assert!(!hidden.content.contains("rgskip-dir/skip.txt"));
    assert!(!hidden.content.contains(".git/"));

    let basename = glob
        .execute(&context, json!({"pattern": "*.rs"}))
        .await
        .expect("无斜杠 glob 成功");
    assert!(basename.content.contains("src/main.rs"));
    assert!(basename.content.contains("src/lib.rs"));

    let (_tx, rx) = watch::channel(false);
    let limited_context = ToolContext::new(
        &context.cwd,
        Arc::new(HarnessSettings {
            max_list_entries: 1,
            ..HarnessSettings::default()
        }),
        rx,
        Arc::new(NativeExecutionEnvironment),
    )
    .expect("创建限额上下文");
    let limited = glob
        .execute(&limited_context, json!({"pattern": "**/*.rs"}))
        .await
        .expect("限额 glob 成功");
    assert!(limited.content.contains("输出已截断"));
    assert_eq!(
        limited
            .content
            .lines()
            .filter(|line| line.ends_with(".rs"))
            .count(),
        1
    );
}

struct FakeSearch;

impl SearchBackend for FakeSearch {
    fn grep(
        &self,
        request: GrepRequest,
        _cancel: watch::Receiver<bool>,
    ) -> SearchFuture<'_, Result<GrepResult, SearchError>> {
        Box::pin(async move {
            Ok(GrepResult {
                lines: vec![GrepLine {
                    path: format!("fake:{}", request.pattern),
                    line_number: 1,
                    text: "fake".to_owned(),
                    is_match: true,
                }],
                truncated: false,
            })
        })
    }

    fn glob(
        &self,
        request: GlobRequest,
        _cancel: watch::Receiver<bool>,
    ) -> SearchFuture<'_, Result<GlobResult, SearchError>> {
        Box::pin(async move {
            Ok(GlobResult {
                paths: vec![format!("fake:{}", request.pattern)],
                truncated: false,
            })
        })
    }
}

#[tokio::test]
async fn search_backend_port_can_be_replaced_for_tools() {
    let context = setup_workspace();
    let registry = InMemoryToolRegistry::builtin_code_with_search(Arc::new(FakeSearch));
    let grep = registry.get("grep").expect("grep 已注册");
    let output = grep
        .execute(&context, json!({"pattern": "abc"}))
        .await
        .expect("替身后端执行成功");
    assert!(output.content.contains("fake:abc:1: fake"));

    let glob = registry.get("glob").expect("glob 已注册");
    let output = glob
        .execute(&context, json!({"pattern": "*.rs"}))
        .await
        .expect("替身后端执行成功");
    assert!(output.content.contains("fake:*.rs"));
}

#[tokio::test]
async fn edit_file_rejects_ambiguous_matches_unless_replace_all() {
    let context = setup_workspace();
    fs::write(context.cwd.join("edit.txt"), "alpha beta\nalpha gamma\n").expect("写入编辑测试文件");
    let registry = InMemoryToolRegistry::builtin_code();
    let edit = registry.get("edit_file").expect("edit_file 已注册");

    let ambiguous = edit
        .execute(
            &context,
            json!({
                "path": "edit.txt",
                "old_string": "alpha",
                "new_string": "delta"
            }),
        )
        .await
        .expect_err("多处命中应拒绝");
    assert!(matches!(ambiguous, ToolError::InvalidArguments(_)));
    assert_eq!(
        fs::read_to_string(context.cwd.join("edit.txt")).expect("读取文件"),
        "alpha beta\nalpha gamma\n"
    );

    let replaced = edit
        .execute(
            &context,
            json!({
                "path": "edit.txt",
                "old_string": "alpha",
                "new_string": "delta",
                "replace_all": true
            }),
        )
        .await
        .expect("replace_all 应成功");
    assert!(replaced.content.contains("已替换 2 处文本"));
    assert_eq!(
        fs::read_to_string(context.cwd.join("edit.txt")).expect("读取文件"),
        "delta beta\ndelta gamma\n"
    );
}
