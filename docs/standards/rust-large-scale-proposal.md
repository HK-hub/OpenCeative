# 超大型 Rust 项目研发规范提案

> 状态：已确认主要决策（2026-12-25）  
> 说明：本文用于讨论 OpenCreative 作为长期演进的超大型 Rust 项目应采用哪些工程规范。
> 已确认项已固化到 `docs/standards/`、`docs/rules/` 与 `AGENTS.md`；未确认项保留为后续议题。

## 1. 测试组织方案（已确认：方案 A）

### 方案 A（推荐）：`tests/` + `src/testing/` + `oc-testkit`

```text
crates/oc-core/
  src/                 # 纯生产代码，不放测试块
  src/testing/         # #[cfg(test)] mod testing; 白盒单元测试按领域拆分
  tests/<domain>.rs    # 集成/契约测试（公共 API）
crates/oc-testkit/     # FakeClock、MockProvider、InMemoryRepository、Builder、断言
```

- 白盒测试集中在 `src/testing/`，子模块可访问 `pub(crate)`；不污染生产文件。
- 集成测试按领域文件拆分，公共夹具在 `tests/common/`。
- 适合大型单体 + workspace：测试与生产同 crate 编译但默认不进入 release 二进制。

### 方案 B：独立测试 crate（`oc-core-tests`）

- 所有测试脱离生产 crate，强制只测公开 API，编译隔离最好。
- 缺点：无法做白盒单元测试（除非生产 crate 暴露 `testing` feature 或 `#[doc(hidden)]`），小步单元测试成本高。

### 方案 C：标准 Rust 惯例（`tests/` + 少量内联单测）

- 接近社区最常见做法，但白盒单测散落在各文件，大型模块容易膨胀。

**推荐 A**：兼顾白盒可测性与聚合整洁，同时用 `oc-testkit` 避免重复 fixture。

> 确认记录（2026-12-25）：用户选择方案 A；规则已写入 `docs/standards/testing.md`、`docs/standards/rust.md`、`docs/rules/README.md` 与 `AGENTS.md`。存量内联测试暂不回迁。

## 2. 工作区与 Crate 边界

- 依赖方向固定：`protocol`（纯 DTO/Schema）→ `domain`（纯逻辑/接口）→ `application`（编排）→ `infrastructure`（IO/ORM/HTTP/进程）→ 组合根/二进制。
- 生产 crate 保持小依赖面；重依赖（ORM、HTTP、REQ）只允许出现在基础设施 crate 或通过 feature 显式开启。
- 公开 API 最小化：默认私有，跨模块用 `pub(crate)`；对外 `pub` 必须写文档并纳入 semver 检查。
- 每个 crate 拥有唯一职责与 `lib.rs` 顶层文档；`mod.rs` 只做导出与装配。

## 3. 类型安全与 API 设计

- 领域 ID 使用 newtype（`SessionId`、`RunId`）替代裸 `String`，但协议 DTO 边界保持字符串以兼容 Schema。
- 枚举表达有限状态；禁止魔法字符串/数字，配置全部类型化并校验。
- 可扩展公开枚举标记 `#[non_exhaustive]`；关键返回值标记 `#[must_use]`；sealed trait 防止下游误实现。
- 错误分层：领域/端口用 `thiserror` 窄错误；组合根/CLI 用 `anyhow` 或用户可读映射；禁止用 `String` 充当稳定错误码。
- 公开函数返回 `Result` 时文档说明失败语义；不把内部错误类型（ORM/HTTP）泄漏到领域接口。

## 4. 异步、并发与取消

- 领域与纯算法保持同步；只有 IO/编排层使用 async。
- 所有长任务接受 `CancelToken` + 显式超时/Deadline；等待点可取消。
- 使用有界 channel 与背压；`tokio::spawn` 必须有归属、命名与生命周期收尾，测试中不遗留孤儿任务。
- 不在 `.await` 间持有 `std::sync::Mutex` 守卫；共享状态优先消息传递/actor；需要锁时明确锁序并避免嵌套。
- CPU 密集或阻塞 IO 使用 `spawn_blocking` 并设并发上限。

## 5. Unsafe、FFI 与平台边界

- 普通 crate `#![forbid(unsafe_code)]`；unsafe/FFI 仅允许在独立适配 crate，必须有 `// SAFETY:` 证明、Miri/平台测试与 ADR。
- Windows/Unix 差异封装在独立模块并共享同一 Port 契约测试。

## 6. 依赖与供应链治理

- 依赖统一在 workspace `Cargo.toml` 管理并锁定版本；新增依赖需说明用途、许可证、维护活跃度与替代方案。
- **已确认（2026-12-25）：优先复用原则**——通用协议、SDK、传输、解析、CLI/TUI、UI 等能力必须先评估官方或高 star、活跃维护、许可证兼容的 crate/工具包，能复用不自研；确需自研必须留调研记录/ADR。规则已写入 `docs/rules/README.md`、`AGENTS.md` 与 `docs/standards/rust.md`；示例：MCP 采用官方 `rmcp` 3.17.0。
- 后续按 CI 建设阶段引入 `cargo-deny`（许可证/漏洞/重复版本）、`cargo-audit`、`cargo-machete`（未使用依赖）；可选 `cargo-vet`（已确认暂缓，不作为当前门禁）。
- 镜像源固定（本地开发使用 RsProxy，见 `.cargo/config.toml`；GitHub 托管 CI 运行器在 workflow 中显式切回 crates.io 直连并设置 `CARGO_NET_RETRY`/`CARGO_HTTP_TIMEOUT`，避免海外访问镜像超时/504 导致 clippy 下载失败）；升级依赖单独 PR 并跑全量回归与基准。

## 7. 质量门禁与工具链

- `cargo fmt --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`、`cargo doc --no-deps`（含 broken intra-doc links）。
- 已确认暂缓（2026-12-25）：`cargo-nextest`、`cargo-deny`、`cargo-llvm-cov`、`cargo-semver-checks`、`criterion` 暂不引入门禁；后续按团队与发布节奏评估。
- 敏感 crate 运行 Miri；并发/事务路径跑 loom 或确定性调度测试（按成本评估）。
- 三平台 CI（Windows/macOS/Linux）必过；性能基线回归超阈值阻断发布。

## 8. 可观测性与运行安全

- 统一 `TelemetrySink`（后续接 OTel）与 `tracing` 结构化字段；span 带 `session_id`/`turn_id`/`tool`/`model` 等关联标识。
- 日志/事件/错误强制脱敏；Secret 类型 `Debug` 输出 `<redacted>`。
- 关键路径（Provider、工具、MCP、审批）必须有超时、取消、错误分类与指标。

## 9. 文档与评审

- 公共接口/持久化/协议/安全边界变更必须 ADR；关键设计对比 `references/` 主流项目。
- 每个模块 `//!` 说明职责、不变量与失败语义；公开 API 强制 `missing_docs`。
- 评审清单覆盖：边界依赖、错误分类、取消/超时、并发与锁序、幂等/恢复、脱敏、测试归属与可复现性。

## 10. 已确认决策与后续议题

已确认（2026-12-25）：

1. 测试组织采用方案 A（`tests/` + `src/testing/` + `oc-testkit`），已写入 `docs/standards/testing.md`。
2. 暂不引入 `cargo-nextest`/`cargo-deny`/`cargo-llvm-cov`/`cargo-semver-checks`/`criterion` 作为 CI 门禁，后续按需要再评估。
3. MCP 同时支持 Legacy（≤2025-11-25）与 Stateless（2026-07-28）双代协议；实现复用官方 `rmcp` 3.17.0，弃用自研协议/传输栈，见 `docs/research/20261225-mcp-dual-era.md`。
4. 优先复用官方/高 star 开源 SDK、crate 与工具包，已写入 `docs/rules/README.md`、`AGENTS.md` 与 `docs/standards/rust.md`。

后续议题（尚未确认，不阻塞当前实施）：

1. 公开 API 是否全面采用 newtype ID 与 `#[non_exhaustive]`，并在协议边界做显式转换。
2. 是否接受“重依赖只允许出现在基础设施层或独立 crate”的硬约束（包括后续桌面/TUI 客户端 workspace 分层）。
3. 是否将上述条目拆分为更多独立规范（如 `ci-and-supply-chain.md`）。
