# ADR-0004：沙箱内核原语与 microVM 的 unsafe/FFI 边界

- 状态：已接受
- 日期：2026-12-28
- 决策者：OpenCreative 团队
- 取代：无

## 背景

`AGENTS.md` 第 4 节要求普通 crate `#![forbid(unsafe_code)]`，平台相关 `unsafe` 只能出现在经 ADR 批准的独立适配 crate 中。沙箱要覆盖「用户态 CLI 包装」之外的机制时，必然触及内核原语与厂商 FFI：

- Linux：Landlock（`landlock` crate）、seccomp-bpf（`seccompiler`）、namespace 细节；
- Windows：AppContainer、受限令牌、Job Object（`windows-sys` FFI）；
- microVM：Firecracker / Cloud Hypervisor 的 API、vsock 或 hypervisor FFI；
- 网络出口：需要在子进程边界注入代理与环境变量。

此前 `docs/research/20261228-sandbox-backends.md` 已落地五个 CLI 后端（bubblewrap、firejail、sandbox-exec、docker、podman），零 `unsafe`。用户明确要求「microVM 也需要放开 unsafe/FFI」，因此需要把例外边界写清楚，避免 `unsafe` 蔓延到 `oc-core`。

## 备选方案

| 方案 | 内容 | 代价 | 结论 |
|---|---|---|---|
| A | 继续只用 CLI 后端，不引入任何 `unsafe` | 无法覆盖 Landlock/seccomp/AppContainer，也无法做 microVM | 不采用 |
| B | 在 `oc-core` 内直接写 `unsafe` | 违反分层，审计面扩大到整个核心 | 不采用 |
| C（推荐） | 独立适配 crate 持有全部 `unsafe`/FFI，`oc-core` 只依赖端口 | 需要新 crate 与新测试矩阵 | **采用** |
| D | 只允许外部可执行文件，禁止 FFI | microVM/AppContainer 无法实现 | 不采用 |

## 决策

1. 新建独立适配 crate **`crates/oc-sandbox-native`**，是唯一允许出现 `unsafe` 与平台 FFI 的沙箱相关 crate；它**不得**依赖 `oc-core`，只暴露纯函数与最小类型，`oc-core` 通过 `SandboxBackend` 端口调用。
2. 允许范围（仅限该 crate，且每处必须注明平台与 `// SAFETY:` 证明）：
   - Linux：Landlock ruleset 构建与 `restrict_self`、seccomp-bpf 过滤器安装；
   - Windows：AppContainer profile、受限令牌、Job Object、ACL 授予/回收；
   - microVM：Firecracker/Cloud Hypervisor 的 API 客户端与 vsock/hypervisor FFI。
3. 仍然禁止：在 `oc-protocol`、`oc-agent`、`oc-plugin-api`、`oc-core`、`oc-cli` 与前端包中出现 `unsafe`。
4. microVM 后端必须先具备以下组件才允许合并（缺一不可，避免「半成品」）：
   - 客户机侧 agent（接受任务、返回 stdout/stderr/退出码、支持取消）；
   - 镜像/内核构建与校验（版本化、哈希固定、可离线复现）；
   - vsock 或等价通道 + 超时/断连处理；
   - 生命周期与资源回收（快照、孤儿 VM 清理）。
   在上述条件满足前，microVM 只停留在 ADR 与调研记录，不注册为可用后端。
5. 网络出口策略（默认拒绝 + 代理白名单）同样落在该 crate 或独立 `oc-sandbox-net`，通过环境变量注入子进程，密钥不进入命令行。

## 后果

- 收益：沙箱能力可以按平台逐步加深，`oc-core` 保持零 `unsafe`；用户可选择更强隔离。
- 成本：新增 crate 的构建矩阵（Linux/Windows/macOS）、CI 需要平台专项测试；依赖 `landlock`/`seccompiler`/`windows-sys` 需单独评审版本与许可证。
- 约束：`oc-sandbox-native` 的公开 API 必须最小化（仅构造策略与执行入口），禁止把内核类型泄漏进 `oc-core` 领域模型。

## 验证

1. `cargo xtask check` 全绿；`rg -n "unsafe" crates/oc-core crates/oc-agent crates/oc-protocol` 只允许出现在注释与测试说明中。
2. `oc-sandbox-native` 每个 `unsafe` 块必须有 `// SAFETY:` 与平台 `cfg` 门控，并有对应单元测试或平台集成测试。
3. 新增后端必须在 `tests/sandbox_backends.rs` 覆盖参数构造与 fail closed 路径。
4. Landlock/seccomp/AppContainer 后端必须在真实平台跑一次「读写越界被拒绝」的端到端用例，并在 `docs/research/` 记录结果。
