# 调研与决策：沙箱技术谱系与可插拔后端

- 日期：2026-12-28
- 关联设计：`docs/design/harness/07-策略审批与安全.md`、`docs/design/harness/14-配置中心与执行环境.md`、`docs/design/harness/12-重构路线图与验收门槛.md`（H4）
- 关联规则：`AGENTS.md` 第 9、10 节、`docs/rules/reference-research.md`
- 调研结论：
  1. 沙箱不是单一技术，而是「机制 × 平台 × 强度」的谱系；本项目用 `SandboxBackend` 端口 + 注册表 + 探测 + 配置选择来承载，不把任何一种机制写死。
  2. 默认 `execution.environment=native`（不沙箱），符合产品默认；用户切到 `sandboxed` 时按 `execution.sandbox.backend` 选择，`auto` 按平台优先级探测，全部不可用则 **fail closed** 并给出可用性诊断。
  3. v1 只落地**可安全实现的 CLI 包装后端**（不写 `unsafe`，工作区 `unsafe_code = "forbid"`）：Linux `bubblewrap`/`nsjail`/`firejail`，macOS `sandbox-exec`，跨平台 `docker`/`podman`。
  4. 需要 `unsafe` 或深度 FFI 的机制（Landlock/seccomp 直接调用、Windows AppContainer/Job Object、gVisor、microVM）不在 v1 自研，列为后续「引入成熟 crate/外部运行时」的升级路径。

## 1. 问题与约束

- 要解决的问题：把 OS 级隔离做成可插拔能力，让用户按项目/模式/profile 选择后端与档位，且能力不足时显式降级提示，不静默放行。
- 边界与不变量：
  - 默认真实环境（`native`），不改变现有行为与性能。
  - 沙箱属于「执行环境」而不是「策略」：规则 allow/ask/deny 与沙箱档位正交（沿用已确认的三件正交设计）。
  - `unsafe_code = "forbid"`：不允许自写 syscall 封装；只能复用成熟 crate 或调用外部可执行文件。
  - 沙箱不可用时 fail closed，绝不静默回退 native。
  - 所有开关与参数进配置中心，未来 CLI/GUI/SDK 统一读写。

## 2. 沙箱技术谱系（按机制分类）

| 机制 | 典型实现 | 隔离维度 | 强度 | 平台 | 接入成本 | 备注 |
|---|---|---|---|---|---|---|
| 命名空间 + bind mount | bubblewrap(`bwrap`)、nsjail | 进程/挂载/PID/网络 | 强 | Linux | 低（CLI） | Codex 用它做文件系统与命名空间隔离 |
| 强制访问控制（LSM） | Landlock、AppArmor、SELinux | 文件系统/网络（LSM 版本相关） | 中强 | Linux | 中（需 crate/FFI） | Grok Build 用 `nono` 封装 Landlock/Seatbelt |
| 系统调用过滤 | seccomp-bpf（含 seccompiler） | syscall 子集 | 强 | Linux | 高（需 unsafe/预编译 BPF） | Codex 的 linux-sandbox 安装 `PR_SET_NO_NEW_PRIVS` + seccomp |
| 能力降权 | capability drop、`no_new_privs` | 特权能力 | 中 | Linux | 中 | 常与 namespace/seccomp 组合 |
| 应用沙箱（SBPL） | macOS `sandbox-exec` / Seatbelt profiles | 文件/网络/进程 | 中强 | macOS | 低（CLI） | Codex、Grok Build、MiniMax 均内置 sbpl 模板 |
| 容器 | Docker、Podman、containerd | 进程/文件/网络/资源 | 强 | 跨平台 | 中（依赖守护进程/镜像） | OpenHands 用容器做运行时隔离 |
| 用户态内核 | gVisor(runsc) | 全部 syscall 面 | 很强 | Linux | 高（运行时依赖） | 兼容性/性能代价大 |
| microVM | Firecracker、Kata | 硬件虚拟化级 | 最强 | Linux | 很高 | 面向多租户服务端 |
| Windows 容器/沙箱 | Windows Sandbox、AppContainer、Job Object、受限令牌 | 进程/文件/网络/桌面 | 中强 | Windows | 高（FFI/服务） | Codex `windows-sandbox-rs`、DeepSeek `sandbox-windows-acl` |
| WASM | wasmtime、wasmi | 仅 WASM 指令集 | 强（能力受限） | 跨平台 | 中 | 只能跑 WASM，不能替代 shell 沙箱 |
| chroot/pivot_root | 手工 chroot | 文件系统视图 | 弱（root 可逃） | POSIX | 低 | 不作为安全边界 |

## 3. 本地参考 Agent 全量调研

快照日期：2026-12-28。

| 项目 | 提交号 | 相关性 | 证据路径 | 机制/设计 | 可借鉴与不适用项 |
|---|---|---|---|---|---|
| codex | `c38deaad7415` | 直接相关 | `codex-rs/linux-sandbox/{README.md,bwrap.rs,seccomp.rs,linux_run_main.rs}`；`codex-rs/sandboxing/src/{bwrap.rs,seatbelt.rs,linux_policy.rs,windows.rs,windows_mxc.rs,manager.rs,policy_transforms.rs,violation.rs}`；`sandboxing/src/seatbelt_*.sbpl` | Linux：bubblewrap + seccomp + `PR_SET_NO_NEW_PRIVS`；macOS：Seatbelt sbpl（base/network/preferences/platform defaults 分层）；Windows：`windows-sandbox-rs` + `windows-sandbox-service` + `mxc-sandbox`；`manager`/`policy_transforms` 做策略变换与统一入口；`violation` 检测越界 | **采用**「后端分层 + sbpl 模板分层 + 越界检测」；不采用其自带可执行文件分发方式（我们用系统 CLI） |
| grok-build | `2bdd1d6a6369` | 直接相关 | `crates/codegen/xai-grok-sandbox/{Cargo.toml,src/backend.rs,src/policy.rs,src/network_policy.rs,src/seatbelt.rs,src/seatbelt_profile.rs,src/grants.rs,src/detect.rs,src/violation.rs}`；`resources/{base.sbpl,platform_defaults.sbpl,preferences.sbpl}` | 通过 `nono` crate 使用内核原语（Landlock/Seatbelt）；独立 `deny` 与 `grant`（grants 文件带文件锁）；`detect` 做 per-command 后端探测；`child_net`/`network_policy` 管网络 | **采用** 探测与授权（grant）模型、deny 优先；不采用 `nono`（需评估其维护与 unsafe 面） |
| deepseek-harness | `e018ed8b99ec` | 直接相关 | `packages/sandbox/{sandbox,sandbox-local,sandbox-policy,sandbox-windows-acl}`；`sandbox-policy/src/index.ts` | 策略与执行分离：`sandbox-policy` 解析每次操作的策略（模式 + 附加可写根，要求绝对路径、去 NUL、去重并冻结），后端只负责执行；Windows 走 ACL + 受限令牌 | **采用**「策略解析与策略执行分离」「附加可写根校验」；Windows ACL 方案列为后续 |
| minimax-code | `83d6ef829e74` | 直接相关 | `third_party/sandbox-runtime/{README.md,vendor/{seccomp,srt-win,java-proxy-agent}}` | 打包上游 sandbox runtime（pin 版本 + 源 revision）：macOS/Linux 原生 helper + 网络代理 + Windows `srt-win`；每次调用净化 `baseEnv` | **采用**「版本 pin + 每次调用净化环境变量」「网络代理默认拒绝」；不引入其整套 TS 运行时 |
| openhands | `d013c64a6b05` | 相关 | 仓库以容器运行时与 workspace 为主 | 容器作为执行边界 | 借鉴容器后端；v1 用 docker/podman CLI 即可 |
| cline | `9989d14323e8` | 低相关 | 无独立 OS 沙箱 | IDE 权限审批 | 不适用 |
| openclaude | `02223d95c6c8` | 低相关 | 权限/只读命令校验 | 规则层 | 不适用（属策略层） |
| qwen-code | `b41dd7011df8` | 低相关 | 沙箱关键词多为测试/容器探针 | — | 不适用 |
| gemini-cli | `65067659da4d` | 低相关 | 无 OS 沙箱后端 | — | 不适用 |
| pi | `a6f957f279b5` | 不相关 | 明确推荐外部容器 | — | 已检查，无实现 |
| aider / crush / rig / claude-code | — | 不相关 | 无 OS 沙箱实现（或仅文档） | — | 已检查并排除 |

## 4. 外部框架与规范

| 来源 | 版本/提交 | 机制 | 对 OpenCreative 的适配性 |
|---|---|---|---|
| OWASP Top 10 for LLM（Excessive Agency） | 2025 版条目 | 过度代理需最小权限与人工确认 | 沙箱档位 + 规则 + 审批三件正交的直接依据 |
| Anthropic sandbox-runtime（`srt`）思路 | 见 MiniMax vendor pin `0.0.74-mcode.2` | 平台原生 helper + 网络代理 | 采用「默认拒绝网络、代理出口」的方向，v1 先做开关 |
| bubblewrap 官方文档 | 2025 访问 | user namespace + bind mount | v1 Linux 首选后端 |
| Linux Landlock 文档 | 2025 访问 | 无特权文件系统限制 | 后续通过成熟 crate 引入 |
| Apple Seatbelt 文档（sandbox-exec） | 已废弃但可用 | SBPL 策略 | v1 macOS 后端 |

> 本轮 crates.io / GitHub REST API 触发限流（`rate_limit.remaining=0`），因此 `landlock`/`seccompiler`/`nono` 等 crate 的 stars、下载量与最新版本**未能在本轮复核**，故不作为 v1 依赖；上表只记录机制判断，版本结论留待后续调研补齐。

## 5. 组件成熟度矩阵

| 候选 | 引入方式 | 隔离强度 | 依赖成本 | 许可证 | 结论 |
|---|---|---|---|---|---|
| bubblewrap(`bwrap`) | 系统 CLI | 强（namespace+bind） | 零 crate | GPL-2.0（**进程调用不传染**；分发需注意） | **v1 采用**（Linux 首选） |
| nsjail | 系统 CLI | 强 | 零 crate | Apache-2.0 | **v1 采用**（Linux 备选） |
| firejail | 系统 CLI | 中强 | 零 crate | GPL-2.0 | **v1 采用**（Linux 备选，setuid 需谨慎） |
| sandbox-exec | 系统 CLI（macOS 自带） | 中强 | 零 crate | Apple 系统组件 | **v1 采用**（macOS） |
| docker / podman | 系统 CLI | 强 | 零 crate（需守护进程/镜像） | Apache-2.0 | **v1 采用**（跨平台兜底） |
| Landlock（`landlock` crate） | crate | 中强 | 新 crate + 需 pre-exec | MIT/Apache | 后续（需复核版本） |
| seccomp（`seccompiler`） | crate | 强 | 需 unsafe/pre-exec | Apache-2.0 | 后续 |
| gVisor / Firecracker | 外部运行时 | 很强/极强 | 运维成本高 | Apache-2.0 | 不做（超出本地个人产品范围） |

## 6. 方案对比与推荐

| 方案 | 内容 | 代价 | 结论 |
|---|---|---|---|
| A（推荐） | `SandboxBackend` 端口 + 注册表 + 探测 + `auto` 选择；v1 实现 bwrap/nsjail/firejail/sandbox-exec/docker/podman 六个 CLI 后端；默认 native | 端口与配置面变大；CLI 后端依赖用户环境 | **采用** |
| B | 只用容器（docker/podman）统一跨平台 | 依赖守护进程与镜像；本地单用户偏重 | 不采用（作为兜底保留） |
| C | 直接上 Landlock/seccomp FFI | 需要 unsafe 与平台适配，风险高 | 不采用（v1） |
| D | 只做规则与审批，不做 OS 沙箱 | 无法满足「真实隔离」诉求 | 不采用 |

**用户确认记录**：用户已明确「调研有哪些沙箱技术，尽可能支持，使用接口/策略方式支持自定义配置，默认原生环境不沙箱」，即方案 A 的授权；本轮选项询问工具在 Default 模式不可用，故按该明确指令实施，并在本节留痕。

## 7. 落地清单与验收

1. 端口：`SandboxBackend`（`id`/`capabilities`/`wrap`）+ `SandboxProbe`（可用性探测）+ `SandboxRegistry`（`auto` 平台优先级 + 显式选择）。
2. 后端：`bubblewrap`、`nsjail`、`firejail`、`sandbox-exec`、`docker`、`podman`，全部通过重写 `ExecutionRequest` 的 program/args 实现，不写 `unsafe`。
3. 策略：`SandboxPolicy`（文件系统档位、网络 deny/allow、附加可写路径、容器镜像）由配置解析，附加可写路径必须绝对、去重、去 NUL。
4. 配置：`execution.sandbox.backend`（enum + `auto`）、`execution.sandbox.network`、`execution.sandbox.docker_image`、`execution.sandbox.extra_writable_paths`。
5. 生效：`execution.environment=sandboxed` 时解析后端；无可用后端 → fail closed 并列出探测结果；`native` 保持零变化。
6. 测试：各后端参数构造（纯函数）、`auto` 优先级与显式选择、无后端时 fail closed、配置种子与校验、`sandboxed` 下 `run_command` 走包装后的 argv。

## 8. 第二批（2026-12-28）：Landlock、gVisor 与 microVM 边界

用户明确要求「microVM 也需要放开 unsafe/FFI」，据此产出 ADR-0004（唯一例外 crate `crates/oc-sandbox-native`），并落地两项不需要 `unsafe` 的后端：

| 后端 | 机制 | 实现方式 | 能力声明 | 结论 |
|---|---|---|---|---|
| `landlock` | Linux Landlock + seccomp | `oc-sandbox-helper linux` 助手：先 Landlock `restrict_self`（`/` 只读+执行、工作区/附加根可写），再安装 seccomp 过滤器（高危 syscall 恒拒绝；`--network deny` 时拒绝 socket/connect/bind 等网络 syscall，命中返回 `EPERM`），最后 `exec` 目标命令（零 `unsafe`、零 `pre_exec`） | 文件系统隔离=是；网络隔离=是（seccomp 阻断网络 syscall） | **已实现** |
| `gvisor` | gVisor 用户态内核 | `docker run --runtime=runsc`，复用容器后端参数构造 | 进程/文件/网络=是 | **已实现**（依赖宿主安装并注册 runsc） |
| microVM（Firecracker/Cloud Hypervisor） | 硬件虚拟化 | 需要客户机 agent + vsock + 镜像构建 | — | **不注册后端**：ADR-0004 规定四项前置条件齐备前不得合并，避免半成品 |

网络检索补充（2026-12-28，crates.io 已恢复）：

| 组件 | 版本 | 下载量 | 仓库 | 用途 |
|---|---|---|---|---|
| `landlock` | 0.4.8 | 27,246,584 | `landlock-lsm/rust-landlock` | 本批引入（仅 Linux） |
| `seccompiler` | 0.5.0 | 44,002,299 | `rust-vmm/seccompiler` | 后续 seccomp 后端候选 |
| `rustix` | 1.1.7 | 1,673,551,672 | `bytecodealliance/rustix` | 后续 syscall 封装候选 |

Landlock 的取舍：只授予「全盘可读 + 工作区/附加根可写」；网络限制由 seccomp 承担，因此 `network_isolation` 声明为真。seccomp 只阻断明确的网络与高危 syscall（`ptrace`/`mount`/`bpf`/`kexec`/模块加载等），未命中一律放行，避免正常构建因未知 syscall 崩溃。助手缺失时错误信息必须同时给出期望路径与 `execution.sandbox.helper_path` 配置项。

seccomp 的边界（诚实声明）：这是 syscall 黑名单，不是完整的 gVisor 级系统调用面隔离；`allow` 档位只保留高危 syscall 拦截，不做网络限制。

## 9. 第三批（2026-12-28）：Windows AppContainer 与 Job Object

依据 ADR-0004，Windows FFI 全部收敛在 `crates/oc-sandbox-native`（crate 级 `deny(unsafe_code)`，仅 `windows` 模块 `#[allow(unsafe_code)]`，每处 `unsafe` 带 `// SAFETY:`）：

| 后端 | 机制 | 能力声明 | 验证 |
|---|---|---|---|
| `windows_job` | `CreateJobObjectW` + `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` + 助手自身入 Job，子进程自动继承 | 进程隔离=是；文件系统/网络=否（不冒充安全边界） | 端到端：`windows-job -- cmd /c echo` 输出与退出码正确 |
| `windows_appcontainer` | `CreateAppContainerProfile`（已存在时 `DeriveAppContainerSidFromAppContainerName`）+ `icacls` 授予工作区 ACL + `PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES` + `CreateProcessW` | 进程/文件/网络=是（默认不授予任何 capability） | 端到端：容器内可运行 `cmd`；**越界目录写入被拒绝**；授权目录写入成功 |

实现要点（踩坑记录，供后续维护）：
1. `DeriveAppContainerSidFromAppContainerName` 只按名字**计算** SID，不会创建配置文件目录；缺目录时 `CreateProcessW` 返回 `ERROR_FILE_NOT_FOUND(2)`。因此必须先 `CreateAppContainerProfile`，仅在其返回 `0x800700B7`（已存在）时才派生。
2. `CreateAppContainerProfile` 的 `pszDescription` 不能为 NULL，否则返回 `E_INVALIDARG(0x80070057)`。
3. AppContainer SID 必须保持 API 返回的原始指针（`ProfileSid` 守卫持有并在 Drop 时 `FreeSid`），不要复制字节后释放原 SID。
4. Job 句柄必须在整个子进程运行期间保持打开：助手提前 drop 会触发 kill-on-close 把助手自身也结束（实测表现为“静默无输出、退出码 0”）。
5. 后端 `auto` 顺序（Windows）：`windows_appcontainer` → `windows_job` → `docker` → `podman`；显式选择不可用后端仍然 fail closed。
