# OpenCreative Agent 规则

本文件是 OpenCreative 仓库最高优先级、对全部目录生效的强制规则。Codex 读取从仓库根到当前目录的 `AGENTS.md`；Claude Code 读取 `CLAUDE.md`、`AGENTS.md` 与 `.claude/rules/`。更深目录的 `AGENTS.md` 在冲突时优先，但不得放宽本文件的安全、测试、注释与依赖底线。

## 1. 架构与依赖方向

1. 必须遵守模块化单体与端口适配器架构：协议边界、运行时边界、扩展边界不得被绕过。
2. 依赖方向固定为 `oc-protocol <- oc-agent <- oc-core <- oc-cli`、`oc-protocol <- oc-plugin-api <- oc-core`、`oc-protocol <- oc-client`。禁止循环依赖，禁止用临时 re-export 掩盖错误方向。
3. `oc-protocol` 只放协议、事件、DTO、JSON-RPC 与 schema 定义；禁止依赖 Core、Agent、Tokio、SQLite、UI。
4. `oc-agent` 必须保持纯状态机、无 IO、可序列化、可恢复；禁止网络、文件、数据库、时钟读取、进程与随机源。
5. `oc-plugin-api` 只定义插件、阶段、钩子、能力包契约；禁止依赖 `oc-core`。
6. `oc-core` 是唯一组合根与唯一允许持有 IO 适配器的 crate；网络、文件、SQLite、Tokio IO、MCP、插件宿主只能在 `oc-core` 或显式基础设施适配层出现。
7. `oc-client` 只能依赖 `oc-protocol`；禁止理解 SQLite、会话内部状态或 UI。
8. 前端 `packages/protocol` 不依赖 UI；`packages/ui` 不依赖业务协议或应用代码；`apps/desktop` 是薄客户端，Renderer 禁止直接访问文件系统、进程、Core socket 或 Node 内置模块。
9. 修改依赖方向、公共协议、持久化不变量、权限/沙箱模型、运行时或跨进程边界前，必须先写 ADR；跨多个 crate/package 的演进先写 RFC。
10. 禁止引入 Bevy ECS；禁止复制 `rig` 或任何第三方源码；只吸收设计模式并用本项目类型重新实现。

## 2. 模块、目录与组件粒度（强制）

1. 每个组件、工具、算法、适配器、处理器必须独立成文件或目录，并只承担一个职责；禁止“上帝文件”。
2. 单个生产 `.rs` 文件不得超过 400 行（目标 ≤ 300 行）；单个测试文件不得超过 500 行。超限必须在继续修改前拆分为目录模块，`mod.rs` 只做模块说明、`mod` 声明与 re-export。
3. 单个函数/方法体（不含签名与文档注释）不得超过 50 行；控制流嵌套不得超过 4 层；参数不得超过 5 个，超出必须改为请求/配置结构体。超限必须抽取私有辅助函数或类型。
4. 一个 `.rs` 文件只能包含一个主要组件、算法或适配器；禁止在同一文件混放多个内置工具、多个 Provider 协议实现、多个独立算法或多个不相关处理器。
5. 内置工具按**功能类别**组织：`crates/oc-core/src/harness/tools/<category>/` 下按“一工具一文件”放具体实现（如 `tasks/{create,get,update,list}.rs`、`memory/{remember,forget}.rs`、`web/{fetch,search}.rs`），类别入口 `mod.rs` 只做模块声明与 re-export；只有一个工具的类别可用 `tools/<tool>/mod.rs`。共享辅助只能放 `tools/support/`；新工具必须在 `tools/registry.rs` 注册。禁止把同一类别的多个工具各自提升为 `tools/` 顶层目录，也禁止把多个工具塞回同一个文件。
6. 所有 Harness 组件必须按领域建目录，例如 `harness/provider/`、`harness/policy/`、`harness/driver/`、`harness/execution/`、`harness/compaction/`、`harness/mcp/`、`harness/search/`、`harness/tool_executor/`；目录内按职责拆分为 `mod.rs`（导出/装配）、`ports.rs`/`types.rs`（契约与 DTO）、具体实现或算法文件。
7. 组合根只负责装配与注入；具体适配器与算法不得被上层直接实例化或跨层引用。
8. 新增模块优先使用目录 + `mod.rs`；禁止为省事把多个子组件塞进单文件。存量超限文件必须在下次修改时拆分到限值内，禁止新增超限文件。
9. 目录与文件命名使用 `snake_case`；Rust 模块名与公开 API 使用英文；禁止用无意义缩写或 `misc`/`utils` 大杂烩模块。
10. Core 的非 Harness 模块同样必须目录化并按职责拆分：`config_system/`（constants/types/ports/validator/service/resolver）、`runtime_config/`（types/readers/resolver）、`rpc/`（state/service/response/handlers/*）、`infrastructure/persistence/`（`database.rs`、`entities/` 按表、`mappers/` 按聚合、`migrations/` 单一基线+种子、`repositories/` 按聚合）；`oc-protocol/src/types/` 按协议域拆分；`oc-agent` 拆为 `settings/types/error/state_machine`。
11. 开发阶段禁止任何内部兼容：禁止兼容别名/兼容门面/旧类型名、旧表/旧字段/旧配置键、双读双写与兼容分支；同一概念只允许一个规范名称与定义（例如统一使用 `StateMachineAgentLoop`，禁止 `AgentDriver` 之类的替代名称）。重构必须同步替换全部调用方并删除旧实现，禁止保留“兼容旧调用”的构造器或转发层；旧数据库、旧快照、旧序列化格式由版本校验直接拒绝，不迁移、不回退、不静默反序列化。仅对外协议与外部标准（JSON-RPC 版本协商、MCP 协议代际、OpenAI 兼容端点等）保留规范要求的兼容能力。
12. 拆分出来的文件与目录必须按职责/业务命名，禁止用 `overlay_`、`common_`、`extra`、`misc`、`utils`、`helper` 等泛化前缀或大杂烩名；同一类组件收入领域目录并按具体业务命名（例如 UI 浮层放 `apps/tui/src/ui/modal/{dialog,picker,panel,setting}/`，每文件一个浮层，入口 `mod.rs`/`dispatch.rs` 只做装配与分发；状态侧对应 `apps/tui/src/app/modal/`）。判断标准：仅看文件名就能知道它负责哪个业务对象与哪一项职责，而不是“它是第几份/补丁版/杂项”。

## 3. 接口与抽象（强制）

1. 所有跨组件依赖、外部能力与可替换算法必须定义为 trait/port/strategy；协议 DTO、值对象、常量可保持具体类型。
2. 工具必须实现统一 `Tool` 接口并通过构造器注入端口：文件工具注入 `WorkspaceFs`，检索工具注入 `SearchBackend`，命令工具使用 `ToolContext` 中的 `ExecutionEnvironment`；工具内部禁止直接调用 `std::fs`、`std::process`、全局单例或环境变量读取。
3. Provider、Policy、Approval、ToolExecutor、Compaction、Context、MCP 会话/工厂、Telemetry、Clock、IdGenerator、CredentialProvider、ExecutionEnvironment、SearchBackend、WorkspaceFs 等边界必须是 trait/port；默认实现只能是可替换适配器。
4. 新增 trait 前必须证明存在至少两个实现或明确的测试替身/扩展需求；禁止无意义空 trait。
5. 组合根（`Harness`、`CoreService`、注册表）负责注入具体适配器；领域与应用层只依赖接口，禁止向下转型或直接构造基础设施类型。
6. 测试必须能通过注入 Fake/替身替代文件系统、搜索、Provider、执行环境、时钟与存储；禁止让单元/集成测试依赖真实外部网络、真实 MCP 或本机必须存在的工具二进制。
7. 公开类型默认不可变、字段私有并提供构造函数/访问器；协议 DTO 为序列化可按需公开字段；可扩展公开枚举标记 `#[non_exhaustive]`，关键返回值标记 `#[must_use]`。

## 4. Rust 编码与错误处理

1. 使用仓库固定工具链与 Rust 2024 edition；所有代码必须通过 `rustfmt` 与 `cargo clippy --workspace --all-targets -- -D warnings`。
2. 普通 crate 必须 `#![forbid(unsafe_code)]`；平台 unsafe 仅允许在经 ADR 批准的独立适配 crate，并附 `// SAFETY:` 证明、Miri 与平台测试。当前唯一批准例外是 `crates/oc-sandbox-native`（ADR-0004：Landlock/seccomp、Windows AppContainer/Job Object、microVM 的 API 与 vsock FFI）；其它 crate 新增 `unsafe` 必须另立 ADR，且不得放宽本条其余约束。
3. 库代码必须返回 `thiserror` 窄错误；边界层再转换为用户可读错误；禁止无上下文 `unwrap()`/`expect()`/`panic!`，测试代码除外。
4. 错误信息必须可诊断但不泄密：禁止包含 Secret、Token、Authorization header、Cookie、完整环境变量或用户私密内容。
5. 异步代码禁止跨 `.await` 持有 `std::sync::Mutex` 守卫；禁止阻塞 Tokio 工作线程，CPU/阻塞 IO 使用 `spawn_blocking`。
6. 所有长任务必须接受取消令牌并设置显式超时/截止时间；等待点必须可取消；并发使用有界队列与背压。
7. 每次 `tokio::spawn` 必须有明确归属、命名/日志上下文、错误处理与生命周期收尾；测试中禁止遗留孤儿任务。
8. 共享状态优先消息传递/actor；必须用锁时明确锁序并禁止嵌套锁与全局可变单例。
9. 公开 API 必须最小化；跨模块优先 `pub(crate)`；公开类型、trait、函数、字段、枚举变体必须有 `///` 文档。

## 5. 注释与文档（强制）

1. 文档、ADR、规则、代码注释与提交信息统一使用中文；代码标识符与公开 API 使用英文。
2. 每个 crate/模块必须用 `//!` 说明职责、边界、关键不变量与失败语义；`mod.rs` 必须说明该目录装配的组件。
3. 所有公开 API 必须有 `///` 文档，说明用途、输入输出、错误/失败条件、副作用、顺序/并发/持久化/安全约束；`missing_docs` 与 `cargo doc --no-deps` 不得出现缺失或断链。
4. 状态机迁移、重试/退避/预算、并发/锁序/事务、幂等、协议兼容、迁移、权限/脱敏/防注入、平台差异、性能敏感路径必须有块级中文注释解释 Why 与不变量。
5. 禁止逐行复述代码的噪声注释、注释掉的旧代码、与实现矛盾的过期注释；修改行为必须同步修改注释与文档。
6. 禁止用 `TODO`/`FIXME` 记录未跟踪的长期债务；必须关联任务编号并说明完成条件。
7. 测试名称必须描述行为与预期；复杂 fixture、时钟、并发屏障与不变量必须注释目的。

## 6. 常量、配置与 Agent Settings（强制）

1. 禁止在生产代码散落魔法字符串与魔法数字：协议方法/能力/事件/错误码/工具名/插件或模式 ID/header/key 名必须用 `const`、枚举或 newtype，仅定义一次。
2. 超时、重试、分页、并发、上限、预算、阈值、默认模型/Provider 参数必须进入带类型、默认值、单位、校验、可序列化的配置结构；无效配置必须在启动/创建时失败，不静默修正。
3. 配置必须有明确作用域与优先级（系统默认 < 用户 < 项目 < 会话/Agent），解析结果向下游传递；禁止读取全局可变单例。
4. 可调配置必须进入数据库配置中心（`config_definitions/config_values/config_history`），支持 CLI/GUI/Agent Settings 覆盖；禁止只写在代码常量里。
5. 常量名使用 `SCREAMING_SNAKE_CASE`，必须体现单位与语义（如 `_MS`、`_BYTES`、`MAX_`）；禁止同一默认值在多处硬编码。
6. 密钥、Token、凭据明文禁止进入普通配置、SQLite、日志、错误、测试快照或提交；只能保存 `credential:` 引用。

## 7. 数据库、SeaORM 与 DDD（强制）

1. SQLite 是本地唯一真相源；启用 WAL、外键与 `busy_timeout`，连接池 `max_connections(1)` 保持单写者串行写语义。
2. 所有数据库访问必须使用 SeaORM 2 实体、ActiveModel 与查询构建器；严格 DDD 分层：`domain/repositories.rs` 定义端口与 `Repositories`，`domain/models.rs` 定义值对象，`infrastructure/persistence/entities/` 按表定义实体，`infrastructure/persistence/mappers/` 按聚合做实体↔领域转换与 JSON/时间/枚举映射，`infrastructure/persistence/repositories/` 按聚合实现仓储与事务，`infrastructure/persistence/migrations/` 在正式稳定前只维护单一 `baseline` 基线与按领域拆分的 `seeds/`；应用层直接依赖 `Repositories` 端口，禁止再建 `Store` 之类兼容门面。
3. 禁止在仓储实现之外手写 SQL 或直接引用 `sea_orm`/`sqlx` 类型；仓储接口禁止泄漏 ORM 类型。
4. 正式稳定前（0.x）采用单一 `baseline` 基线（内部标记版本恒为 1），允许破坏性滚动更新，不保留 v2+ 增量迁移、不提供旧库兼容；检测到旧多版本数据库必须明确拒绝并提示删除重建。正式稳定后迁移必须使用 sea-query DDL Builder 向前追加，已发布迁移禁止修改；破坏性变更必须走 ADR 并提供备份/导出/恢复说明。
5. 多语句写操作必须在 Repository 内同一事务完成；配置写入必须与 `config_history`、`outbox_events` 原子提交；压缩记录与 `ContextCompacted` 事件原子提交。
6. 消息、工具调用、审批、压缩、审计事件只追加不改写；修正必须追加补偿事件。表名/列名使用 `snake_case`；时间使用 UTC Unix 毫秒。
7. 新增表必须同时提供实体、Mapper、仓储接口与实现、baseline 表结构/种子更新、仓储契约测试与全新库建库测试；必须覆盖旧多版本数据库拒绝；正式稳定后每个迁移必须有升级测试；涉及恢复语义必须覆盖进程重启与 WAL 恢复。

## 8. 协议与兼容（强制）

> 本节兼容仅指对外协议与外部标准；内部 Rust 类型、数据库、快照与配置结构执行第 2 节第 11 条，不做任何旧方案兼容。

1. `oc-protocol` 的 Rust 类型是协议唯一事实源；JSON Schema 与 TypeScript 类型由 `cargo xtask schema` 生成，生成物禁止手改；schema 漂移检查必须通过。
2. 第一方传输使用 JSON-RPC 2.0 + 换行分隔 JSON；每个请求必须有稳定 `method`、类型化 `params`、可关联 `id`；通知不携带 `id`。
3. `initialize` 必须协商协议版本、客户端信息与能力；不兼容版本必须拒绝并返回可读错误；禁止拒绝后静默降级。
4. 请求取消、超时、退避与重试必须作为协议语义显式表达；事件必须有单调递增序号；重连从游标补发，无法补发必须返回“需重新快照”信号。
5. 开发阶段不保留双协议/旧字段兼容分支：0.x 开发期尚未进行任何生产发布，`PROTOCOL_VERSION` 固定为 `0.1.0`，破坏性协议变更直接更新 schema、生成物与全部调用方并删除旧实现，禁止递增版本号（历史 research/ADR 中的日期型协议版本属于旧记录，以 `0.1.0` 为唯一现行值）；首次正式发布并冻结协议后，新增可选字段属于兼容变更，删除字段、改变语义、收紧/放宽枚举必须按版本演进规则提升协议版本或新增方法，废弃先标记并保留至少一个兼容周期。
6. 慢消费者不得拖垮 Core；允许在明确水位后断开并要求重同步。ACP/MCP 适配器不得把外部协议类型泄漏进 Core 领域模型。

## 9. 技术设计门禁、全量 Agent 调研、网络检索与理论基础（强制）

1. **强制触发范围**：新增或修改任何模块、组件、工具、算法、逻辑、架构、协议、数据模型、存储、依赖/SDK/工具包、技能/插件/钩子、UI/TUI/桌面方案、构建发布设施或跨模块机制前，都必须完成本节调研与方案流程。Harness 组件还必须确认 `docs/design/harness/` 对应方案已由用户审核通过；未审核前代码冻结。仅无行为变化的机械重构、格式化或 ADR 已明确锁定的纯实现细节可简化流程，但仍必须核对现行 ADR、规则与参考项目事实。
2. **本地参考项目全量覆盖**：任何技术落地前，必须遍历调研 `references/` 下全部参考 Agent 项目（当前包括 aider、claude-code、cline、codex、crush、deepseek-harness、gemini-cli、grok-build、minimax-code、openclaude、opencode、openhands、pi、qwen-code、rig）；确实不相关的项目必须在调研记录中逐项列明排除原因，不得静默跳过。对每个相关项目必须记录：仓库与提交号、模块/文件证据路径、内部设计方案、设计模式、核心算法与数据结构、依赖 crate/SDK/工具与版本、错误/取消/恢复处理、测试方式、可借鉴项与不适用项。
3. **实施前必须网络检索外部方案**：禁止只依赖本地 `references/`、旧调研记录或模型记忆。每次技术选型或方案设计前，必须实际执行网络搜索并记录检索词、检索日期、来源 URL、版本/提交/发布日期，覆盖：官方文档/协议规范、高 star 开源仓库源码与 releases、issue/安全公告、主流 Agent 框架与独立实现、工程实践与基准。每次至少对 3 个本地 `references/` 之外的直接相关 Agent 项目做源码/文档级对比，越多越好；候选池按以下顺序列举（顺序仅表示默认精读优先级，不改变权重）：rig-core（本地 `references/rig` 需同时核对最新版本，架构抽象与 Ports/Adapters 主题默认首读）、AgentScope、LangGraph、AutoGen/Microsoft Agent Framework、Semantic Kernel、OpenAI Agents SDK、PydanticAI、Mastra、CrewAI、LlamaIndex、Haystack。所有候选权重相同，必须逐项记录选择或排除理由。
4. **理论基础与前沿论文**：架构、算法、状态机、上下文/压缩/记忆、调度、评测、安全、UI/TUI 交互等设计必须检索相关理论基础、前沿论文、标准与权威工程报告；记录标题、作者/机构、年份、arXiv/DOI/URL，并逐条映射到本项目的设计决策、适用边界与不适用原因。非纯机械改动至少引用 2 个一手理论/标准来源（优先 arXiv、ACM/IEEE、官方规范、厂商工程论文）；纯工程集成至少引用 1 个官方规范或权威工程报告，并在文档中说明不适用的理论维度。
5. **实证复用优先**：技术方案必须优先采用参考 Agent 已生产验证的同类框架、组件、SDK、依赖包、算法与数据方案，其次采用官方 SDK 或高 star、持续维护、许可证兼容且有大规模生产采用证据的开源组件。调研记录必须逐项注明参考项目或外部项目是否采用、版本、用法、证据路径与许可证；参考 Agent 已有成熟实践时，禁止只吸收理念后另写一套同等基础实现，禁止以“依赖太重”“先写 demo”“更可控”为理由跳过成熟方案。
6. **开源组件成熟度对比**：必须给出候选组件矩阵，记录版本、许可证、stars/下载量/生产采用、最近 release/commit、维护活跃度、安全公告、功能覆盖、协议/API 匹配度、测试与文档质量、集成成本、参考 Agent 采用情况。高 star 只用于筛选，不等同于正确性；必须结合生产采用、维护状态与架构适配性判断。候选不足时必须记录检索结果与排除原因，不能宣称“没有成熟方案”而未提供检索证据。
7. **方案完整度**：方案必须包含：目标/非目标、全量参考项目对比（含已检查排除项）、网络检索记录、外部 Agent 框架对比、理论基础/论文映射、参考 Agent 已验证组件对照、开源组件/SDK/工具成熟度对比、目标架构、trait/port 签名、算法/流程、扩展点与配置、并发/取消/恢复、安全、可观测、测试与验收、当前差距与影响范围。自研代码必须限定在领域编排、端口适配或成熟组件确实缺失的边界，并写明替代方案与不可复用证据。
8. **选项确认门禁**：完成调研与方案对比后，必须向用户提供 2～4 个真实可选项、推荐项、代价与风险，并使用选项式 ask-user-question 工具确认；用户未确认前不得开始编码或写死高影响方案。无法使用选项工具时，必须记录无法询问原因并按推荐方案实施，同时写入 `docs/research/`。
9. **实现门禁**：实现必须逐条对应已确认方案与验收标准；发现方案缺陷必须先修订方案并说明影响，禁止代码静默偏离。禁止为赶进度写最小演示、假实现、硬编码 happy path、未经生产验证的玩具组件或缺少取消/错误/恢复/并发/安全测试的残缺实现。
10. **证据与只读约束**：`references/` 是只读参考目录，已被 Git 忽略；禁止修改其工作树、复制其源码、提交其内容或把第三方源码带入产品。调研记录必须使用 `docs/research/YYYYMMDD-主题.md` 与 `docs/research/0000-template.md`，包含全部参考项目提交号、网络检索日志、理论/论文映射、候选组件成熟度矩阵、证据 URL/路径、方案选项、用户确认与不采纳项；调研记录缺失即视为未完成调研，不得开始编码。
11. **项目 Skill 执行**：任何设计/选型、差距对齐与实施任务开始前应加载并执行项目 Skill `technical-selection-research`（位于 `.agents/skills/`、`.claude/skills/`、`.opencode/skills/`，内容保持一致）；Skill 规定“开始前检查与自动提交 → 探查 → 对比 → 自我否定批评 → research → 选项确认 → 对齐设计 → 对齐实施 → 验证自审 → 小步提交”的可执行清单，不替代规则正文。

## 10. 开源组件复用与自研边界（强制）

1. 协议、SDK、传输、序列化、Schema 校验、glob/搜索、SSE、HTTP/HTML 抓取与转换、Token 估算、Retry-After 解析、重试退避、后台任务调度、密钥/凭据库、遥测/OTel、CLI/TUI、UI 等通用能力必须优先复用参考 Agent 已验证的 crate/SDK/工具包；其次复用官方或高 star、持续维护、许可证兼容（MIT/Apache-2.0/BSD 等）的成熟组件；禁止自写协议栈、解析器、渲染器、调度器、密码存储、重试框架等已有成熟实现的基础设施。
2. 新增通用依赖或自研模块前必须执行网络检索并对比候选的官方文档、最新版本/提交、维护活跃度、许可证、stars/下载量/生产采用、安全公告与供应链、版本与协议覆盖、API 抽象匹配度，并把检索日志与选择理由写入 `docs/research/` 或 ADR；禁止用模型记忆替代源码/文档/发布记录核实。
3. 选择顺序：参考 Agent 已验证组件/SDK > 其他官方 SDK > 主流高 star 社区 crate > 轻量自研适配层；自研只保留配置模型、领域编排、错误分类、缓存与 port 适配，禁止重复实现协议帧、握手、传输、解析、匹配、Schema 校验、密钥存储/加密、重试与调度框架、密钥安全能力。新增通用依赖或自研模块前必须提交对比表，说明参考 Agent 是否采用、候选组件、版本、许可证、维护状态、生产使用证据与不选原因；不得以“依赖太重/先写个 demo”为理由跳过成熟方案。
4. 仅在无可用组件、许可证/安全不合规、依赖过重或抽象严重错配时允许自研；必须记录替代方案与风险并通过 ADR。
5. 依赖版本统一在 workspace `Cargo.toml` 固定；升级依赖单独提交并跑全量回归；禁止复制第三方源码进产品。
6. 外部 Agent 框架调研候选池按默认精读优先级列举为 rig-core、AgentScope、LangGraph、AutoGen/Microsoft Agent Framework、Semantic Kernel、OpenAI Agents SDK、PydanticAI、Mastra、CrewAI、LlamaIndex、Haystack；顺序不代表权重，所有候选权重相同。每次至少选择 3 个相关候选做源码/官方文档对比，越多越好。不能只比较本地已有克隆，也不能以旧调研记录替代当次核对。
7. 已落地示例：HTTP/序列化/Schema/CLI/遥测使用参考 Agent 已验证的 `reqwest`、`serde`、`schemars`、`clap`、`tracing`；MCP 使用官方 `rmcp`；JSON Schema 校验使用 `jsonschema`；grep/glob 使用 ripgrep 引擎 `ignore` + `grep-searcher` + `grep-regex`；SSE 使用 `sse-stream`；IPC 行帧使用 `tokio-util` `LinesCodec`；PTY 使用 `portable-pty`、无头终端查询应答使用 `vt100`、PATH 可执行文件发现使用 `which`；Retry-After 日期解析使用 Codex/Rig 已验证的 `httpdate`；Token 估算与缓存使用 `tiktoken-rs` + `lru`（OpenClaude 使用同族 `js-tiktoken`、Cline 使用 `tiktoken`）；Provider 限流使用高 star 的 `governor`、熔断使用 `atomic-circuit-breaker`（参考 Agent 未使用通用熔断 crate，选型理由见调研记录）；长期记忆复用现有 SQLite/SeaORM 存储与 `regex`（已在依赖树中，与 MiniMax Code 同用途）做写入脱敏，排序算法作为领域端口自行实现；密钥包装使用 `secrecy`；数据库按 DDD 采用 SeaORM。参考 Agent 实证清单见 `docs/standards/agent-verified-components.md`。

## 11. 工具、执行与安全（强制）

1. 所有工具必须实现 `Tool` 并通过 `ToolRegistry` 注册；工具调用必须经过统一 `ToolExecutor` 管线：参数解析 → JSON Schema 校验 → 策略/护栏 → 审批 → 执行环境 → 结果治理（截断/Spill）→ 事件/遥测，禁止绕过。
2. 文件工具必须先把路径解析到会话工作区内，拒绝 `..` 逃逸、工作区外绝对路径与符号链接越界；路径安全规则必须集中实现并有失败路径测试。
3. 命令工具禁止通过 shell 解析字符串拼接；必须使用结构化 argv 与统一 `ExecutionEnvironment`；默认拒绝未知或越界副作用。
4. 审批必须绑定会话、run、工具调用、`call_index`、参数摘要、controller epoch 与过期时间；单次使用、不可重放。
5. MCP 工具必须通过 `ToolRegistry` 进入统一管线，默认风险等级与审批策略不得绕过；MCP 输出、模型输出、网页与仓库文件一律视为不可信输入，必须做大小、类型与权限校验。
6. 凭据必须通过 `CredentialProvider` 解析，优先系统凭据库，降级受限文件并在 UI 明示；禁止通过命令行参数、环境变量持久化或 Renderer 传递明文。
7. v1 未提供真实 OS 沙箱时必须在 UI/事件/健康检查中明确标识；配置为沙箱但后端不可用时必须 fail closed，禁止静默回退。
8. 工具调用、审批与执行必须追加审计事件并脱敏；错误与日志不得包含 Secret、Token、Cookie、完整请求头或用户私密内容。

## 12. 安全、本地边界与 Electron（强制）

1. Core 默认只监听本机原生 IPC（Windows 命名管道、Unix domain socket）；回环 WebSocket 必须绑定 `127.0.0.1` 并使用每次启动生成的随机 Token。
2. IPC 端点文件/命名管道权限仅限当前用户；Unix socket 权限 `0600`；禁止其他用户读取。
3. Electron 必须启用 `contextIsolation: true`、`nodeIntegration: false`、`sandbox: true` 与 CSP；preload 只能暴露白名单方法，禁止通用 `invoke(channel, ...args)` 桥。
4. Renderer 禁止访问 `ipcRenderer`、Node 内置模块、文件系统、进程与 Core socket；外部链接在系统浏览器打开，禁止任意导航与新窗口。
5. 生产包禁止远程脚本、明文敏感配置与不可信构建产物；发布产物必须可追溯到提交与构建流水线。
6. 禁止提交密钥、本地数据库、`target/`、`node_modules/`、构建产物、个人 IDE 配置或 `.env`。

## 13. Web 前端：shadcn/ui、主题与国际化（强制）

1. 所有 Web 前端页面、布局、交互控件与状态反馈必须基于 shadcn/ui + Tailwind CSS + Radix primitives；禁止引入 antd、MUI、Chakra、Mantine、Naive UI、Element Plus 或其他替代 UI 框架。
2. 禁止自造 Dialog、Select、Dropdown、Toast、Input、ScrollArea 等 shadcn 基础件；业务页面禁止用裸 `<div>`、原生 `<select>` 或自研交互复制 shadcn 能力。允许的配套仅限 `lucide-react` 图标、`sonner` Toast、`next-themes` 与 shadcn 官方推荐 React 工具。
3. 开发任何页面/组件前必须按顺序检索并在 PR/调研记录中留痕：shadcn 官网 Blocks/Examples/Registry → 可信 shadcn 兼容 registry（如 AI Elements）→ 项目 `packages/ui` → shadcn 官方原子组件组合 → 仅对 Monaco/xterm/PDF/Office/画布等专业引擎引入第三方组件并外用 shadcn 包装。
4. Chat/Conversation、Prompt Input、AI Message、File、Model Select、Session List、Tool/Diff、Approval、Settings、Command Palette 等能力必须优先复用现成组合或 registry 包，禁止从零手写外观与交互。
5. 引入组件必须记录来源 registry、组件名、版本/提交与许可证；保留必要归属声明；对引入组件的最小修改必须可追踪，禁止私下分叉成不可升级版本。
6. 首期必须支持 Light/Dark 主题切换：使用 shadcn `:root` 与 `.dark` CSS variables 和语义 token；禁止页面散落十六进制色值或只适配单一主题的样式；选择本地持久化且首屏无明显闪烁。
7. 首期必须支持 `zh-CN` / `en-US` 切换，默认 `zh-CN`；所有用户可见文案、错误、Toast、审批、工具状态、快捷键说明、aria-label、title 必须通过 i18n key 获取，禁止硬编码用户文案；语言控件使用 shadcn DropdownMenu/Select。
8. 日期、时间、数字、货币与相对时间使用 `Intl.*` 或 i18n 运行时格式化；布局必须容忍英文更长文案与中文标点；业务协议枚举使用英文标识并映射展示文案。
9. 必须保留 shadcn/Radix 的键盘导航、焦点管理、ARIA 语义与关闭行为；图标按钮必须有 `aria-label` 或 Tooltip；颜色不能作为唯一状态表达；高风险操作使用 `AlertDialog`/`Dialog`。
10. 渲染性能：长会话列表虚拟化；流式文本按帧/批次合并；Monaco、xterm、重型 Markdown 高亮按路由/面板懒加载。

## 14. TypeScript 规范（强制）

1. 开启 `strict`、`noUncheckedIndexedAccess`、`exactOptionalPropertyTypes`、`noImplicitOverride`、`noFallthroughCasesInSwitch`；使用 ESM、ESLint flat config 与 Prettier；禁止使用 `any`，边界未知数据先验证再收窄。
2. 跨进程协议类型只能来自 `@opencreative/protocol` 生成文件；生成物禁止手改；外部输入（环境变量、IPC、JSON、HTTP、文件）必须在边界验证。
3. 领域状态使用判别联合，不用多个可选布尔表示互斥状态；导出函数与类型必须有明确返回类型与 JSDoc。
4. 捕获错误必须恢复或附加上下文后抛出；禁止空 `catch`；日志禁止输出密钥/Token/完整环境变量；用户错误使用中文文案与稳定错误码。
5. `packages/protocol` 只依赖协议最小包；`packages/ui` 不依赖业务协议；Renderer 不导入 Node 内置模块；禁止相对路径穿透其他 package 的 `src`。
6. 纯函数与协议映射用 Vitest；UI 行为用 Testing Library/Playwright；异步测试必须等待确定条件，禁止固定 `sleep` 作为同步手段。

## 15. 测试规范（强制）

1. 测试代码必须集中聚合：集成/契约/端到端测试放 `tests/<domain>.rs` 或独立测试 crate；白盒单元测试集中到 `src/testing/` 模块树；公共 fixture/fake 放 `tests/common/` 或 `oc-testkit`。单个测试文件不得超过 500 行；共享夹具超过 500 行必须拆到 `tests/common/<domain>/` 子目录（例如 `tests/common/mcp/{constants,http,mock_session,factories}.rs`），测试场景超过 500 行必须按子域拆为 `tests/<domain>_<scenario>.rs`。
2. 禁止在每个生产 `.rs` 文件底部堆叠大段 `#[cfg(test)] mod tests`；生产文件内只允许保留覆盖该文件私有极小纯函数不变量的小测试（最多 1 个、无复杂 fixture）。
3. 新代码必须附带对应层级测试并覆盖失败路径、取消、超时、权限边界与恢复路径；无法自动验证的规则必须在交付说明中列明。
4. 测试必须确定性：使用屏障、通道、显式信号与可控时钟，禁止固定 `sleep` 同步；禁止依赖真实外部网络、真实凭据、真实 MCP 服务器或本机必须安装的二进制。
5. 禁止通过降低覆盖率阈值、跳过测试或放宽断言掩盖回归；测试命名必须表达行为与约束。
6. 公共协议类型必须有序列化往返测试与 schema 快照/漂移检查。

## 16. Git、提交与完成定义（强制）

1. 采用 trunk-based 开发与小步提交；每个提交/PR 只解决单一问题，禁止混合重构与行为变更。
2. 提交主题必须为 `type(scope): 中文摘要`，类型与 scope 使用英文，正文解释“为什么”；分支名使用英文 kebab-case。
3. 禁止提交密钥、本地数据库、`target/`、`node_modules/`、构建产物、个人 IDE 配置；禁止强制推送覆盖主分支历史。
4. 修改公共契约、依赖方向、持久化不变量或安全模型必须链接 ADR/RFC；依赖升级必须单独提交并跑全量回归。
5. **少量多次提交**：每完成一个功能组件、模块、方案或算法且验证通过后立即 commit；一个提交只包含一个可独立验收的单元，禁止把多个单元、重构与行为变更混在一起；提交前只暂存本单元文件并检查 `git diff --cached`。
6. **开始下一单元前自动提交**：开始任何新功能、组件、模块、方案或算法前必须检查 `git status --short`；如果上一单元已明确完成且验证通过但尚未提交，必须自动提交现有未提交内容后再开始下一单元。若未提交内容不完整、测试失败或归属不明，禁止直接开始新单元，必须先修复到可验证、拆分隔离或报告阻塞；禁止提交不可编译/测试失败的半成品。
7. 提交主题必须为 `type(scope): 中文摘要`，类型与 scope 使用英文，正文解释“为什么”与关键取舍；用户要求 push 时推送，每轮收尾确认没有遗漏的完成单元提交。
8. 完成定义：行为符合已审核方案与规范；完成探查、对比、自我否定批评、research 与对齐实施全流程；公共契约变更已有 ADR/RFC；新增/修改行为有测试且覆盖失败路径；公开 API 与复杂逻辑有中文注释；无魔法字符串/数字；协议 schema 与 TypeScript 生成物同步；日志/错误/测试不含密钥；前端检索记录、主题与双语验证完成；SQLite 变更含迁移/事务/恢复测试；技术落地具备 `docs/research/` 网络检索、理论/论文、全量参考 Agent、开源组件成熟度矩阵、自我否定批评与用户选项确认记录；项目 Skill 与规则同步；`cargo xtask check` 通过；提交信息与提交粒度合规。

## 17. 必跑命令

```powershell
cargo xtask schema
cargo xtask schema --check
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo xtask check
```

## 18. 规则文件位置与同步

1. 根目录 `AGENTS.md` 保存全部强制规则；更深目录 `AGENTS.md` 只添加该目录的补充约束，不得复制全文或放宽规则。
2. 根目录 `CLAUDE.md` 通过 `@AGENTS.md` 引入同一套规则；`.claude/rules/` 保存 Claude Code 自动加载的精简硬约束，必须与 `AGENTS.md` 保持一致。
3. `docs/rules/` 保存可执行规则索引与细则；`docs/standards/` 保存解释性规范；`docs/adr/` 保存架构决策；`docs/design/harness/` 保存已审核 Harness 技术方案；`docs/research/` 保存调研证据与选型决策。
4. 项目 Skill 标准位置：`.agents/skills/<skill-name>/SKILL.md`（Codex 与 OpenCode 通用优先）、`.claude/skills/<skill-name>/SKILL.md`（Claude Code）、`.opencode/skills/<skill-name>/SKILL.md`（OpenCode 显式目录）。同名 Skill 内容必须逐字一致，修改后同步全部位置；Skill 遵循 `name` 与目录名一致、`description` 说明触发场景、正文精简可执行、引用仓库规则与模板。
5. 规则或规范变更必须同步更新所有受影响位置；禁止只改代码不改规则、只改规则不改实现。
