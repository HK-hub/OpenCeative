//! 验证工作区文件工具：注册表、路径边界、读写/列目录/移动/删除、命令工具与可替换 `WorkspaceFs` 端口。

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use common::temp_root;
use oc_core::harness::search::RipgrepSearch;
use oc_core::harness::{
    BuiltinToolDeps, DirEntryInfo, HarnessSettings, InMemoryToolRegistry,
    NativeExecutionEnvironment, PathKind, ToolContext, ToolError, ToolRegistry, WorkspaceFs,
};
use serde_json::json;
use tokio::sync::watch;

fn workspace_context(root: &Path) -> (ToolContext, watch::Sender<bool>) {
    let (tx, rx) = watch::channel(false);
    let context = ToolContext::new(
        root,
        Arc::new(HarnessSettings::default()),
        rx,
        Arc::new(NativeExecutionEnvironment),
    )
    .expect("创建工具上下文");
    (context, tx)
}

#[test]
fn registry_contains_expected_builtins() {
    let registry = InMemoryToolRegistry::builtin_code();
    for name in [
        oc_protocol::tools::READ_FILE,
        oc_protocol::tools::WRITE_FILE,
        oc_protocol::tools::EDIT_FILE,
        oc_protocol::tools::DELETE_FILE,
        oc_protocol::tools::MOVE_FILE,
        oc_protocol::tools::LIST_DIR,
        oc_protocol::tools::GLOB,
        oc_protocol::tools::GREP,
        oc_protocol::tools::RUN_COMMAND,
        oc_protocol::tools::TODO_WRITE,
        oc_protocol::tools::WEB_FETCH,
        oc_protocol::tools::WEB_SEARCH,
    ] {
        assert!(registry.get(name).is_some(), "缺少内置工具：{name}");
    }
    assert_eq!(
        registry.definitions().len(),
        12,
        "无记忆端口时只注册 12 个内置工具"
    );
}

#[tokio::test]
async fn path_resolution_rejects_parent_traversal_and_outside_absolute_paths() {
    let root = temp_root("opencreative-tool-path-test");
    let outside = temp_root("opencreative-tool-outside-test");
    fs::write(outside.join("outside.txt"), "secret").expect("写入工作区外文件");
    let (context, _cancel_tx) = workspace_context(&root);
    let registry = InMemoryToolRegistry::builtin_code();
    let read = registry
        .get(oc_protocol::tools::READ_FILE)
        .expect("read_file 已注册");

    let parent_traversal = read
        .execute(&context, json!({"path": "../escape.txt"}))
        .await
        .expect_err("父目录逃逸应被拒绝");
    assert!(matches!(
        parent_traversal,
        ToolError::PathOutsideWorkspace(_)
    ));

    let nested_traversal = read
        .execute(&context, json!({"path": "sub/../escape.txt"}))
        .await
        .expect_err("嵌套 .. 逃逸应被拒绝");
    assert!(matches!(
        nested_traversal,
        ToolError::PathOutsideWorkspace(_)
    ));

    let outside_absolute = outside.join("outside.txt");
    let absolute = read
        .execute(
            &context,
            json!({"path": outside_absolute.to_string_lossy()}),
        )
        .await
        .expect_err("工作区外绝对路径应被拒绝");
    assert!(matches!(absolute, ToolError::PathOutsideWorkspace(_)));
}

#[tokio::test]
async fn read_write_list_move_delete_tools_operate_inside_workspace() {
    let root = temp_root("opencreative-tool-file-test");
    let (context, _cancel_tx) = workspace_context(&root);
    let registry = InMemoryToolRegistry::builtin_code();
    let write = registry
        .get(oc_protocol::tools::WRITE_FILE)
        .expect("write_file 已注册");
    let read = registry
        .get(oc_protocol::tools::READ_FILE)
        .expect("read_file 已注册");
    let list = registry
        .get(oc_protocol::tools::LIST_DIR)
        .expect("list_dir 已注册");
    let move_file = registry
        .get(oc_protocol::tools::MOVE_FILE)
        .expect("move_file 已注册");
    let delete = registry
        .get(oc_protocol::tools::DELETE_FILE)
        .expect("delete_file 已注册");

    let written = write
        .execute(
            &context,
            json!({"path": "nested/hello.txt", "content": "你好，世界"}),
        )
        .await
        .expect("写入成功");
    assert!(written.content.contains("已写入"));

    let read_output = read
        .execute(&context, json!({"path": "nested/hello.txt"}))
        .await
        .expect("读取成功");
    assert_eq!(read_output.content, "你好，世界");
    assert!(!read_output.is_error);

    let listed = list
        .execute(&context, json!({"path": "."}))
        .await
        .expect("列目录成功");
    assert!(listed.content.contains("nested/"));

    let moved = move_file
        .execute(
            &context,
            json!({"from": "nested/hello.txt", "to": "moved/renamed.txt"}),
        )
        .await
        .expect("移动成功");
    assert!(moved.content.contains("已移动"));
    assert!(!root.join("nested/hello.txt").exists());
    assert_eq!(
        fs::read_to_string(root.join("moved/renamed.txt")).expect("读取移动后文件"),
        "你好，世界"
    );

    let existing_target = move_file
        .execute(
            &context,
            json!({"from": "moved/renamed.txt", "to": "moved/renamed.txt"}),
        )
        .await
        .expect_err("目标已存在应失败");
    assert!(matches!(existing_target, ToolError::InvalidArguments(_)));

    let deleted = delete
        .execute(&context, json!({"path": "moved/renamed.txt"}))
        .await
        .expect("删除成功");
    assert!(deleted.content.contains("已删除文件"));
    assert!(!root.join("moved/renamed.txt").exists());
}

#[tokio::test]
async fn run_command_tool_executes_without_shell_and_returns_output() {
    let root = temp_root("opencreative-tool-command-test");
    let (context, _cancel_tx) = workspace_context(&root);
    let registry = InMemoryToolRegistry::builtin_code();
    let command = registry
        .get(oc_protocol::tools::RUN_COMMAND)
        .expect("run_command 已注册");
    let output = command
        .execute(&context, json!({"program": "rustc", "args": ["--version"]}))
        .await
        .expect("命令可执行");
    assert!(!output.is_error);
    assert!(output.content.contains("rustc"));
}

struct FakeFs;

impl WorkspaceFs for FakeFs {
    fn kind(&self, path: &Path) -> Result<PathKind, ToolError> {
        if path.extension().is_some() {
            Ok(PathKind::File)
        } else {
            Ok(PathKind::Directory)
        }
    }

    fn read_limited(&self, _path: &Path, _max_bytes: usize) -> Result<(Vec<u8>, bool), ToolError> {
        Ok((b"fake-content".to_vec(), false))
    }

    fn read_all(&self, _path: &Path) -> Result<Vec<u8>, ToolError> {
        Ok(b"fake-content".to_vec())
    }

    fn write(&self, _path: &Path, _content: &[u8]) -> Result<(), ToolError> {
        Ok(())
    }

    fn remove_file(&self, _path: &Path) -> Result<(), ToolError> {
        Ok(())
    }

    fn rename(&self, _from: &Path, _to: &Path) -> Result<(), ToolError> {
        Ok(())
    }

    fn create_dir_all(&self, _path: &Path) -> Result<(), ToolError> {
        Ok(())
    }

    fn list_dir(&self, _path: &Path) -> Result<Vec<DirEntryInfo>, ToolError> {
        Ok(vec![DirEntryInfo {
            name: "fake-dir".to_owned(),
            is_dir: true,
        }])
    }
}

#[tokio::test]
async fn workspace_fs_port_can_be_replaced_for_file_tools() {
    let root: PathBuf = temp_root("opencreative-tool-fake-fs-test");
    let (context, _cancel_tx) = workspace_context(&root);
    let registry = InMemoryToolRegistry::builtin_code_with_deps(BuiltinToolDeps {
        fs: Arc::new(FakeFs),
        search: Arc::new(RipgrepSearch),
        ..BuiltinToolDeps::default()
    });
    let read = registry
        .get(oc_protocol::tools::READ_FILE)
        .expect("read_file 已注册");
    let output = read
        .execute(&context, json!({"path": "any.txt"}))
        .await
        .expect("替身文件系统读取成功");
    assert_eq!(output.content, "fake-content");

    let list = registry
        .get(oc_protocol::tools::LIST_DIR)
        .expect("list_dir 已注册");
    let output = list
        .execute(&context, json!({"path": "."}))
        .await
        .expect("替身文件系统列目录成功");
    assert!(output.content.contains("fake-dir/"));
}
