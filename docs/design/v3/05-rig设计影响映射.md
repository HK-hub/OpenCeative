# rig 设计影响映射

> rig 在本文件中仅作为设计参考。OpenCreative 不复制其源代码，不依赖其 crate，也不引入 Bevy ECS。所有类型、错误模型、协议与实现均由本项目独立完成。

## 1. 吸收的设计

| rig 设计 | 吸收方式 | OpenCreative 落点 |
|---|---|---|
| `AgentRun` 无 IO、可序列化状态机 | 用纯 Rust 枚举/状态迁移表达步骤与预算，driver 执行 IO | `oc-agent` |
| `next_step()` 返回 `CallModel` / `CallTools` / `Done` | 作为 Core 与执行器的显式步骤契约 | `oc-agent`、`oc-core` |
| 外部回答工具调用的 ticket 协议 | 单次 ticket 绑定 run、位置、工具与参数摘要，审批/宿主工具复用 | `oc-protocol`、`oc-core` |
| 模型目录与 wire protocol 分离 | `openai_chat`/`openai_responses`/`anthropic_messages` + 声明式 catalog | `oc-core` provider |
| 会话 lineage 与工具结果配对 | 消息树、fork、工具调用/结果关联作为持久化模型 | `oc-protocol`、SQLite |
| 追加时的乐观并发守卫 | 会话/事件版本校验，冲突显式失败而非覆盖 | `oc-core` storage |
| 录制与回放（cassette）思路 | 用 fixture/录制响应做确定性 Provider/MCP 集成测试 | 测试基础设施 |
| 编译期插件边界与阶段/钩子 | 第一方 crate 通过 trait 注册，显式阶段顺序 | `oc-plugin-api`、`oc-core` |

## 2. 明确不吸收

| rig 设计 | 不吸收原因 |
|---|---|
| Bevy ECS / `rig-ecs` 内核 | 学习成本、调度与序列化复杂度超出问题域；插件注册表足够 |
| 游戏引擎式 system/stage 运行时 | 与本地 Agent 的单写者、事件日志模型不匹配 |
| 动态 ABI/运行时热更新插件 | Rust 跨平台 ABI 不稳定；第三方扩展走 MCP/ACP |
| 把会话存储所有权内嵌在 Agent | SQLite 是唯一事实源，存储由 Core 显式管理 |
| 媒体/语音/向量库/本地推理全家桶 | 不属于首个 code 切片，避免过度设计 |
| 任何源代码复制或直接依赖 | 规避版本/许可证耦合，保留独立演进权 |

## 3. 落地检查

- `oc-agent` 不依赖网络、文件、数据库或 Tokio IO。
- `AgentRun` 的序列化与恢复有属性/确定性测试。
- 工具 ticket 不能重复使用，错误 ticket 不会触发执行。
- Provider 目录与 adapter 无“每厂商一个 if/else”。
- 所有插件阶段顺序显式且有环检测/启动校验。
