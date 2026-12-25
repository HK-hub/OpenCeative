# 测试规范

## 测试金字塔

- **单元测试**：纯状态机、协议编解码、规则匹配、Provider 事件归一化、存储映射。
- **集成测试**：SQLite 迁移/WAL、IPC 往返、控制器租约、事件游标补发、MCP 子进程、Provider 录制响应。
- **端到端测试**：Electron 启动、preload 隔离、Core 启动/附着、审批交互、崩溃恢复。
- **跨平台冒烟**：Windows、macOS、Linux 构建与最小启动路径。

## 必备用例

- `AgentRun`：正常工具循环、并行/乱序结果、重复 ticket、预算耗尽、取消、序列化恢复。
- 协议：未知版本、非法 JSON、取消竞态、断线补发、慢消费者、破坏性兼容测试。
- 权限：allow/ask/deny 优先级、命令前缀规则、路径越界、无沙箱提示。
- 存储：迁移幂等、事务回滚、乐观并发冲突、重启后恢复、压缩后原始历史不变。
- 结构版本：内部快照/状态缺少必填字段、未知版本、旧多版本数据库均必须被明确拒绝，不测试旧格式兼容路径。
- Electron：Renderer 无 Node、preload 白名单、CSP、任意导航被阻止。

## 测试原则

- 测试不依赖真实模型 API；使用录制响应、mock provider 与确定性时钟。
- 失败用例必须断言错误类别与可恢复性，不只断言“返回 Err”。
- 异步/并发测试使用屏障、通道与显式同步，不使用固定 sleep。
- 新测试优先放在最接近行为的层级；只有跨进程/安全边界才上端到端测试。
- 禁止用降低覆盖率阈值、跳过测试或放宽断言来掩盖回归。

## 测试代码组织（强制）

测试代码必须按 crate / 目录 / 模块集中组织，禁止在每个生产 `.rs` 文件底部内嵌大段 `#[cfg(test)] mod tests`，不允许测试代码体量长期大于所在生产模块。

- **集成 / 契约 / 端到端测试**统一放入各 crate 的 `tests/<domain>.rs`（例如 `persistence_ddd.rs`、`harness_pipeline.rs`、`mcp_client.rs`），或独立的 `*-tests` 测试 crate；一个文件对应一个明确领域，公共 fixture、Builder、Fake、断言辅助放到 `tests/common/` 或独立的 `oc-testkit` 共享测试 crate。
- **白盒单元测试**（需要访问 crate 内部类型）统一放入 `src/testing/` 模块树，在 `lib.rs` 以 `#[cfg(test)] mod testing;` 引入，下面按领域拆分子模块（如 `testing/policy.rs`、`testing/compaction.rs`）；生产模块本身保持干净。
- **允许例外**：单文件内仅允许保留覆盖该文件私有极小纯函数不变量的小测试（不超过 1 个、无复杂 fixture）；一旦需要多个场景或共享夹具，必须移动到 `tests/` 或 `src/testing/`。
- 测试辅助代码必须复用于 testkit/`tests/common`，禁止在多个文件中复制粘贴 mock、临时目录与 fixture 构造逻辑。
- 测试命名表达行为与约束（如 `sandboxed_config_fails_closed_for_tool_execution`），不按内部函数名命名；测试代码同样遵守中文注释、常量抽取与 `-D warnings`。
- 存量已散落在各模块内的内联测试暂不强制回迁，但新增模块或大改模块必须遵守本规则；迁移时优先按领域聚合，而不是机械搬运。
