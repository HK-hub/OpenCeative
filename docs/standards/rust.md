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

## 模块与 API

- 公开类型默认不可变，字段私有并提供构造函数/访问器；协议 DTO 可按需公开字段以服务序列化。
- 公共 API 使用完整英文单词与领域术语，不缩写业务概念；避免单字母变量名，循环索引除外。
- 新增 trait 前先证明存在至少两个实现或明确的测试替身需求。
- 模块按能力组织，不按技术层堆叠；`mod.rs` 仅负责导出与装配。
- 跨 crate 共享的数据结构放入 `oc-protocol` 或专门契约 crate，禁止复制粘贴“同名字段差不多”的类型。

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
