//! 助手参数解析测试：覆盖合法组合与全部失败路径。

use oc_sandbox_native::args::{HelperArgsError, HelperMode, parse};

#[test]
fn parses_landlock_request_with_multiple_write_paths() {
    // 路径必须是当前平台的绝对路径，避免 Windows 下把 `/workspace` 判为相对路径。
    let workspace = std::env::temp_dir().join("oc-workspace");
    let cache = std::env::temp_dir().join("oc-cache");
    let workspace = workspace.to_string_lossy().into_owned();
    let cache = cache.to_string_lossy().into_owned();
    let request = parse([
        "landlock".to_owned(),
        "--write".to_owned(),
        workspace.clone(),
        "--write".to_owned(),
        cache.clone(),
        "--".to_owned(),
        "cargo".to_owned(),
        "test".to_owned(),
        "--release".to_owned(),
    ])
    .expect("应解析成功");
    assert_eq!(request.mode, HelperMode::Landlock);
    assert_eq!(request.write_paths, vec![workspace, cache]);
    assert_eq!(request.program, "cargo");
    assert_eq!(request.program_args, vec!["test", "--release"]);
}

#[test]
fn rejects_missing_mode() {
    assert_eq!(
        parse(Vec::<String>::new()).unwrap_err(),
        HelperArgsError::MissingMode
    );
}

#[test]
fn rejects_unknown_mode() {
    assert!(matches!(
        parse(["seccomp"]).unwrap_err(),
        HelperArgsError::UnknownMode(_)
    ));
}

#[test]
fn rejects_relative_write_path() {
    assert!(matches!(
        parse(["landlock", "--write", "relative/dir", "--", "ls"]).unwrap_err(),
        HelperArgsError::RelativeWritePath(_)
    ));
}

#[test]
fn rejects_missing_write_value_and_missing_program() {
    assert_eq!(
        parse(["landlock", "--write"]).unwrap_err(),
        HelperArgsError::MissingWritePath
    );
    assert_eq!(
        parse(["landlock", "--"]).unwrap_err(),
        HelperArgsError::MissingProgram
    );
    assert_eq!(
        parse(["landlock"]).unwrap_err(),
        HelperArgsError::MissingSeparator
    );
}
