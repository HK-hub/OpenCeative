//! 沙箱后端参数构造与策略校验：纯逻辑测试，不依赖已安装的沙箱可执行文件。

use std::path::PathBuf;

use oc_core::harness::{
    BubblewrapBackend, ContainerBackend, ContainerRuntime, ExecutionEnvironment,
    ExecutionEnvironmentError, ExecutionMode, ExecutionRequest, FirejailBackend, GvisorBackend,
    KataBackend, LandlockBackend, SandboxBackend, SandboxExecBackend, SandboxFilesystem,
    SandboxNetwork, SandboxPolicy, SandboxedExecutionEnvironment, WindowsAppContainerBackend,
    WindowsJobBackend,
};

fn request(cwd: &str) -> ExecutionRequest {
    ExecutionRequest {
        program: "cargo".to_owned(),
        args: vec!["test".to_owned()],
        cwd: PathBuf::from(cwd),
        timeout_ms: Some(1_000),
        mode: ExecutionMode::Pipe,
        max_output_bytes: 8 * 1024 * 1024,
    }
}

fn policy(filesystem: SandboxFilesystem, network: SandboxNetwork) -> SandboxPolicy {
    SandboxPolicy {
        filesystem,
        network,
        extra_writable_paths: Vec::new(),
        container_image: None,
        container_runtime: None,
        helper_path: None,
        microvm_egress_allowlist: Vec::new(),
        microvm_egress_proxy: None,
        microvm_guest_agent_path: None,
    }
}

#[test]
fn bubblewrap_workspace_write_denies_network_and_binds_workspace() {
    let backend = BubblewrapBackend;
    let wrapped = backend
        .wrap(
            request("/workspace/demo"),
            &policy(SandboxFilesystem::WorkspaceWrite, SandboxNetwork::Deny),
        )
        .expect("构造 bwrap 参数");
    assert_eq!(wrapped.program, "bwrap");
    let joined = wrapped.args.join(" ");
    assert!(joined.contains("--ro-bind / /"), "实际：{joined}");
    assert!(joined.contains("--bind /workspace/demo /workspace/demo"));
    assert!(joined.contains("--unshare-net"));
    assert!(joined.contains("--unshare-pid"));
    assert!(joined.ends_with("-- cargo test"), "实际：{joined}");
    assert_eq!(wrapped.cwd, PathBuf::from("/workspace/demo"));
}

#[test]
fn bubblewrap_read_only_and_full_access_differ() {
    let backend = BubblewrapBackend;
    let read_only = backend
        .wrap(
            request("/workspace/demo"),
            &policy(SandboxFilesystem::ReadOnly, SandboxNetwork::Allow),
        )
        .expect("只读参数");
    let joined = read_only.args.join(" ");
    assert!(
        !joined.contains("--bind /workspace/demo"),
        "只读不应绑定工作区写"
    );
    assert!(!joined.contains("--unshare-net"), "allow 不应禁网");

    let full = backend
        .wrap(
            request("/workspace/demo"),
            &policy(SandboxFilesystem::FullAccess, SandboxNetwork::Allow),
        )
        .expect("全权参数");
    assert!(full.args.join(" ").contains("--bind / /"));
}

#[test]
fn bubblewrap_adds_extra_writable_binds() {
    let backend = BubblewrapBackend;
    let mut policy = policy(SandboxFilesystem::WorkspaceWrite, SandboxNetwork::Deny);
    let extra = std::env::temp_dir().join(format!("oc-sandbox-extra-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&extra).expect("创建附加可写目录");
    policy.extra_writable_paths = vec![extra.clone()];
    let wrapped = backend
        .wrap(request("/workspace/demo"), &policy)
        .expect("参数");
    let extra = extra.to_string_lossy();
    assert!(
        wrapped
            .args
            .join(" ")
            .contains(&format!("--bind {extra} {extra}")),
        "应绑定附加可写根"
    );
}

#[test]
fn sandbox_exec_builds_seatbelt_profile() {
    let backend = SandboxExecBackend;
    let wrapped = backend
        .wrap(
            request("/workspace/demo"),
            &policy(SandboxFilesystem::WorkspaceWrite, SandboxNetwork::Deny),
        )
        .expect("构造 seatbelt 参数");
    assert_eq!(wrapped.program, "sandbox-exec");
    assert_eq!(wrapped.args[0], "-p");
    let profile = &wrapped.args[1];
    assert!(profile.contains("(deny default)"));
    assert!(profile.contains("(deny network*)"));
    assert!(profile.contains("subpath \"/workspace/demo\""));
    assert_eq!(wrapped.args[2], "cargo");
}

#[test]
fn firejail_maps_filesystem_and_network_flags() {
    let backend = FirejailBackend;
    let wrapped = backend
        .wrap(
            request("/workspace/demo"),
            &policy(SandboxFilesystem::WorkspaceWrite, SandboxNetwork::Deny),
        )
        .expect("构造 firejail 参数");
    assert_eq!(wrapped.program, "firejail");
    let joined = wrapped.args.join(" ");
    assert!(joined.contains("--net=none"));
    assert!(joined.contains("--read-only=/"));
    assert!(joined.contains("--read-write=/workspace/demo"));
    assert!(joined.ends_with("-- cargo test"));
}

#[test]
fn container_backend_requires_image_and_builds_run_args() {
    let backend = ContainerBackend::new(ContainerRuntime::Docker);
    let error = backend
        .wrap(
            request("/workspace/demo"),
            &policy(SandboxFilesystem::WorkspaceWrite, SandboxNetwork::Deny),
        )
        .unwrap_err();
    assert!(matches!(error, ExecutionEnvironmentError::Unavailable(_)));

    let mut with_image = policy(SandboxFilesystem::WorkspaceWrite, SandboxNetwork::Deny);
    with_image.container_image = Some("debian:stable-slim".to_owned());
    let wrapped = backend
        .wrap(request("/workspace/demo"), &with_image)
        .expect("容器参数");
    assert_eq!(wrapped.program, "docker");
    let joined = wrapped.args.join(" ");
    assert!(joined.starts_with("run --rm -i -w /workspace/demo"));
    assert!(joined.contains("--network none"));
    assert!(joined.contains("-v /workspace/demo:/workspace/demo"));
    assert!(joined.contains("--entrypoint cargo"));
    assert!(
        joined.ends_with("debian:stable-slim test"),
        "实际：{joined}"
    );
}

#[test]
fn podman_uses_its_own_binary() {
    let backend = ContainerBackend::new(ContainerRuntime::Podman);
    let mut policy = policy(SandboxFilesystem::ReadOnly, SandboxNetwork::Allow);
    policy.container_image = Some("alpine:3".to_owned());
    let wrapped = backend
        .wrap(request("/workspace/demo"), &policy)
        .expect("podman 参数");
    assert_eq!(wrapped.program, "podman");
    let joined = wrapped.args.join(" ");
    assert!(joined.contains("--network bridge"));
    assert!(joined.contains("--read-only"));
    assert!(joined.contains("-v /workspace/demo:/workspace/demo:ro"));
}

#[test]
fn gvisor_container_uses_runsc_runtime_by_default() {
    let backend = GvisorBackend;
    let mut policy = policy(SandboxFilesystem::WorkspaceWrite, SandboxNetwork::Deny);
    policy.container_image = Some("gcr.io/distroless/static".to_owned());
    let wrapped = backend
        .wrap(request("/workspace/demo"), &policy)
        .expect("gvisor 参数");
    assert_eq!(wrapped.program, "docker");
    let joined = wrapped.args.join(" ");
    assert!(joined.contains("--runtime=runsc"), "实际：{joined}");

    policy.container_runtime = Some("runsc-custom".to_owned());
    let wrapped = backend
        .wrap(request("/workspace/demo"), &policy)
        .expect("自定义运行时");
    assert!(wrapped.args.join(" ").contains("--runtime=runsc-custom"));
}

#[test]
fn kata_container_uses_microvm_runtime_by_default() {
    let backend = KataBackend;
    let mut policy = policy(SandboxFilesystem::WorkspaceWrite, SandboxNetwork::Deny);
    policy.container_image = Some("docker.io/library/debian:stable-slim".to_owned());
    let wrapped = backend
        .wrap(request("/workspace/demo"), &policy)
        .expect("kata 参数");
    assert_eq!(wrapped.program, "docker");
    let joined = wrapped.args.join(" ");
    assert!(joined.contains("--runtime=kata-runtime"), "实际：{joined}");

    policy.container_runtime = Some("kata-qemu".to_owned());
    let wrapped = backend
        .wrap(request("/workspace/demo"), &policy)
        .expect("自定义 microVM runtime");
    assert!(wrapped.args.join(" ").contains("--runtime=kata-qemu"));
}

#[test]
fn kata_applies_egress_proxy_allowlist_and_guest_agent_asset() {
    let agent = std::env::temp_dir().join(format!("oc-guest-agent-{}", uuid::Uuid::new_v4()));
    std::fs::write(&agent, b"agent").expect("写入 guest agent 测试资产");
    let backend = KataBackend;
    let mut policy = policy(SandboxFilesystem::WorkspaceWrite, SandboxNetwork::Allow);
    policy.container_image = Some("docker.io/library/debian:stable-slim".to_owned());
    policy.microvm_egress_allowlist = vec!["api.openai.com".to_owned(), "127.0.0.1".to_owned()];
    policy.microvm_egress_proxy = Some("http://127.0.0.1:8080".to_owned());
    policy.microvm_guest_agent_path = Some(agent.clone());
    let wrapped = backend
        .wrap(request("/workspace/demo"), &policy)
        .expect("kata 出口策略参数");
    let joined = wrapped.args.join(" ");
    assert!(joined.contains("OC_MICROVM_EGRESS_ALLOW=api.openai.com,127.0.0.1"));
    assert!(joined.contains("HTTPS_PROXY=http://127.0.0.1:8080"));
    assert!(joined.contains("HTTP_PROXY=http://127.0.0.1:8080"));
    assert!(joined.contains("OC_GUEST_AGENT=/opt/opencreative/oc-guest-agent"));
    assert!(joined.contains(":ro"));

    policy.microvm_egress_allowlist = vec!["https://bad.example".to_owned()];
    assert!(policy.validate().is_err(), "白名单项不得包含协议前缀");
    policy.microvm_egress_allowlist = vec!["api.openai.com".to_owned()];
    policy.network = SandboxNetwork::Deny;
    assert!(policy.validate().is_err(), "白名单需要 network=allow");
    policy.network = SandboxNetwork::Allow;
    policy.microvm_guest_agent_path = Some(std::env::temp_dir().join("absent-guest-agent"));
    assert!(
        backend.wrap(request("/workspace/demo"), &policy).is_err(),
        "不存在的 guest agent 资产必须 fail closed"
    );
    let _ = std::fs::remove_file(agent);
}

#[test]
fn landlock_wraps_helper_and_grants_workspace_write() {
    let backend = LandlockBackend;
    let helper = std::env::temp_dir().join("oc-sandbox-helper");
    let mut policy = policy(SandboxFilesystem::WorkspaceWrite, SandboxNetwork::Deny);
    policy.helper_path = Some(helper.clone());
    let wrapped = backend
        .wrap(request("/workspace/demo"), &policy)
        .expect("landlock 参数");
    assert_eq!(wrapped.program, helper.to_string_lossy());
    assert_eq!(
        wrapped.args,
        vec![
            "linux".to_owned(),
            "--write".to_owned(),
            "/workspace/demo".to_owned(),
            "--network".to_owned(),
            "deny".to_owned(),
            "--".to_owned(),
            "cargo".to_owned(),
            "test".to_owned(),
        ]
    );
}

#[test]
fn landlock_read_only_grants_no_workspace_write() {
    let backend = LandlockBackend;
    let mut policy = policy(SandboxFilesystem::ReadOnly, SandboxNetwork::Deny);
    policy.helper_path = Some(std::env::temp_dir().join("oc-sandbox-helper"));
    let wrapped = backend
        .wrap(request("/workspace/demo"), &policy)
        .expect("只读参数");
    assert!(
        !wrapped.args.iter().any(|arg| arg == "--write"),
        "只读模式不应授予写权限：{:?}",
        wrapped.args
    );
    assert!(
        wrapped.args.join(" ").contains("--network deny"),
        "只读仍需阻断网络：{:?}",
        wrapped.args
    );
}

#[test]
fn landlock_without_helper_reports_actionable_error() {
    let backend = LandlockBackend;
    let mut policy = policy(SandboxFilesystem::WorkspaceWrite, SandboxNetwork::Deny);
    policy.helper_path = None;
    let error = backend
        .wrap(request("/workspace/demo"), &policy)
        .expect_err("缺少助手必须失败");
    let message = error.to_string();
    assert!(message.contains("oc-sandbox-helper"), "实际：{message}");
    assert!(
        message.contains("execution.sandbox.helper_path"),
        "实际：{message}"
    );
}

#[test]
fn windows_job_wraps_helper_without_granting_paths() {
    let backend = WindowsJobBackend;
    let mut policy = policy(SandboxFilesystem::WorkspaceWrite, SandboxNetwork::Deny);
    policy.helper_path = Some(std::env::temp_dir().join("oc-sandbox-helper"));
    let wrapped = backend
        .wrap(request("/workspace/demo"), &policy)
        .expect("windows-job 参数");
    assert_eq!(
        wrapped.args,
        vec![
            "windows-job".to_owned(),
            "--".to_owned(),
            "cargo".to_owned(),
            "test".to_owned(),
        ]
    );
    assert!(backend.capabilities().process_isolation);
    assert!(!backend.capabilities().filesystem_isolation);
}

#[test]
fn windows_appcontainer_grants_workspace_and_extras() {
    let backend = WindowsAppContainerBackend;
    let extra = std::env::temp_dir().join("oc-ac-extra");
    let mut policy = policy(SandboxFilesystem::WorkspaceWrite, SandboxNetwork::Deny);
    policy.helper_path = Some(std::env::temp_dir().join("oc-sandbox-helper"));
    policy.extra_writable_paths = vec![extra.clone()];
    let wrapped = backend
        .wrap(request("/workspace/demo"), &policy)
        .expect("appcontainer 参数");
    let joined = wrapped.args.join(" ");
    assert!(joined.starts_with("windows-appcontainer --allow /workspace/demo"));
    assert!(joined.contains(&format!("--allow {}", extra.display())));
    assert!(joined.ends_with("-- cargo test"));
    let caps = backend.capabilities();
    assert!(caps.process_isolation && caps.filesystem_isolation && caps.network_isolation);
}

#[test]
fn policy_rejects_relative_and_duplicate_writable_paths() {
    let mut relative = policy(SandboxFilesystem::WorkspaceWrite, SandboxNetwork::Deny);
    relative.extra_writable_paths = vec![PathBuf::from("relative/dir")];
    assert!(relative.validate().is_err());

    let mut duplicate = policy(SandboxFilesystem::WorkspaceWrite, SandboxNetwork::Deny);
    duplicate.extra_writable_paths = vec![PathBuf::from("/data"), PathBuf::from("/data")];
    assert!(duplicate.validate().is_err());
}

#[test]
fn sandboxed_environment_wraps_before_spawn() {
    let workspace = std::env::temp_dir().join(format!("oc-sandbox-ws-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&workspace).expect("创建工作区");
    let workspace = workspace.to_string_lossy().into_owned();
    let backend = std::sync::Arc::new(BubblewrapBackend);
    let environment = SandboxedExecutionEnvironment::new(
        backend,
        policy(SandboxFilesystem::WorkspaceWrite, SandboxNetwork::Deny),
    )
    .expect("构造沙箱环境");
    let prepared = environment
        .prepare(request(&workspace))
        .expect("准备沙箱请求");
    assert_eq!(prepared.request.program, "bwrap");
    assert!(prepared.request.args.join(" ").ends_with("-- cargo test"));
}

#[test]
fn unconfigured_sandbox_reports_unavailable() {
    let environment = SandboxedExecutionEnvironment::default();
    assert!(environment.check_available().is_err());
    assert!(!environment.capabilities().available);
}
