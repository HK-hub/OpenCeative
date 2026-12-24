# Rust Crates

当前已落地的 Rust workspace 成员：

| crate | 职责 |
|---|---|
| `oc-protocol` | JSON-RPC 信封、协议 DTO、schema 生成；依赖图叶子 |
| `oc-agent` | 无 IO、可序列化、可恢复的 `AgentRun` 状态机与 `AgentSettings` |
| `oc-plugin-api` | 编译期插件、钩子阶段、拓扑排序与能力包契约 |
| `oc-core` | SQLite 单写者 actor、会话/controller/事件、RPC 与本地 IPC |
| `oc-client` | Windows 命名管道 / Unix socket 的顺序 JSON-RPC 客户端 |
| `oc-cli` | `opencreative-core serve` 入口 |
| `xtask` | schema 生成/漂移检查与统一 `check` |

第一方能力包位于 `plugins/oc-plugin-code`。依赖方向：`oc-protocol` → `oc-agent` → `oc-core` → `oc-cli`；`oc-plugin-api` 只依赖协议；`oc-client` 只依赖协议。

任何实际 crate 在创建时必须同时加入 workspace lint、依赖边界检查与对应测试，不得先写业务再补规范。
