//! 多根工作区路径解析与附加目录规范化白盒测试。

use std::fs;
use std::path::PathBuf;

use crate::harness::tools::ToolError;
use crate::harness::tools::support::resolve_workspace_path;
use crate::harness::workspace_roots::{
    MAX_ADDITIONAL_DIRS, WorkspaceDirError, normalize_additional_dirs,
};

struct Fixture {
    root: PathBuf,
    main: PathBuf,
    extra: PathBuf,
    outside: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let root =
            std::env::temp_dir().join(format!("oc-workspace-roots-{}", uuid::Uuid::new_v4()));
        let main = root.join("main");
        let extra = root.join("extra");
        let outside = root.join("outside");
        for dir in [&main, &extra, &outside] {
            fs::create_dir_all(dir).expect("创建测试目录");
        }
        fs::write(main.join("main.txt"), "main").expect("写入主文件");
        fs::write(extra.join("extra.txt"), "extra").expect("写入附加文件");
        fs::write(outside.join("secret.txt"), "secret").expect("写入外部文件");
        Self {
            root: root.canonicalize().expect("规范化测试根"),
            main: main.canonicalize().expect("规范化主目录"),
            extra: extra.canonicalize().expect("规范化附加目录"),
            outside: outside.canonicalize().expect("规范化外部目录"),
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn additional_roots_allow_only_absolute_paths_and_reject_escape() {
    let fixture = Fixture::new();
    let extra_roots = std::slice::from_ref(&fixture.extra);
    let extra_file = fixture.extra.join("extra.txt");
    let resolved =
        resolve_workspace_path(&fixture.main, extra_roots, &extra_file.to_string_lossy())
            .expect("显式附加目录内的绝对路径应允许");
    assert_eq!(resolved, extra_file);

    let missing = fixture.extra.join("new.txt");
    let resolved_missing =
        resolve_workspace_path(&fixture.main, extra_roots, &missing.to_string_lossy())
            .expect("附加目录内尚不存在的文件应可解析");
    assert_eq!(resolved_missing, missing);

    let main_file = resolve_workspace_path(&fixture.main, extra_roots, "main.txt")
        .expect("相对路径应解析到主 cwd");
    assert_eq!(main_file, fixture.main.join("main.txt"));

    let outside = fixture.outside.join("secret.txt");
    let error = resolve_workspace_path(&fixture.main, extra_roots, &outside.to_string_lossy())
        .expect_err("未授权绝对路径必须拒绝");
    assert!(matches!(error, ToolError::PathOutsideWorkspace(_)));

    let relative_escape = format!(
        "../{}/extra.txt",
        fixture.extra.file_name().expect("目录名").to_string_lossy()
    );
    let error = resolve_workspace_path(&fixture.main, extra_roots, &relative_escape)
        .expect_err("相对路径越界必须拒绝");
    assert!(matches!(error, ToolError::PathOutsideWorkspace(_)));
}

#[test]
fn normalize_additional_dirs_dedups_filters_main_and_validates_entries() {
    let fixture = Fixture::new();
    let extra = fixture.extra.to_string_lossy().into_owned();
    let main = fixture.main.to_string_lossy().into_owned();
    let normalized =
        normalize_additional_dirs(&fixture.main, &[extra.clone(), extra.clone(), main.clone()])
            .expect("规范化附加目录");
    assert_eq!(normalized, vec![extra.clone()]);

    let file = fixture.extra.join("extra.txt");
    let error = normalize_additional_dirs(&fixture.main, &[file.to_string_lossy().into_owned()])
        .expect_err("文件不能作为附加目录");
    assert!(matches!(error, WorkspaceDirError::NotDirectory(_)));

    let missing = fixture.root.join("missing").to_string_lossy().into_owned();
    let error = normalize_additional_dirs(&fixture.main, &[missing]).expect_err("缺失目录必须拒绝");
    assert!(matches!(error, WorkspaceDirError::NotAccessible(_)));

    let too_many = vec![extra; MAX_ADDITIONAL_DIRS + 1];
    let error = normalize_additional_dirs(&fixture.main, &too_many).expect_err("超过上限必须拒绝");
    assert!(matches!(error, WorkspaceDirError::TooMany { .. }));
}
