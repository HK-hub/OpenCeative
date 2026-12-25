# 协议与兼容规范

> 本规范只约束对外 JSON-RPC/ACP/MCP 等协议边界；Core 内部 Rust 类型、数据库、快照与配置结构不做任何旧方案兼容（见 `docs/standards/rust.md` 与 `docs/standards/sqlite.md`）。

## 事实源与生成

- `oc-protocol` 的 Rust 类型是唯一事实源；`schemars` 导出 JSON Schema，再由脚本生成 TypeScript 类型。
- `packages/protocol/schema/protocol.schema.json` 与 `packages/protocol/src/generated/types.ts` 为生成物，禁止手改。
- CI 必须重新生成并检查 diff；任何漂移都视为失败。

## JSON-RPC 约定

- 使用 JSON-RPC 2.0；第一方传输使用换行分隔 JSON，不接受未转义换行与多帧粘包歧义。
- 每个请求必须有稳定 `method`、类型化 `params` 与可关联 `id`；通知不携带 `id`。
- 握手 `initialize` 必须协商协议版本、客户端信息与能力；不兼容版本直接拒绝并返回可读错误。
- 请求取消、超时、退避与重试属于协议语义的一部分，必须在接口中显式表达。

## 演进规则

- 开发期（正式稳定前）不保留双协议/旧字段兼容分支：破坏性变更直接提升 `PROTOCOL_VERSION`、更新 schema 与生成物并删除旧实现；稳定发布后新增可选字段属于兼容变更，删除字段、改变语义、收紧/放宽枚举必须提升协议版本或新增方法。
- 不得复用已废弃方法名表达新语义；稳定发布后废弃先标记并保留至少一个兼容周期，开发期直接删除旧方法/旧字段。
- 事件有单调递增 ID/序号；重连从客户端游标补发，无法补发时返回“需重新快照”的明确信号。
- `event.subscribe` 的慢消费者不得拖垮 Core；允许在明确水位后断开并要求客户端重同步。
- ACP 适配器只能映射公开协议，不得把 ACP 类型泄漏进 Core 领域模型。
