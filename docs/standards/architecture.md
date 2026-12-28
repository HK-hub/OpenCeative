# 架构设计规范

## 总原则

OpenCreative 是本地优先的模块化单体：一个可附着 Rust Core 进程，多个薄客户端。架构首先保护三个边界：协议边界、运行时边界、扩展边界。

开发阶段不保留内部兼容层或旧架构：同一概念只能有一个规范名称、类型与装配入口；不得保留兼容别名、兼容门面、旧表/旧字段/旧配置键或双读双写。重构直接替换调用方并删除旧实现；对外协议版本协商与外部标准（MCP 协议代际等）的兼容限定在协议/适配器边界。

## 依赖方向

```text
oc-protocol <- oc-agent <- oc-core <- oc-cli
oc-protocol <- oc-plugin-api <- oc-core
oc-protocol <- oc-client
apps/desktop -> packages/protocol / packages/ui
```

- `oc-protocol` 是叶子 crate，只包含协议、事件、领域 DTO、JSON-RPC 与 schema 定义，**MUST NOT** 依赖 Core、Agent、Tokio、SQLite 或 UI。
- `oc-agent` 是纯状态机，**MUST NOT** 做网络、文件、数据库、时钟或进程 IO；唯一允许的依赖是纯数据、序列化与基础算法。
- `oc-plugin-api` 只定义第一方插件、阶段、钩子与能力包契约，**MUST NOT** 依赖 `oc-core`。
- `oc-core` 是唯一组合根，负责存储、Provider、工具、MCP、插件宿主机与传输。
- `oc-client` 只依赖 `oc-protocol`，负责本地 IPC、控制器租约与事件游标。
- `apps/desktop` 是薄客户端；Renderer 不得直接访问文件系统、进程或 Core socket。
- `packages/ui` 不依赖业务协议或应用代码；`packages/protocol` 不依赖 UI。

违反依赖方向时，优先移动类型或引入端口接口，**MUST NOT** 用 crate 间循环依赖或“临时 re-export”解决。

## 进程与协议边界

- Core 按需启动、可附着，不注册系统服务。
- 第一方传输：Windows 命名管道、macOS/Linux Unix domain socket；回环 WebSocket 作为兜底并强制 Token。
- 协议采用 JSON-RPC 2.0 + 换行分隔 JSON；连接握手必须完成版本、客户端信息与能力协商。
- 数据库是会话事实源；连接断线后可凭事件 ID/游标补发，**MUST NOT** 以内存状态覆盖持久化状态。
- 同一会话同一时刻只能有一个 active controller；observer 的写请求必须被拒绝，而不是静默排队。

## Agent 内核

- 单内核 + 模式能力包；code/work/design/team 通过工具、策略、提示词、UI surface 与编排模板组合，不复制第二套循环。
- `AgentRun` 为无 IO 的纯状态机，driver 负责推理与工具 IO；步骤为 `CallModel`、`CallTools`、`Done`。
- 工具调用通过带校验的 `ToolTicket` 交给宿主或执行器；ticket 为单次使用，必须校验 run、调用位置与参数身份。
- 模式能力包是编译期插件 crate，通过显式阶段/钩子注册；**MUST NOT** 在 v1 引入 Bevy ECS 或运行时动态 ABI 插件。
- 第三方可执行扩展放在进程外：MCP、ACP、受控 sidecar；Core 内部只加载声明式 skill。

## 会话与持久化不变量

- 原始消息、工具调用、模型调用、审批与压缩事件只追加，不改写历史。
- 压缩表现为新的 append-only 事件，携带摘要、保留起点、system/工具快照与统计。
- 会话创建时固定 `project_id` 与 `cwd`；可选 worktree 分支必须在创建时确定，不在运行中静默切换。
- SQLite 写入通过单写者 actor 串行化；追加操作带版本/序号乐观校验。
- 非 Git 会话不提供自动文件回滚；UI 必须明确这一边界。

## 变更治理

以下变更必须先有 ADR：依赖方向调整、公共协议破坏性修改、持久化不变量变化、权限/沙箱模型变化、引入新的运行时或跨进程边界。跨多个 crate/package 的演进方案先写 RFC。

技术组件选型必须先执行项目 Skill `technical-selection-research`：全量核对本地 `references/` 与 `docs/standards/agent-verified-components.md`，同时实际网络检索外部 Agent 框架、官方规范、高星开源组件 releases/安全公告与相关前沿论文，输出理论映射与候选成熟度矩阵。参考 Agent 已验证的同类组件/SDK/算法优先复用，确有差异或自研必须在 `docs/research/` 记录证据、版本、许可证与原因。禁止以“轻量自研”替代已验证方案，禁止凭模型记忆选型。

## 模块与目录粒度

- 每个组件、工具、算法与适配器必须独立成文件或目录，单一职责；禁止“上帝文件”与 `misc`/`utils` 大杂烩。
- 单文件与函数规模遵守 `docs/standards/rust.md`：生产 `.rs` ≤ 400 行、函数体 ≤ 50 行、嵌套 ≤ 4 层、参数 ≤ 5 个；超限必须拆分目录模块或抽取配置/请求结构体。
- `mod.rs` 只做模块说明、模块声明与 re-export；实现按职责放入独立子文件；目录模块化优先于单文件堆叠。
- 内置工具按「功能类别目录 + 一工具一文件」组织（`harness/tools/<category>/<tool>.rs`，如 `tasks/`、`memory/`、`web/`；单工具类别可为 `<tool>/mod.rs`）；Harness 组件按领域目录组织（`provider/`、`policy/`、`driver/`、`execution/`、`compaction/`、`mcp/`、`search/`、`tool_executor/`）。
- 所有跨组件依赖与可替换算法必须通过 trait/port/strategy 注入；组合根只负责装配，领域/应用层不得直接依赖具体适配器。
