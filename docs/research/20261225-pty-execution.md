# 调研与决策：交互式 PTY 执行

- 日期：2026-12-25
- 关联方案：`docs/design/harness/05-工具与执行系统.md`、`docs/design/harness/14-配置中心与执行环境.md`、`docs/requirements/03-code模式需求.md`（REQ-CODE-006）
- 关联规则：`AGENTS.md` 第 9/10 节、`docs/rules/reference-research.md`
- 决策：复用架构选型已确定的 `portable-pty 0.9.0`（MIT，wezterm 跨平台 PTY 抽象），在 `ExecutionEnvironment` 上新增 `ExecutionMode::{Pipe, Pty(TerminalSize)}`；`NativeExecutionEnvironment` 支持真实本机 PTY，`ExecutionHandle` 暴露 `write_stdin` / `resize` / `wait` / `terminate`；`run_command` 支持 `mode=pty`、初始 `stdin` 与终端尺寸；Unix 通过进程组终止，Windows ConPTY 使用 `portable-pty` 生命周期管理并补无头终端查询应答。禁止自写 Unix openpty/Windows ConPTY 绑定。
- 补充决策（终端 shell 可配置）：新增 `tools.command_shell`（`default | bash | cmd | powershell7 | powershell`）与 `tools.command_shell_path`（可选绝对路径/可执行文件名覆盖）配置；Windows 默认按 PowerShell 7 → Windows PowerShell → cmd 解析，macOS/Linux 默认使用 `$SHELL`（回退 zsh/bash/sh）。解析逻辑以 `ShellResolver` 端口抽象，工具层只通过端口获取 `ResolvedShell`；`run_command` 新增互斥的 `command` 参数，经配置 shell 执行命令字符串，`program` 仍保持直接 argv 执行。
- 后续加固（2026-12-25 复核）：外部 `portable-pty 0.9.0` 使用项目普遍遇到阻塞写挂死、终端查询无人应答、ConPTY 关闭阻塞、macOS 并发 `openpty`、`take_writer` 析构注入 EOF、进程树清理与终端环境泄漏。本项目已完成低风险加固：`vt100 0.18.1` 回调查询应答、命名 OS 线程隔离阻塞 IO、非阻塞输入队列与应答、创建串行化、环境变量净化、Windows 关闭线程；Windows Job Object 与 Unix fd 级 writer 适配留作后续 ADR。

## 1. 问题与约束

1. `run_command` 目前只支持无 stdin 的 pipe 执行，无法运行需要 TTY 的命令（交互式提示、进度条、TTY 检测工具），也无法输入、缩放和终止。
2. REQ-CODE-006 / alpha 验收要求：非交互命令、超时、输出截断、PTY 输入/缩放/终止与关键输出摘要。
3. PTY 必须放在 `ExecutionEnvironment` 内，由 `Native` / 未来 `Sandboxed` 实现各自决定隔离方式；`Sandboxed` 不可用仍 fail closed。
4. 必须处理跨平台差异：Unix `openpty` + session/process group，Windows ConPTY；禁止自写平台 FFI/PTY 驱动。
5. PTY 输出为单流（stdout/stderr 合并），必须做有界捕获、退出后短排空、取消/超时杀进程树，避免泄漏后台进程或线程。
6. 工具仍走统一 `ToolExecutor`：Schema → 策略 → 审批 → 执行环境 → 截断/Spill → 事件/遥测。

## 2. 全量参考项目调研

调研快照（2026-12-25）：

| 项目 | 提交 |
|---|---|
| aider | `5dc9490` |
| claude-code | `ff48a07` |
| cline | `9989d14` |
| codex | `c38deaa` |
| crush | `815e019` |
| deepseek-harness | `e018ed8b` |
| gemini-cli | `6506765` |
| goose | `bdaead1` |
| openclaude | `02223d9` |
| opencode | `b12e47f1` |
| openhands | `d013c64` |
| pi | `a6f957f` |
| qwen-code | `b41dd701` |
| rig | `96958b7` |

### 2.1 源码级对比

| 项目 | 证据路径 | PTY 设计与实现 | 关键不变量/测试 | 借鉴与不采用 |
|---|---|---|---|---|
| **codex** | `codex-rs/Cargo.toml:476`（`portable-pty = "0.9.0"`）；`codex-rs/utils/pty/src/{process,pty,pipe}.rs`；`tests/` | `utils/pty` 统一 `ProcessHandle` 驱动 PTY 与 pipe：writer channel、stdout/stderr/合并流、resize、kill/request_terminate、exit code；PTY 使用 `portable-pty`，Unix 进程组、Windows JobObject/ConPTY；输出有 `DEFAULT_OUTPUT_BYTES_CAP = 1 MiB` | 覆盖 ConPTY 输入、Ctrl-C 前台子进程、终止后后代清理、正常退出保留后代、管道/PTY 分支；取消可杀进程树 | **采用** `portable-pty`、统一 handle 能力、输出上限、退出/取消清理；不复刻其全部 JobObject/自定义 ConPTY 适配复杂度（`portable-pty` 已提供跨平台基础） |
| **pi** | `packages/env/daemon/src/pty/{mod,unix,windows,conpty}.rs`；`packages/env/daemon/src/pty/mod.rs` | 自建 PTY daemon：Unix `openpty` + `setsid`；Windows 自带 `conpty.dll`/OpenConsole；`ptyWrite`/`ptyResize`/`ptyForeground` 按终端 id 操作；尺寸 `1..=4096`；退出后 `EXIT_GRACE=100ms` 排空输出 | 校验 cols/rows 范围；输入队列不阻塞其它请求；子进程退出后清理进程组；保留终端附属状态 | 采用尺寸边界、`TERM=xterm-256color` 默认、退出排空 grace、输入/缩放/终止操作语义；不自建 PTY 与 conpty 二进制 |
| **crush** | `go.mod`（`charmbracelet/x/xpty`、`creack/pty`、`conpty`）；`internal/terminal/*.go`；`internal/agent/tools/{host,terminal,terminal_test}.go` | `terminal.Service` 管理交互会话，`Op` 支持 start/write/resize/read/cancel；命令可经 host 路由到客户端 TUI 的终端；`InteractiveSession` 负责 kill/close/done | 测试涵盖不可用降级、客户端断开、路由 affinity、kill 仅影响指定会话、屏幕文本等待 | 采用“PTY 执行与 UI 展示分离、显式不可用错误、会话级清理”；暂不实现客户端路由与持久终端 dock（TUI 阶段再做） |
| **opencode** | `packages/cli/vite.node.config.ts`（node-pty 资源）；`packages/client/test/solid-pty*.test.ts`（持久 PTY 协议：input/resize/cursor/takeover） | Node `node-pty` 提供本地 PTY，客户端通过持久 PTY 协议发送输入帧（含 cols/rows）并支持接管/游标 | 帧编码测试覆盖空输入、300x24、80x513 等尺寸；服务不可用返回 Unavailable | 采用输入/缩放帧的能力语义与尺寸校验；不引入 Node 运行时，不用自写持久化协议 |
| **deepseek-harness** | `packages/ssh/subprocess-ssh/src/*.ts`（`terminal.write`/`resize`/`signal`/`foreground`/`done`）；`packages/terminal/README.md`、`terminal-bash/src/session.ts` | 将 PTY 抽象为 `SubprocessTerminalHandle`：独立 output，`write`/`resize`/`signal`/`terminate`，支持 `terminalType`、rows/cols、取消时 terminate 并等待确认、输出有界收集与 spill | SSH 测试覆盖 write/resize/signal/foreground、abort 终止终端、provider dispose 清理、输出收集边界；仅 `terminalType: dumb` 与 xterm 行为 | 采用 write/resize/terminate/cancel/输出边界的契约与错误语义；不实现 SSH/远端终端（后续环境适配器扩展） |
| **rig** | `crates/rig-hold/src/pty.rs`、`crates/rig-hold/tests/{integration,pressure}.rs` | Rust 自建 Unix PTY（`rustix`）：打开 `/dev/ptmx`、`setsid` + controlling tty、非阻塞 master；`kill_all` 终止进程组/会话作业；测试 ECHO、压力下断开客户端清理 | 集成测试验证 `ECHO:hello-pty`、拒绝坏输入、断开客户端仍清理 PTY、压力场景不泄漏 | 采用 Unix 进程组/会话终止与 ECHO 测试思路；不复制其自建 PTY 实现，核心用 `portable-pty` |
| **gemini-cli** | `packages/test-utils/package.json`（`@lydell/node-pty`）；`packages/test-utils/src/test-rig.ts` | 主要将 node-pty 用于 TUI/集成测试 rig，核心 web/shell 工具不暴露交互式 PTY handle | 测试 rig 处理 PTY/TUI 交互与 Windows spawn 环境 | 仅作为“PTY 测试应覆盖真实终端”的依据；不引入 Node 依赖 |
| **qwen-code** | `package.json`（`@lydell/node-pty`、平台原生包）、`scripts/build-standalone-release.js` | 将 node-pty 作为原生依赖随 standalone 分发，核心未见独立 PTY 工具抽象 | 构建脚本校验 native 包版本与平台打包 | 不采用 node-pty；确认跨平台 PTY 需要原生绑定/正确打包，Rust 侧由 `portable-pty` 承担 |
| **cline** | `apps/examples/desktop-app/webview/lib/terminal-sessions.ts`；`bun.lock`（`node-pty`） | 桌面终端前端用 node-pty 创建/销毁 tab，xterm `onData` → `pty.write`、`onResize` → `pty.resize`，Windows ConPTY 选项 | 终端 tab 生命周期与 ConPTY backend 配置 | 采用“终端 UI 只调用 write/resize/terminate，核心不依赖 UI”的分层；不采用前端直接持有 PTY |
| **goose** | `crates/goose-cli/tests/support/elicitation_signals.rs` | CLI 测试用 PTY master 驱动 Ctrl-C/信号与行输入，核心工具未暴露 PTY 抽象 | 覆盖 PTY 关闭不误杀、Ctrl-C 信号、分段输入 | 作为取消/信号与测试矩阵参考；不直接复用 |
| **aider** | `HISTORY.md:847`、fixtures 中 Python `pty` 使用 | `/run` 在可用 pty 时支持交互命令；实现以 Python `pty` 为主，无 Rust/独立端口设计 | 仅行为记录，无源码级组件接口 | 仅采用“可用时交互、不可用降级”的产品语义 |
| **openhands** | 源码未发现本地 PTY 抽象；以 bash/进程与浏览器能力为主 | 无本地交互终端 provider | 无对应测试 | 排除，不适用于本轮 |
| **claude-code** | `CHANGELOG.md`（`claude --bg-pty-host` 孤儿进程清理） | 参考快照无公开 PTY 源码；仅记录后台 PTY host 在 daemon 退出后孤儿进程问题 | 文档说明必须处理孤儿/清理 | 作为 RAII/Drop 清理与避免孤儿进程的风险依据，不作为源码证据 |
| **openclaude** | `src/tools/BashTool/bashSecurity.ts`（列出 `zpty` 等高危命令） | 未见独立 PTY 执行组件；安全规则将 `zpty` 伪终端命令视为高风险 | 安全分类覆盖 pseudo-terminal 命令 | 不借鉴其执行器；确认 PTY 能力必须受策略/审批约束 |

### 2.2 模式总结

1. **统一进程句柄**：成熟实现都把 PTY 与 pipe 放在同一执行抽象下（Codex `ProcessHandle`、DeepSeek `SubprocessHandle`），差异由后端实现，不让工具感知平台细节。
2. **操作面一致**：至少需要 `write`、`resize`、`wait`、`terminate`；取消/超时必须终止进程并清理读者/等待任务。
3. **跨平台复用成熟库**：Codex 直接使用 `portable-pty 0.9.0`；Pi/rig 自建实现成本高（平台 FFI、ConPTY 二进制/资源、进程组）；本项目采用 `portable-pty`。
4. **输出必须有界**：Codex 默认 1 MiB cap；DeepSeek 使用 collector/spill；PTY 单流更容易被进度条/日志淹没，必须在执行句柄层做有界捕获，再交给工具结果治理。
5. **退出排空**：Pi 使用 100ms 退出 grace；DeepSeek 等待输出结束。PTY 子进程退出后需要短暂排空输出，但不能无限等待仍持 slave 的后代。
6. **进程树清理**：Unix 子进程是 session leader，终止应 `killpg`；Windows ConPTY 保留 slave 生命周期并用 `portable-pty` child killer。

### 2.3 组件/SDK 对比

| 能力 | 候选 | 版本/许可证/维护 | 结论 |
|---|---|---|---|
| 跨平台 PTY | `portable-pty` | `0.9.0`，MIT，wezterm 项目维护，Codex 已采用；覆盖 Unix openpty 与 Windows ConPTY | **采用**；隔离平台差异，避免自写 FFI。 |
| Unix 进程组信号 | `nix` | `0.32.0`（已在依赖图），MIT；安全封装 `killpg` | **采用**仅 Unix target；用于终止 PTY 进程组。 |
| PTY 阻塞 IO 桥接 | 命名 OS 线程 + `tokio::sync` 通道 | 参考 OpenCode/agent-link/gPTY/pilotty；线程 detach，不用 Tokio 阻塞池 | **采用**；避免 writer/reader 卡死后拖住 Runtime 关闭或阻塞池 |
| 无头终端查询应答 | `vt100` | `0.18.1`，MIT，Agent 终端/测试项目广泛使用（agent-link/termwright/pilotty） | **采用**；回调处理 DA1/DSR/CPR/DECRQM/Kitty/OSC，替代手写序列解析 |
| 自建 PTY（Pi/rig） | `rustix` + 平台 FFI/ConPTY 资源 | 实现成本与跨平台回归高 | 不采用；由 `portable-pty` 承担。 |
| Node PTY | `node-pty` / `@lydell/node-pty` | 需 Node 运行时与原生预编译包 | 不采用；Core 为单一 Rust 二进制。 |

### 2.4 终端 shell 配置专项调研（14 项目全量）

> 需求：终端工具 shell 路径可配置；Windows 支持 `bash`、`cmd`、`powershell7`、`powershell`；macOS/Linux 默认使用系统 shell。以下为 2026-12-25 快照的源码/文档证据与取舍。

| 项目 | 证据路径 | 发现的设计/算法/依赖 | 错误处理与测试 | 借鉴与不采纳 |
|---|---|---|---|---|
| **aider** | `aider/run_cmd.py:47-67,107-120` | 读取 `SHELL`，缺省 `/bin/sh`；Windows 根据父进程名 `powershell.exe`/`cmd.exe` 调整命令；交互执行用 `pexpect.spawn(shell, ["-i", "-c", command])` | 无独立 shell 配置测试；命令执行异常直接返回给用户 | 借鉴 Unix `$SHELL` 回退与登录/交互参数；不采用父进程嗅探和 Python pexpect |
| **claude-code** | `CHANGELOG.md:3073,5887,10297,11114`；`mods/telemetry/hooks/register.ts:99-101`；`mods/telemetry/hooks/context/shell-of/shell-of.ts:9-19` | 快照未公开完整 shell 调度源码；记录显示 Windows 优先标准安装位置、System32 `powershell.exe` 优先于 PATH 旧项、Git Bash/PowerShell 工具选择；遥测读取 `COMSPEC`/`SHELL` 归一化 | CHANGELOG 覆盖 PowerShell 缺失、PATH 优先级、Git Bash 缺失等回归 | 借鉴 Windows 标准安装位置优先与 `COMSPEC` 语义；不作为可复制实现（无源码级 shell resolver） |
| **cline** | `apps/vscode/src/utils/shell.ts`（`SHELL_PATHS`、`resolveShellPath`、`getWindowsPwshInstallPaths`、`getWindowsDefaultShell`）；`apps/vscode/src/test/shell.test.ts` | 显式常量列 Windows PowerShell 7/5.1/cmd/WSL/Git Bash 与 Unix 默认路径；终端 profile 路径支持 `${env:NAME}` 展开、绝对路径/ PATH + `PATHEXT` 检查；Windows 默认无配置时 `pwsh` → Windows PowerShell；macOS 优先 `$SHELL` 再 userInfo | 单测覆盖 profile 解析、pwsh 安装探测、默认 shell 选择 | **重点借鉴**：Windows 候选顺序、PATH/绝对路径解析、默认不降级到 cmd；不采用 VS Code 配置读取与 WSL 特例 |
| **codex** | `codex-rs/shell-command/src/shell_detect.rs`；`codex-rs/core/src/shell.rs`；`codex-rs/core/src/shell_tests.rs` | `ShellType {Zsh,Bash,PowerShell,Sh,Cmd}`；`detect_shell_type` 按文件名/扩展名判断；`default_user_shell` 读取 Unix passwd shell、Windows `CODEX_POWERSHELL_PATH` 并用 `is_windows_image` 验证 PE；`which` + 固定回退路径；`derive_exec_args` 生成 `-lc`/`-NoProfile -Command`/`/c`；依赖 `which`、`serde`、`libc` | 单测覆盖路径识别、Windows 安装/卸载、Store/脚本路径过滤、沙箱兼容回退；错误返回 `Option`/bail | **重点借鉴**：`ShellType` + 路径检测 + 参数风格 + 显式回退；不采用环境变量覆盖与 Store 路径（桌面选择由数据库配置承担） |
| **crush** | `internal/shell/shell.go:31-37,67-140`；`internal/shell/exec_{unix,windows}.go`；`internal/terminal/terminal.go` | `ShellTypePOSIX/Cmd/PowerShell`；POSIX 路径用 `mvdan.cc/sh/v3` 解释器模拟；Windows 无进程组，依赖 `WaitDelay` 避免后代持管道阻塞；终端服务使用 `charmbracelet/x/xpty` | `internal/shell/*_test.go` 覆盖超时、取消、Windows 进程清理；未发现用户可配 shell 路径 | 借鉴三类 shell 划分、Windows 取消/等待边界；不采用 mvdan 自解释 POSIX 语义（本项目执行真实 shell） |
| **deepseek-harness** | `packages/shell/pwsh-local/src/resolve.ts`（`candidatePwshPaths`、`resolvePwshPath`）；`packages/shell/pwsh-local/tests/executor.spec.ts`；`packages/shell/shell-env` | `configured pwshPath` 直接信任并优先；Windows 候选顺序 Program Files PowerShell 7 → PATH 中 `pwsh.exe`（去引号）→ `SystemRoot\...\powershell.exe`；Linux/macOS 返回 `pwsh` 由 PATH 解析；LStat 支持 Store 执行别名 | 配置校验、executor 集成测试、持久 pwsh 会话测试 | **重点借鉴**：显式路径优先、候选顺序、Store alias 兼容；不采用其隐式降级到旧 PowerShell（本项目显式 `powershell7` 缺失时报错） |
| **gemini-cli** | `packages/core/src/utils/shell-utils.ts:955-1015`（`getShellConfiguration`、`resolveExecutable`）；`packages/core/src/utils/shell-utils.test.ts` | Windows 若 `ComSpec` 指向 powershell/pwsh 则复用，否则 PATH 找 `pwsh.exe`，再回退 `powershell.exe`；固定参数 `-NoProfile -NonInteractive -Command`；Unix 固定 `bash -c`；`resolveExecutable` 处理 PATHEXT | 单测覆盖 shell 配置、命令解析与安全策略；注释说明 PowerShell 5.1 参数引号缺陷 | **重点借鉴**：PowerShell 参数前缀与 pwsh 优先；不采用 `ComSpec` 推断（显式配置更可诊断） |
| **goose** | `crates/goose-mcp/src/subprocess.rs:37-113`（`resolve_login_shell_path`、`user_login_path`）；`crates/goose-cli/src/commands/term.rs`；`crates/oi-kit-agent/src/extension.rs:139` | Unix 读取 `SHELL`，回退 `/bin/bash`/`sh`，以 `-l -i -c "echo $PATH"` 恢复桌面启动缺失的 PATH；进程用 `process-wrap` session；Windows shell 预留 `ComSpec` | 子进程 PATH 解析与命令执行测试；term 集成支持 bash/zsh/fish/nu/powershell | 借鉴 Unix 登录 shell 加载用户配置与 PATH；不采用为 PATH 单独跑交互 shell 的额外进程 |
| **openclaude** | `src/utils/Shell.ts:71-140`（`OPENCLAUDE_SHELL`、`findSuitableShell`）；`src/utils/shell/resolveDefaultShell.ts`（`settings.defaultShell`）；`src/utils/shell/powershellDetection.ts`（`findPowerShell`、`getPowerShellEdition`） | 环境变量显式覆盖优先并校验可执行；否则 `$SHELL` 偏好 bash/zsh，再 PATH 探测；输入框 `!` 默认 shell 由 settings `bash|powershell` 决定；`pwsh` 优先 `powershell`；识别 core/desktop edition | 有 shell 配置/命令测试；Linux snap 启动器走 `/opt` 直连规避挂起 | **重点借鉴**：显式覆盖优先、`settings` 枚举化、pwsh→powershell 探测与 edition 区分；不采用环境变量作为主配置入口（数据库配置中心为准） |
| **opencode** | `packages/core/src/shell/select.ts`（`META`、`resolve`、`args`、`win`/`unix`）；`packages/core/src/pty.ts:107,181-182`；`packages/core/test/tool-shell.test.ts` | `META` 按 shell 名记录 login/ps/deny 特性；`resolve` 优先配置 shell，其次 `SHELL`（Windows `COMSPEC`）；Windows 候选 `pwsh`→`powershell`→gitbash→`COMSPEC`；`args` 生成 cmd `/c`、PowerShell `-NoLogo -NoProfile -NonInteractive -Command`、POSIX `-c`；Unix `/etc/shells` 枚举 | 测试覆盖 shell 工具、目标环境、参数/登录行为 | **重点借鉴**：配置优先、按 shell 风格生成参数、Windows 候选顺序；不采用 fish/nu 拒绝列表与 Node 实现 |
| **openhands** | `src/hooks/use-bash-command-runner.ts`；`src/utils/acp-command.ts`；`__tests__/utils/workspace-file-discovery.test.ts` | 快照主要是前端/ACP 客户端；bash 通过 `BashClient` 委托后端执行；ACP 命令解析保持 argv 字面量而非拼接 shell；测试构造 `shell: "cmd.exe"` 上下文 | 前端测试覆盖 argv 解析与工作区发现；未发现本地 shell 路径 resolver 组件 | 排除 shell 解析借鉴；借鉴“shell 解析留在服务端、客户端不自行探测”的边界 |
| **pi** | `packages/env/src/terminal.ts:15-24`；`packages/env/daemon/src/pty/windows.rs:110-160`（`default_shell`、`openssh_default_shell`）；`packages/env/test/terminal.test.ts` | 文档约定 Unix `SHELL` 登录 shell；Windows 顺序 OpenSSH `DefaultShell` → PATH 中 `pwsh.exe` → `powershell.exe` → `ComSpec` → 系统 cmd；只搜索 PATH、不搜索工作区；注册表读取 OpenSSH shell；测试覆盖 PowerShell 输入 | 测试覆盖终端输入与 PowerShell；注释强调 cwd 可能含恶意程序故不搜索 cwd | **重点借鉴**：Windows 默认顺序、只用 PATH/固定位置不搜 cwd、`$SHELL` 登录 shell；不采用注册表 OpenSSH 读取（首期保持四种显式选项） |
| **qwen-code** | `packages/core/src/utils/shell-utils.ts:182-230`（`getShellConfiguration`）；`packages/core/src/utils/shell-utils.test.ts` | Windows 先判断 `MSYSTEM`/`TERM` 进入 Git Bash；其余按 `ComSpec` 是否 powershell/pwsh 决定参数（`-NoProfile -Command`）否则 cmd（`/d /s /c`）；Unix 固定 `bash -c` | 单测覆盖 shell 配置、Git Bash 环境、命令安全解析 | 借鉴 cmd `/d /s /c` 与 PowerShell 参数；不采用环境嗅探作为主选择（由显式配置 + default 算法替代） |
| **rig** | `crates/rig-tools/src/shell.rs:24-60,127-175,194-235` | `Shell` 工具固定 `sh -c`；通过 `Launcher`/`Workspace` 抽象执行位置与包装（本地/远程/沙箱）；`run_program` 提供直接 argv 执行；无跨平台 shell 探测 | 工具层输出截断/溢出/取消测试；launcher 抽象测试 | 借鉴 `command` 与直接 `program` 分离、执行位置由 port 决定；不采用固定 `sh -c` 与缺失 Windows 支持 |

**横向对比结论**：

1. 成熟项目普遍将“shell 类型/风格”与“可执行文件发现”分离（Codex `ShellType`、OpenCode `META`、Crush `ShellType`），并由配置或环境显式覆盖；不同 Windows 项目的默认顺序集中在 PowerShell 7 → Windows PowerShell → cmd，Unix 集中在 `$SHELL` → zsh/bash/sh。
2. PATH 探测均优先使用成熟实现（Codex/DeepSeek 使用 `which` 或等价查找），同时检查固定安装位置；Windows Store 执行别名需基于 symlink/lstat 或直接路径探测，不能只看普通文件 metadata。
3. Shell 参数必须按风格构造：POSIX `-c`（Unix 默认登录 shell 加 `-l`），cmd `/D /S /C`，PowerShell `-NoLogo -NoProfile -NonInteractive -Command`；不能把命令字符串交给 `sh -c` 固定实现。
4. 用户要求（Windows 四选项、macOS/Linux 默认）与上述工程实践一致：本项目显式提供 `default|bash|cmd|powershell7|powershell`，Windows `default` 为 pwsh7→powershell→cmd，Unix `default` 为 `$SHELL`→平台回退；另提供 `command_shell_path` 覆盖路径，缺省不静默改变已选类型。

**组件/SDK 对比（shell 发现）**：

| 候选 | 版本/许可证/维护 | 结论 |
|---|---|---|
| `which` | `8.0.7`，MIT，长期维护，Codex 使用 `which = "8"` | **采用**仅用于 PATH 可执行文件查找；固定安装位置与平台语义由 `SystemShellResolver` 组合，避免重复实现 PATH/PATHEXT 逻辑 |
| 手写 PATH 遍历 | 无依赖，但需处理 PATHEXT、引号、Store alias、平台分隔符 | 不采用为主实现；避免重复造轮子，仅保留候选目录拼接与可执行性判断 |
| `command-group`/`process-wrap` | 成熟进程组/JobObject 封装，但不理解 `portable-pty` 的 `ChildKiller`/ConPTY 句柄 | 不用于本层 shell 发现；进程组清理仍由 `portable-pty` + `nix` 负责 |

**实现落地要点**：

- 新增 `harness/terminal/`：`TerminalShell`/`ShellFlavor`/`ResolvedShell` DTO，`ShellResolver` 端口，`SystemShellResolver` 默认实现，平台算法拆到 `platform_windows.rs`/`platform_unix.rs`，探测能力抽象为 `ShellProbe` 以支持跨平台单测替身。
- 配置种子：`tools.command_shell`（enum，默认 `default`）与 `tools.command_shell_path`（path，默认空串，最大 1024 字符），经 `RuntimeConfig` 进入 `HarnessSettings`；`run_command` 的 `command` 参数使用该解析结果，`program` 继续直接 argv 执行。
- 校验：枚举值在配置写入时按 `allowed_values` 拒绝；路径在 `HarnessSettings::validate` 拒绝空串/控制字符/超长/带目录相对路径；显式 `powershell7` 不存在时不降级。
- 无头 PTY 修复：Windows ConPTY 启动会发 `CSI 6n`/`CSI c` 查询；后续加固已改为 `vt100 0.18.1` 回调回答 DA1/DSR/CPR/DECRQM/Kitty/窗口尺寸/OSC（见 2.5），输入归一化 CR/LF 与退格；Windows 退出后在独立线程关闭 ConPTY 并由 reader 排空；`portable-pty 0.9.0` killer 返回值反转问题按兼容语义处理并记录原因。
- 新增配置 `tools.command_pty_max_capture_bytes`（默认 8 MiB，范围 1 KiB..64 MiB）替代硬编码捕获上限；超限输出在结果末尾追加可见截断提示，再进入统一 `ToolResultPolicy`。

### 2.5 portable-pty 生态复核与隐藏问题矩阵（外部项目）

> 二手结论经源码核对后的修正：
>
> 1. **Codex 直接依赖 `portable-pty 0.9.0`**：`references/codex/codex-rs/Cargo.toml:476` 固定版本；Unix 走 `native_pty_system()`，Windows 将 WezTerm 的 ConPTY 实现复制进 `utils/pty/src/win/` 并增加 Job Object、后代保留与 `ReleasePseudoConsole`。
> 2. **OpenCode 的 Rust `process-daemon` 直接依赖 `portable-pty = "0.9.0"`**：见 `references/opencode/packages/process-daemon/Cargo.toml`，不是仅使用 Node `node-pty`。
> 3. **`stitch-pty` 不依赖 `portable-pty`**：其 `Cargo.toml` 无该依赖，README 说明只借鉴 portable-pty 0.9.0 的模式与思路并重写为 tokio 异步实现。
> 4. `termwright` 用 `portable-pty 0.8 + vt100 0.15`；`agent-link`、`pilotty`、`gPTY` 用 `portable-pty 0.9`；`gPTY` 为 GPL-3.0，只借鉴设计、不复制代码。

| 项目（证据） | 实际实现 | 处理方式 | 本项目采纳/不采纳 |
|---|---|---|---|
| **Codex**（`codex-rs/Cargo.toml:476`、`utils/pty/Cargo.toml`、`utils/pty/src/{pty,process,win/*}.rs`、`windows_tests.rs`、`win/psuedocon_tests.rs`） | `portable-pty 0.9.0`；Unix 用 native PTY；Windows 维护 WezTerm 派生 ConPTY | Job Object 原子入组杀整树；正常退出 `preserve_descendants`；Win11 24H2 调用 `ReleasePseudoConsole`；创建句柄保留到客户端附着；测试显式回复 `CSI 6n`/`CSI c` | 采纳测试查询应答、关闭排空与句柄保留顺序；Job Object/定制 ConPTY 需独立平台 adapter + ADR |
| **OpenCode Rust daemon**（`packages/process-daemon/Cargo.toml`、`src/service.rs`、`src/service/windows.rs`、`tests/runtime.rs`） | `portable-pty 0.9.0` + `libghostty` VT + actor/replay/attach；reader/writer/wait 独立线程 | Windows `wait_and_close` 用 `WaitForSingleObject` 判定退出并接管唯一 master 关闭；停止后 reader 继续排空丢弃；应答经有界队列；明确记录 **Linux 阻塞写挂死未修复** | 采纳 reader 永不阻塞、关闭阶段丢弃应答、Windows 关闭独立线程、环境变量清理；不引入 ghostty FFI 与持久 actor（后续 Terminal Service） |
| **agent-link**（`0.5.0`；`Cargo.toml`、`src/pty/{session,child,conpty,input}.rs`、`src/screen/tap.rs`、`src/proc/job.rs`、`tests/pty_roundtrip.rs`） | `portable-pty 0.9` + `vt100 0.16` + `windows-sys` Job Object；Unix 进程组/前台组双杀；`waitid(WNOWAIT)` 保留 PID；teardown 线程只 detach | 文档明确 `take_writer` 在 Unix drop 时输入 Enter + VEOF，因此 Unix 改为 `dup` master fd；macOS 并发 `openpty` 偶发 `Unknown error: -6` 要求串行化；输入字节/chunk 限额 + `try_send`；屏幕应答 `try_send`；Windows 自建 ConPTY 避免参数进日志 | **重点借鉴并落地**：命名 OS 线程、非阻塞输入/应答、停止后继续排空、创建串行化、环境净化、`vt100` 回调；**待 ADR**：Unix fd dup 与 Windows Job Object |
| **termwright**（`Cargo.toml`、`src/terminal.rs`、`src/terminal/{csi,osc}.rs`） | `portable-pty 0.8` + `vt100 0.15`；reader 内直接锁 writer 写回应 | CSI 处理 `6n`/`?6n` 并按真实光标回复；OSC 10/11/12 支持颜色设置与查询（BEL/ST）；writer 共享 mutex，阻塞写会卡 reader | 采纳 CPR/OSC 查询思路；改用 `vt100 0.18` 回调 + 非阻塞应答，避免 writer 阻塞 reader |
| **pilotty**（`Cargo.toml`、`crates/pilotty-cli/src/daemon/pty.rs`、`session.rs`） | `portable-pty 0.9` + `vt100 0.16`；reader/writer 线程 + tokio channel | `Drop` 明确不 join（read/write 都可能卡住）；测试覆盖根进程退出但后代持 PTY 时仍发布退出状态 | 采纳 detach 与退出码不依赖 EOF 语义；其 `blocking_send` writer 可能挂死调用方，本项目改为 `try_send` |
| **gPTY**（`crates/gpty-core/src/{pty,engine}.rs`；GPL-3.0） | `portable-pty 0.9` + `alacritty_terminal 0.26`；每 PTY 独立 OS 线程 | 明确注释：`try_clone_reader`/`take_writer` 必须先于 `spawn_command`，否则失败留孤儿；`EXIT_DRAIN_QUIET_MS=500` 与退出码轮询解决 ConPTY 不 EOF/后代持 PTY 卡 running；队列满返回 `WouldBlock` | 采纳先取 reader/writer、退出排空、退出码独立判定；GPL-3.0 不复制代码 |
| **WezTerm / portable-pty 上游**（crates.io 0.9.0；WezTerm main `pty/src/win/mod.rs`） | 0.9.0 为最新 crates.io 版本；Unix `UnixMasterWriter::Drop` 主动写 `\n` + VEOF；Windows 输出需 ClosePseudoConsole 才 EOF | main 已修复 `WinChildKiller` 返回值判断反转，但 0.9.0 发布包仍有该 bug；无内置终端查询应答 | 保留 0.9.0 兼容处理；单次命令在子进程退出后关闭 writer 规避 EOT；持久终端需 fd dup 适配 |
| **stitch-pty**（`Cargo.toml`、`README.md`、`src/{platform,session}.rs`） | 不依赖 portable-pty；tokio + nix + windows 自建 PTY 与 VT；MIT/Apache-2.0 | 借鉴 portable-pty 的 `ChildKiller`/`ExitStatus`/`ArgvQuote`/`SafeAttributeList` 模式并重写；提供 `expect`/正则/超时/屏幕状态 | 不采用自建 PTY；其 PTY + VT + 超时匹配分层作为后续自动化参考 |
| **testty / agentty 测试设施**（公开源码/文档片段） | 测试驱动应答 DA1（`\x1b[?1;2c`）并过滤子进程查询 | crossterm 等会发 DA1/能力查询，无回应时回退慢或超时 | 采纳 DA1/DSR/CPR/DECRQM/Kitty/OSC 查询覆盖 |
| **fno-agent（Footnote 子模块，docs.rs 源码）** | `portable-pty` spawn/take_writer；worker 持有 master 支持重连 | 文档记录 `take_writer` drop 发送 EOT 会杀掉子进程 stdin，改用 keeper 持有；`FORK_LOCK` 串行化 PTY fork 规避 `close_random_fds` 分配竞态 | 采纳创建串行化；持久会话由长期 owner 持有 writer/master |
| **script-kit-next / Zellij** | script-kit-next 本次浅克隆工作树不完整，未作源码证据；Zellij 不使用 portable-pty | 不纳入选型依据 | 排除 |

**隐藏问题 → 本项目处理矩阵**：

| 隐藏问题 | 证据 | 本轮处理 | 剩余风险/后续 |
|---|---|---|---|
| Linux/Unix 阻塞 `write_all` 在子进程退出后可能不返回 | OpenCode `tests/runtime.rs:352` 记录未修复；pilotty/gPTY/agent-link 均独立线程且不 join | writer 改命名 OS 线程（detach）；`write_stdin` 用 `try_send`，队列满即报错 | 线程可能滞留至 PTY 关闭；持久终端需 fd dup/非阻塞 I/O |
| reader 阻塞在应答/发布队列，导致 ClosePseudoConsole 死锁 | OpenCode `forward_replies` + closing 丢弃；agent-link `try_send` | reader 只捕获与 `vt100` 解析；应答 `try_send` 满/停止即丢；teardown 后继续读取丢弃到 EOF | 无 |
| 手写应答仅覆盖 `6n`/`c`，crossterm/ConPTY/OSC 探针仍卡住 | agent-link `screen/tap.rs`；termwright `csi.rs`/`osc.rs`；testty DA1 | `vt100 0.18.1` 回调：DA1、DSR 5n、CPR 6n/`?6n`、DECRQM 2026、Kitty `?u`、窗口尺寸 `18t`、OSC 10/11/12；跨块拆分与尺寸同步 | 未实现 DA2 等极少数查询，可按需扩展 |
| Windows ConPTY 关闭阻塞 async worker | OpenCode `service/windows.rs` | master/slave 关闭放独立 `oc-pty-close` 线程，reader 并行排空 | 关闭线程不 join，异常阻塞仅遗留后台线程 |
| macOS 并发 `openpty` 失败、Unix fork 竞态 | agent-link 文档；fno 文档 `FORK_LOCK` | `openpty` + 取 reader/writer + `spawn_command` 由进程级互斥锁串行；启动放 `spawn_blocking` | 仅覆盖创建短窗口 |
| 先 spawn 再取 reader/writer，失败留孤儿 | gPTY `pty.rs` 注释 | 先 `try_clone_reader`/`take_writer` 再 `spawn_command`；线程创建失败显式 kill + wait | 无 |
| 终端身份环境变量泄漏 | OpenCode/agent-link/gPTY/termwright | 移除已知身份变量与前缀，强制 `TERM=xterm-256color`、`COLORTERM=truecolor` | 未移除 `NO_COLOR` |
| `portable-pty 0.9.0` Windows killer 返回值反转 | 0.9.0 源码 vs WezTerm main 修复 | 保留取反语义兼容并幂等化终止 | 升级含修复版本后移除 |
| Windows 仅杀根进程，脱离控制台的孙进程可能存活 | Codex/agent-link Job Object；OpenCode ConPTY 关闭 | 当前依赖 killer + 关闭 ConPTY | **待 ADR**：独立平台 adapter 实现 Job Object/`taskkill` 兜底 |
| Unix `take_writer` drop 注入换行 + VEOF | agent-link `pty_writer` 注释；portable-pty `UnixMasterWriter::Drop`；fno 文档 | 一次性命令在子进程退出后关闭 writer，影响可控 | **待 ADR**：持久 Terminal Service 用独立平台 adapter `dup` master fd |
| 根进程退出但后代持 PTY 导致永不 EOF | gPTY `EXIT_DRAIN_QUIET_MS`；pilotty 测试 | `wait` 以退出码为准，reader 仅 500ms 排空；Unix 超时清理进程组；Windows 关闭 ConPTY | Windows 后代 Job 清理依赖后续 adapter |

## 3. 方案选项

1. **工具内直接调用 `portable-pty`**：工具与平台绑定、绕开 `ExecutionEnvironment` 与沙箱/fail-closed 语义；拒绝。
2. **扩展 `ExecutionEnvironment` 支持 `Pipe/Pty`（采用）**：
   - `ExecutionMode::{Pipe, Pty(TerminalSize)}`；
   - `ExecutionHandle` 统一暴露 `write_stdin`/`resize`/`wait`/`terminate`/`is_pty`；
   - `NativeExecutionEnvironment` 实现 Pipe（tokio）与 Pty（`portable-pty`）；`Sandboxed` 保持能力声明与 fail closed；
   - `run_command` 增加 `mode=pty`、可选 `stdin`、`cols`、`rows`；pipe 模式写入后关闭 stdin，PTY 模式保持输入通道直到进程退出（提前关闭 ConPTY 输入会终止会话）；
   - 未来 TUI/桌面通过 RPC 持有/驱动句柄时，不需要改工具或执行后端。
3. **独立 PTY Manager + 持久会话先于 TUI**：当前没有终端 RPC/TUI 消费者，先实现可复用的执行句柄与一次性 PTY 工具模式，后续在 Terminal Service 上扩展会话注册/回放。

## 4. 目标设计

### 4.1 DTO 与接口

```rust
pub const DEFAULT_TERMINAL_COLS: u16 = 80;
pub const DEFAULT_TERMINAL_ROWS: u16 = 24;
pub const MAX_TERMINAL_DIMENSION: u16 = 4096;

pub struct TerminalSize { pub cols: u16, pub rows: u16 }

pub enum ExecutionMode {
    Pipe,
    Pty(TerminalSize),
}

pub struct ExecutionRequest {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub timeout_ms: u64,
    pub mode: ExecutionMode,
}

impl ExecutionHandle {
    pub fn is_pty(&self) -> bool;
    pub async fn write_stdin(&mut self, data: &[u8]) -> Result<(), ExecutionEnvironmentError>;
    pub fn resize(&self, size: TerminalSize) -> Result<(), ExecutionEnvironmentError>;
    pub async fn wait(self, cancel: CancelToken) -> Result<ExecutionOutput, ExecutionEnvironmentError>;
    pub fn terminate(&mut self) -> Result<(), ExecutionEnvironmentError>;
}
```

- `Pipe`：保持 `tokio::process::Child`，stdin 设为 piped 以支持 `write_stdin`；`wait` 前关闭 stdin、超时/取消 `kill_on_drop`。
- `Pty`：进程级互斥串行 `openpty`；先 `try_clone_reader`/`take_writer` 再 `spawn_command`；净化终端身份环境并强制 `TERM=xterm-256color`、`COLORTERM=truecolor`；保留 master（resize）、输入队列、killer；Unix 关闭父进程 slave，Windows 保留 slave 到关闭。
- reader/writer/waiter 全部使用命名 OS 线程（`oc-pty-reader`/`oc-pty-writer`/`oc-pty-wait`），不占 Tokio 阻塞池、不 join；reader 持续排空至 EOF，teardown 后丢弃输出与应答。
- `TerminalQueryModel` 基于 `vt100 0.18.1`：DA1、DSR 5n、CPR 6n/`?6n`、DECRQM 2026、Kitty `?u`、窗口尺寸 `18t`、OSC 10/11/12；应答有界 `try_send` 满/停止即丢；resize 同步 parser 尺寸。
- 有界输出捕获（配置化上限）；`wait` 以子进程退出状态为准，退出后 Windows 在独立 `oc-pty-close` 线程关闭 ConPTY，reader 并行排空 500ms。
- `wait` 使用单一 `timeout_ms` 预算；取消/超时调用 `terminate`（Unix 进程组 + 单进程兜底；Windows 兼容 killer），短 grace（500ms）等待退出信号；线程始终 detach。
- `Drop` 对未结束的 PTY 触发终止；正常 `wait` 完成后 disarm killer，避免误杀复用 pid/pgid。

### 4.2 工具与配置

- `run_command` Schema 新增：
  - `mode`: `pipe`（默认）| `pty`
  - `command`: 与 `program` 互斥，经配置的终端 shell 执行命令字符串；`program` 仍直接执行 argv
  - `stdin`: 可选字符串（UTF-8；pipe 写入后关闭，PTY 按终端按键写入并保持到进程退出）
  - `cols` / `rows`: 可选终端尺寸（仅 PTY；1..=4096；默认由配置提供）
- 新增配置项（单一 baseline）：
  - `tools.command_pty_cols`（默认 80，1..=4096）
  - `tools.command_pty_rows`（默认 24，1..=4096）
  - `tools.command_pty_max_capture_bytes`（默认 8388608，1024..=67108864）
  - `tools.command_shell`（默认 `default`，允许 `default|bash|cmd|powershell7|powershell`）
  - `tools.command_shell_path`（默认空串，可选绝对路径或 PATH 中可执行文件名，最大 1024 字符）
- PTY 不支持时（沙箱后端/平台不支持）返回明确 `ExecutionEnvironmentError::Unavailable`/`InvalidRequest`，不静默回退 pipe。
- `run_command` 仍保持 High 风险与统一审批/输出截断；PTY 输出合并到 `stdout`，`stderr` 为空。

### 4.3 安全与平台不变量

1. PTY 只能在 `ExecutionEnvironment` 内创建；工具不直接依赖 `portable-pty`。
2. 终端尺寸严格限制 `1..=4096`，避免异常窗口尺寸导致内核/ConPTY 失败。
3. PTY 输出捕获有界；最终输出仍进入 `ToolResultPolicy` 截断/Spill。
4. 取消、超时、Drop 都必须终止进程；Unix 终止进程组，避免后台子进程泄漏。
5. `write_stdin` 输入仅存在于内存，不写入日志/事件；不记录 PTY 原始输入。
6. 终端查询应答永不阻塞 reader，停止后丢弃应答；子进程环境不继承宿主终端身份变量。

## 5. 测试与验收

- 原生执行环境：Pipe 兼容既有 `rustc --version`；PTY 执行命令输出包含预期文本（Unix `/bin/sh`，Windows `cmd /C`）。
- PTY 交互：`resize` 返回成功；`write_stdin` 向读取 stdin 的短进程发送输入并得到回声/处理结果；`terminate` 能结束长运行进程且 `wait` 不悬挂。
- 取消/超时：预取消、运行中取消、超时均返回分类错误且不泄漏进程/任务。
- 工具契约：`run_command` 的 `mode=pty`、非法尺寸、Pipe 下传 cols/rows、`stdin` 写入均覆盖；统一审批/截断不回归。
- shell 契约：Windows 四种 shell + default 的平台解析、Unix `$SHELL` 回退、显式路径覆盖与不降级规则、参数风格、跨平台替身测试均覆盖；配置写入拒绝非法枚举，运行时拒绝非法路径；`run_command` 的 `command` 模式经配置 shell 实际执行（配置中心 → `RuntimeConfig` → PTY）。
- 配置：baseline 包含 5 条终端/PTY 配置种子，默认值与 `HarnessSettings::default()` 一致，范围/枚举/路径校验有效。
- 加固契约：`vt100` 查询应答单测覆盖 DA1/DSR/CPR/DECRQM/Kitty/窗口尺寸/OSC 与跨块拆分；集成测试覆盖环境净化、并发 PTY 创建、阻塞输入不阻塞 teardown、终止/取消不悬挂。
- 全量：`cargo fmt`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`、`cargo xtask schema --check`、`cargo xtask check`。

## 6. 不采纳项与后续

- 暂不实现持久多会话终端注册表、RPC 终端流、TUI 终端 dock/回放；在客户端协议阶段基于本执行句柄扩展。
- 不实现 SSH/远端 PTY、终端屏幕解析/ANSI 渲染、鼠标/前台进程查询；由后续 Terminal Service 与 UI 消费层负责。
- 不将 `portable-pty` 或平台命令 builder 泄漏到工具层；不引入 Node `node-pty`。
- 待 ADR：独立平台 adapter 实现 Windows Job Object 进程树清理与 Unix writer fd dup（解决 `take_writer` 析构注入 EOF）；持久 Terminal Service 的 actor/replay/attach 参考 OpenCode 与 agent-link。
