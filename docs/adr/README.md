# Architecture Decision Records

所有影响架构、公共接口、依赖方向、持久化不变量、安全边界或运行时的决策都记录在 ADR 中。

- 编号单调递增：`NNNN-短标题.md`。
- 状态：`提议`、`接受`、`取代`、`废弃`。
- 新决策不得静默修改已接受 ADR；通过新 ADR 声明取代关系。
- 文件名使用中文短标题也可以，但必须保持可排序与稳定链接。

模板见 `0000-template.md`。v3 总体决策入口见 `0001-v3-baseline.md`。

| 编号 | 标题 | 状态 |
|---|---|---|
| 0001 | v3 基线 | 已接受 |
| 0002 | 前端 shadcn/ui | 已接受 |
| 0003 | SeaORM + DDD 持久化 | 已接受 |
| 0004 | 沙箱内核原语与 microVM 的 unsafe/FFI 边界 | 已接受 |
| 0005 | 子代理子会话模型与后台完成通知投递 | 已接受 |
| 0006 | 持久化 Cron 定时任务调度、注入 turn 与 worker 生命周期 | 已接受 |
| 0007 | SQLite 持久 Agent Teams、邮箱投递与多轮 teammate worker | 已接受 |
| 0008 | 结构化团队协议（消息优先级、shutdown/plan 握手与审批冒泡） | 提议（待用户验收） |
| 0009 | 自治任务认领（owner、revision CAS 与 teammate 空闲自动认领） | 提议（待用户验收） |
| 0010 | 任务级 Git worktree 隔离与 AgentLoop cwd 覆盖 | 已接受 |
| 0011 | MCP 动态目录（订阅/自动刷新）与资源/提示词适配 | 已接受 |
| 0012 | 后台任务 SQLite 持久化与完成自动回灌 | 已接受 |
| 0013 | s20 综合 Agent Turn（四阶段 Hook、Turn Packet 与 Stop 有界续跑） | 已接受 |
| 0014 | Outbox Dispatcher 与配置变更通知 | 已接受 |
| 0015 | OS 系统凭据库适配（Keyring Credential Provider） | 已接受 |
| 0016 | 配置热加载到运行中 Harness | 已接受 |
| 0017 | Harness 错误恢复子系统（s11） | 已接受 |
| 0018 | H5 UnitOfWork 跨仓储事务与 SessionSummary 事件投影 | 已接受 |
| 0019 | H6 OpenTelemetry TelemetrySink 适配器 | 已接受 |
| 0020 | H6 EvalRunner 评测运行器 | 已接受 |
| 0021 | H6 测试支撑 oc-testkit 与故障注入矩阵 | 已接受 |
| 0022 | H6 性能/并发基准与 SLO 回归阈值 | 已接受 |
| 0023 | 核心 Harness 运行时统一、会话作用域与事件流升级 | 已接受 |
| 0024 | Harness P1 能力补齐（工具、压缩、子代理、恢复与任务后台） | 已接受 |
| 0025 | Harness P2 能力补齐（流式、Provider 多模态/搜索、记忆、Hook/审批/Skill、Worktree、MCP） | 已接受 |
| 0026 | AskUserQuestion 工具与系统提示词分节装配 | 已接受 |
| 0027 | Harness 工具能力对齐、溢出闭环与命令护栏加固（Wave 1） | 已接受 |
| 0028 | Harness Wave 2：旧工具结果裁剪、长期记忆搜索与 Skill 扩展字段 | 已接受 |
| 0029 | 工具发现（`tool_search`）与技能发现（`skill_search`） | 已接受 |
| 0030 | 会话目标（Goal）子系统与自动续跑 | 已接受 |
| 0031 | Harness 运行时差距补齐（工具拒绝、空响应恢复、全局指令、配置深度覆盖） | 已接受 |
| 0032 | 会话分叉（`session.fork`） | 已接受 |
| 0033 | Cron 暂停/恢复与工具结果事件原子性 | 已接受 |
| 0034 | Web 搜索 Provider 冷却与同源重试 | 已接受 |
| 0035 | 子目录指令按需动态加载 | 已接受 |
| 0036 | 服务端剩余能力补齐批次（Eval trials/judge、Goal 预算与 judge、后台补投、运行时租约、MCP Elicitation、OTLP headers、数据库备份） | 已接受 |
| 0037 | 子代理模型解析与显式模型锁定 | 已接受（2026-12-30，已实施） |
| 0038 | 会话检查点、工作区快照与回滚 | 已接受（2026-12-30，已实施） |
| 0039 | 持久化会话消息队列与 Steer 引导 | 已接受（2026-12-30，已实施） |
| 0040 | 会话分叉完整化 | 已接受（2026-12-30，已实施，部分取代 ADR-0032） |
| 0041 | Hook 事件总线补齐与参数级工具并发安全 | 已接受（2026-12-31，已实施） |
| 0042 | Harness 配置抽取与 Hook 事件补齐 | 已接受（2026-12-31，已实施） |
| 0043 | AgentLoop 编排与 Harness 一体化 | 已接受（2026-12-31，已实施） |
| 0044 | Harness 能力补齐（多模态工具结果、子代理续聊、MCP OAuth、外层策略总线、microVM） | 已接受（2026-12-31，已实施） |
| 0045 | 多模态提示词输入解析（`@文件` / `/命令` / `$Skill` / 附件） | 已接受（2026-12-31，已实施） |
| 0046 | AgentLoop 逻辑 Step 执行脊柱与步骤级快照 | 已接受（2026-12-31，已实施） |
| 0047 | 统一 SessionRunner 与持久化 Doorbell | 已接受（2026-12-31，已实施） |
| 0048 | AgentLoop Hook 瀑布与步骤/请求生命周期扩展点 | 已接受（2026-12-31，已实施） |
| 0049 | 子代理 Worktree 隔离（`isolation: worktree`） | 已接受（2026-12-31，已实施） |
| 0050 | 流式工具执行（Streaming Tool Execution） | 已接受（2026-12-31） |
| 0051 | 后台异步压缩（Background Async Compaction） | 已接受（2026-12-31） |
| 0052 | 事件溯源会话日志（Session Log）与 deriveMessages | 已接受（2026-12-31） |
| 0053 | 大模型流式输出与尝试复位（StreamReset） | 已接受（2026-12-31） |
| 0054 | 服务端长尾能力补齐（第一批） | 已接受（2027-01-01，已实施） |
| 0055 | 持久终端、ACP/Sidecar、事件触发与性能基准 | 已接受（2027-01-01，已实施） |
