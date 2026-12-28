# Rust 编码规范

## 工具链与格式

- 使用仓库 `rust-toolchain.toml` 固定的 stable 工具链与 Rust 2024 edition。
- 所有代码通过 `rustfmt`；所有目标通过 `cargo clippy --workspace --all-targets -- -D warnings`。
- 采用 workspace 级 lint，不在单个 crate 中随意降低等级。

## 安全与错误

- 普通 crate **MUST** 使用 `#![forbid(unsafe_code)]`；平台相关 unsafe 必须隔离到独立 crate，并在 ADR 中说明理由、边界与测试。
- 库代码返回 `thiserror` 定义的窄错误，二进制/边界层再转换为用户可读错误；禁止无上下文地 `unwrap()`、`expect()` 或 panic。
- 错误信息不得包含 Secret、Token、Authorization header 或完整环境变量。
- 不在异步任务中持有跨 `.await` 的锁守卫，不使用阻塞 IO 阻塞 Tokio 工作线程。

## 注释与文档

- 每个 `lib.rs` / 模块使用 `//!` 说明职责、边界与关键不变量，注释使用中文。
- 所有公开类型、trait、函数、字段与枚举变体使用 `///` 文档注释；workspace 启用 `missing_docs` 并由 clippy `-D warnings` 强制。
- 公开 API 文档说明用途、关键语义、错误/失败条件、副作用以及顺序/并发/持久化约束。
- 状态机、事务、并发、协议兼容、权限脱敏、平台差异等非显然逻辑使用块级 `//` 注释解释 Why 与不变量。
- `unsafe` 普通 crate 禁止；经 ADR 批准时必须有 `// SAFETY:` 证明。禁止保留注释掉的旧代码与无信息量的逐行注释。
- 详细规则见 `docs/standards/comments.md`。

## 常量与配置

- 协议方法、能力名、工具/插件/模式 ID、事件名、错误码等使用领域 `const` 或枚举，只定义一次。
- 预算、超时、重试、分页、并发与阈值等可调参数属于配置结构或后续 Agent Settings，不得散落为数字或字符串字面量。
- 配置结构提供命名默认值、范围校验、序列化与明确作用域优先级；下游接收已解析配置，不读取全局可变单例。
- 详细规则见 `docs/standards/constants-and-config.md`。

## 模块与 API

- 公开类型默认不可变，字段私有并提供构造函数/访问器；协议 DTO 可按需公开字段以服务序列化。
- 公共 API 使用完整英文单词与领域术语，不缩写业务概念；避免单字母变量名，循环索引除外。
- 新增 trait 前先证明存在至少两个实现或明确的测试替身需求。
- 模块按能力组织，不按技术层堆叠；`mod.rs` 仅负责导出与装配。
- 跨 crate 共享的数据结构放入 `oc-protocol` 或专门契约 crate，禁止复制粘贴“同名字段差不多”的类型。

## 模块、目录与规模（强制）

- **单一职责**：一个 `.rs` 文件只承担一个组件、工具、算法或适配器的职责；禁止在一个文件混放多个内置工具、多个 Provider 协议或互不相关的处理器。
- **行数上限**：单个生产 `.rs` 文件 ≤ 400 行（目标 ≤ 300 行）；测试文件 ≤ 500 行；单个函数/方法体 ≤ 50 行（不含签名与文档注释）；控制流嵌套 ≤ 4 层；参数 ≤ 5 个（超出改为请求/配置结构体）。超限必须拆分目录或抽取私有辅助函数。
- **目录模块**：超过行数上限或包含多个子组件时必须改为目录 + `mod.rs`；`mod.rs` 只写模块说明、`mod` 声明与 `pub use`/`pub(crate) use`，禁止堆放实现逻辑。
- **Harness 组件目录**：按领域拆分 `provider/`、`policy/`、`driver/`、`execution/`、`compaction/`、`mcp/`、`search/`、`tool_executor/`、`tools/` 等目录；目录内按 `ports.rs`/`types.rs`/具体算法或适配器文件拆分。
- **内置工具目录**：`harness/tools/<tool>/mod.rs` 实现 `Tool`，参数与辅助按需拆分到同目录；共享辅助放 `tools/support/`；注册与内置装配放 `tools/registry.rs`；工具必须通过构造器注入 `WorkspaceFs`/`SearchBackend`/`ExecutionEnvironment` 等端口，禁止直接使用 `std::fs`/`std::process`。
- **接口化**：所有跨组件依赖与可替换算法必须是 trait/port/strategy；组合根负责装配，领域/应用层不得直接实例化基础设施适配器。
- **存量治理**：已存在的超限文件必须在下次修改时拆分到限值内；禁止新增超限文件。

## 无兼容与单一命名（强制）

- 开发阶段不保留任何内部兼容：禁止 `pub type AgentDriver = StateMachineAgentLoop` 这类兼容别名、兼容门面（如旧 `Store` 转发层）、旧类型名、旧表/旧字段/旧配置键、双读双写、兼容反序列化与“兼容旧调用”的构造器。
- 同一概念只能有一个规范名称、一个类型定义与一个装配入口；发现别名或重复定义时直接删除并同步替换全部调用方，禁止以 re-export 或注释为旧名称续命。
- 内部快照/状态结构严格按当前版本序列化：移除 `#[serde(default)]` 等旧格式兜底，未知版本由显式版本号拒绝；旧数据库只允许由迁移 runner 报错并要求删除重建，不写迁移兼容分支。
- 仅对外协议与外部标准（JSON-RPC 版本协商、MCP Legacy/Stateless 协议代际、OpenAI 兼容端点）保留规范要求的兼容能力；这些兼容必须隔离在协议/适配器层，不得扩散为内部旧架构。

## 依赖复用与自研边界

- 通用协议、传输、序列化、Schema 校验、Token 估算、Retry-After 解析、CLI/TUI、前端组件等能力 **MUST** 先执行项目 Skill `technical-selection-research`：全量检查参考 Agent、实际网络检索至少 3 个外部 Agent 框架（候选池含 AgentScope、rig-core、LangGraph 等，权重相同）与候选 crate 的官方文档/releases/安全公告，并核对最新版本、维护活跃度、许可证与生产采用；参考 Agent 有已验证方案时优先复用，其次选择官方 SDK 或高 star、持续维护、许可证兼容（MIT/Apache-2.0 等）的 crate/工具包；禁止凭记忆选型或在成熟方案存在时“练手式”重复造轮子。
- 新增通用依赖前必须留痕：检索词/日期/URL、候选仓库/版本/提交、维护活跃度、stars/下载量/生产采用、许可证、功能与协议版本覆盖、安全与供应链风险、API 是否能被本项目 port 隔离；结论写入 `docs/research/` 或 ADR。
- 选择顺序：参考 Agent 已验证组件/SDK > 其他官方 SDK > 主流高 star 社区 crate > 轻量自研适配层。自研只保留项目独有的配置模型、编排、错误分类、缓存与 port 适配，不重复实现协议帧、握手、传输与解析细节。
- 允许自研的例外：确实没有可用组件、许可证/安全不合规、依赖过重或抽象严重错配；必须在调研记录中对比替代方案与风险，并通过 ADR 评审。
- 依赖统一在 workspace `Cargo.toml` 固定版本；升级单独提交并跑全量回归；禁止把第三方源码复制进产品（见 `docs/rules/reference-research.md`）。
- 示例：MCP 采用官方 `rmcp` 3.17.0 承担 Legacy/2026-07-28 双代握手、标准 HTTP 头、MRTR、stdio 与 Streamable HTTP 传输；本项目只实现配置映射、会话缓存、错误分类与 `ToolRegistry` 适配，见 `docs/research/20261225-mcp-dual-era.md`。
- 示例：Provider 限流复用 `governor 0.10.4` 的 GCRA keyed 令牌桶，熔断复用 `atomic-circuit-breaker 16.0.0` 的锁自由状态机与半开探测门控；本项目只保留 `RateLimiter`/`CircuitBreaker` 端口、时钟映射、错误分类、配置与装饰器编排，见 `docs/research/20261225-provider-resilience-cost.md`。
- 示例：Retry-After HTTP-date 解析复用 Codex/Rig 已验证的 `httpdate 1.0.3`，Token 估算与缓存复用 `tiktoken-rs 0.12.1` + `lru 0.19.2`（OpenClaude 使用同族 `js-tiktoken`、Cline 使用 `tiktoken`）；参考 Agent 未使用通用 Rust 限流/熔断 crate，因此 `governor`/`atomic-circuit-breaker` 的选型差异、候选对比与不选原因均已留痕。

## 异步与并发

- IO 只能出现在 runtime/driver/adapter 层；纯状态机与领域计算保持同步、可测试。
- 使用有界队列、显式超时与取消令牌；长任务必须响应取消。
- 共享状态优先通过消息传递与 actor 串行化，而不是遍布全局锁。
- 每次 `tokio::spawn` 必须有明确归属、生命周期、错误处理与测试方式。

## 日志与可观测性

- 使用 `tracing` 的结构化字段，携带 `trace_id`、`session_id`、`turn_id` 等关联标识。
- 日志级别遵循：错误可用于告警，warn 表示可恢复异常，info 记录生命周期，debug/trace 记录细节。
- 用户内容、命令环境与请求头默认脱敏；禁止直接 `Debug` 整个凭据或配置对象。

## 测试

- 纯逻辑用单元测试与属性测试覆盖状态迁移和边界输入。
- 存储、传输、Provider、MCP 使用集成测试和录制响应，不依赖真实外部 API。
- 公共协议类型必须做序列化往返测试与 schema 快照/漂移检查。
- 测试组织遵循“集中聚合”：集成/契约测试放 `tests/<domain>.rs` 或独立测试 crate，白盒单元测试集中到 `src/testing/` 模块树，生产文件不内嵌比实现还长的测试块；共享 fixture/fake 下沉到 `tests/common/` 或 `oc-testkit`；测试文件 ≤ 500 行，超长按子域或场景拆分，共享夹具拆到 `tests/common/<domain>/`。
- 模块组织遵循单一职责与目录化：生产文件 ≤ 400 行（目标 ≤ 300），函数体 ≤ 50 行、嵌套 ≤ 4 层、参数 ≤ 5 个；超限必须拆目录、拆聚合或抽取请求/配置结构体，`mod.rs` 只保留说明、声明与 re-export。
