# 调研与决策：H5 配置热加载到运行中 Harness

- 日期：2026-12-29
- 关联需求/设计：`docs/design/harness/14-配置中心与执行环境.md`（配置变更只影响后续 turn/工具调用；配置热加载与缓存刷新）、`docs/design/harness/08-事件持久化与恢复.md`（Outbox 投递与恢复）、`docs/design/harness/12-重构路线图与验收门槛.md`（H5：配置热加载待补）
- 关联规则：`AGENTS.md` 第 2、3、6、9、10、15 节；`.agents/skills/technical-selection-research/SKILL.md`
- 状态：**已完成并经用户验收（2026-12-29）**（选项工具不可用已记录，见 §8；实施结果见 §11）
- 调研结论（推荐方案 A）：
  1. 新增 `SettingsProvider` 端口与 `LiveSettings` 适配器（复用 `arc-swap 1.9.5`）：设置不可变快照以原子指针替换发布，读取无锁且无锁中毒问题；`replace` 先执行 `HarnessSettings::validate`，非法设置拒绝替换并保留上一代快照；每次成功替换递增代际号（generation）用于诊断与测试。
  2. 新增 `RuntimeSettingsReloader`（`runtime_config::reload`）：由 Outbox `config.changed` 事件驱动，重新解析 `RuntimeConfig`（默认作用域），保留启动期覆盖（如 CLI `--model`），原子替换 `LiveSettings`，并以 `SettingsReloadReport`/`SettingsReloadStatus` 暴露代际、时间、失败原因与需重启项（`provider`、`mcp`、`outbox`、`tool_registration`、`subagent_concurrency`）。
  3. **一致性语义**：每个 turn 在开始时捕获一次设置快照并在整个 turn 内使用（模型、提示词、预算、上下文/压缩阈值、记忆/技能预算、Stop Hook 上限、工具并发上限），运行中的 turn 不被中途修改；每次工具调用、手动压缩与注入 turn 快照当前代际，因此“后续 turn/工具调用生效、正在执行的进程保持原环境”。
  4. **失败隔离**：`ConfigReloadHandler` 作为 Outbox `config.changed` 处理器调用 reloader；解析/校验失败时记录状态与遥测并保留上一代快照，处理器返回成功避免重投风暴与重复广播（对齐 DeepSeek HMR 的失败收敛与 Qwen/Codex 的保留旧状态策略）；提供 `CoreService::reload_settings()` 手动重试入口。
  5. **边界**：不新增配置键，不改变对外协议 DTO/schema（`PROTOCOL_VERSION` 保持 `2026-12-28.1`），内置工具保持 47；Provider 协议/base URL/凭据引用/弹性参数、MCP 配置、Outbox worker/dispatcher 参数、工具注册开关（`subagent/cron/team/worktree/skills.enabled`）与 `subagent.max_concurrent` 信号量容量属于启动期结构，检测到变更时在报告中显式标记需重启，不静默假装生效；本批不实现 `UnitOfWork`/`Projection`、配置中心多作用域逐会话覆盖到 Harness、配置写入 RPC 同步阻塞重载、Provider/MCP 实时重建。

## 1. 问题与约束

- 问题：`CoreService` 在启动时把 `HarnessSettings` 冻结进 `Harness` 与各组件（AgentLoop、ToolExecutor、子代理/团队/Cron/后台运行时），并通过 `Arc<HarnessSettings>` 传递给它们；`config.set`/`config.unset` 已与 `config_history`、`outbox_events(config.changed)` 同事务提交，Outbox dispatcher 与 `ConfigChangeNotifier` 也已落地，但没有任何消费者把新配置应用到运行中的 Harness。用户修改配置后必须重启 Core 才能生效，与设计 14 的验收项“运行中切换配置不改变正在执行的进程，下一次调用生效”和“后续由配置变更订阅端驱动热加载/缓存刷新”不符。
- 目标：建立可注入的设置提供者端口与原子快照存储；由 Outbox `config.changed` 驱动重新解析、校验、替换，并让 AgentLoop、工具执行、结果治理、手动压缩及注入 turn 真正读取新代际设置；保留启动期覆盖；非法配置失败收敛不破坏运行中进程；显式报告必须重启才能生效的配置类别。
- 非目标：`UnitOfWork` 跨仓储端口、`Projection` 重建、迁移升级矩阵/备份导出；Provider/MCP/Outbox 运行时热重建；配置中心按 `mode/agent_profile/session` 作用域为每个会话构建独立 `HarnessSettings`；凭据自动轮换与重新解析已建立的 Provider；配置写入立即同步重载（由 Outbox 投递驱动，默认 1s 轮询内生效）。
- 不可违反的不变量：
  1. 设置对象一经发布不可变；运行中 turn 使用的设置快照在 turn 内保持一致（不出现前半段模型 A、后半段模型 B 的撕裂）。
  2. 非法/不完整配置绝不能让运行中 Harness 进入部分生效状态；失败保留上一代快照与可用服务。
  3. 配置解析/错误/日志/遥测不得输出凭据明文；`provider.*.api_key` 仍是 `credential:` 引用。
  4. 启动期覆盖（CLI `--model`）在热重载后仍保持最高优先级（对齐 Crush 保留运行期 overrides、Codex 保留 thread overrides 的行为）。
  5. 由 Outbox 触发意味着 at-least-once 投递：重载必须幂等（重复解析同一配置得到等价设置；重复替换仅增加代际，不产生副作用）。
  6. 不新增数据库表/列与配置键；不改变协议 DTO/schema；不引入文件监听依赖。

## 2. 本地参考 Agent 全量调研

快照日期：2026-12-29。全部 `references/` 项目均检查；`goose` 按用户要求降权，`system-prompts-leaks` 仅作提示词语料。

| 项目 | 提交号 | 相关性 | 证据路径 | 设计模式/算法/数据结构 | 依赖/SDK/测试 | 可借鉴与不适用项 |
|---|---|---|---|---|---|---|
| aider | `5dc9490` | 低 | `aider/args.py`、`aider/config.py` | 启动时解析 `.aider.conf.yml` 与参数；未见进程内配置热重载 | Python；CLI | **不采用**：无运行中配置刷新机制 |
| claude-code | `ff48a07` | 相关 | `CHANGELOG.md`（mod/skill hot reload、settings 变更与 ConfigChange hook 修复）、`mods/sec-default/README.md`（`$.settings.read` 读取策略/按 burst 记忆化、失败 fail closed）、`mods/sec-default/hooks/hot-reload-prompt/*` | 文件/插件热重载与事件代际修复；策略读取按调用记忆化且失败关闭；热重载遗漏保存用事件序号/时间修复 | TypeScript；mods | **借鉴**：读取保持 fail-closed、热重载失败边界与重入防护；**不采用**：插件/模组热重载框架 |
| cline | `9989d14` | 直接相关 | `sdk/packages/core/src/extensions/config/unified-config-file-watcher.ts`（目录监听、sha1 指纹、75ms 默认防抖、串行刷新队列、可选解析错误事件）、`extensions/config/runtime-commands.ts`、`settings/settings-service.ts` | 监听→防抖/入队串行刷新→按指纹判断是否变化→派发 upsert/remove/error；订阅者解耦 | TypeScript/Node `fs.watch`；watcher 单测 | **借鉴**：防抖合并、串行化刷新、语义/指纹去重；**不采用**：文件系统监听（本配置源为 SQLite + Outbox） |
| codex | `c38deaa` | 直接相关 | `codex-rs/app-server/src/config_manager.rs`（`UserConfigReload` 代际、重载期间 in-flight start 保留旧 generation、分层读取）、`request_processors/config_processor.rs` + `config_reload_tests.rs`（`reload_user_config`、thread overrides 保留、requirements 刷新）、`codex-mcp/src/runtime.rs`（`ArcSwap<PublishedMcpRuntime>`）、`core/src/exec_policy.rs`（`ArcSwap<Policy>`）、`core/src/session/turn_context.rs` | 配置分层/覆盖保留；代际屏障避免半旧半新；`arc-swap` 发布不可变运行时快照 | Rust；`arc-swap = "1.9.0"`；reload 回归测试 | **采用**：`arc-swap` 原子快照、代际号、运行期 overrides 跨重载保留；**不采用**：TOML layer/thread 配置树与 managed config |
| crush | `815e019` | 直接相关 | `internal/config/store.go`（`ConfigStore`：`configMu RWMutex` 保护不可变 `*Config` 指针，`writeMu` 串行化生产与重载，校验 hooks/tools 后再 `setConfig` 原子发布；保留 `overrides`/`SessionMCP` 覆盖）、`internal/config/reload_crushrc_test.go`、`internal/backend/config.go` + `reload_test.go` | 不可变快照 + 写侧串行 + 读者无锁/短锁；加载失败不发布、保持旧状态；运行期覆盖优先级高于共享配置文件 | Go；`sync.RWMutex`；重载/覆盖测试 | **采用**：失败保留旧快照、覆盖跨重载保留、快照不可变；**不采用**：Go 锁实现（改用 `arc-swap` 无锁读） |
| deepseek-harness | `e018ed8b` | 直接相关 | `.agents/notes/archived/bug-fix/2026-07-20-config-hot-reload-resilience.md`（无效配置不得杀死/降级运行中的应用；候选应用失败补偿回滚；HMR 收敛失败并广播类型化失败，不变成未处理异常）、`packages/boot/hmr/src/watch-config.ts`、`packages/boot/app-boot/README.md`（startup/reload failure 表、串行合并）、`packages/settings/settings/src/index.ts:234`（`app-boot/config-reload` 触发 `invalidate()`） | 补偿事务 + 提交前校验；失败保留/恢复 last-good；失败事件与日志不伪装成功；配置消费者按事件失效缓存 | TypeScript；config reload/resilience 测试 | **采用**：失败收敛保留旧状态、失败可见但不拖垮运行中进程、消费端按事件失效；**不采用**：插件树事务回滚/模块热替换 |
| gemini-cli | `6506765` | 相关 | `packages/core/src/config/config.ts`、`packages/core/src/config/config-agents-reload.test.ts`、`utils/extensionLoader.ts` | `AgentRegistry.reload()` 按设置启用/禁用重新注册/注销 Agent；扩展加载；未形成统一热重载端口 | TypeScript；agents reload 测试 | **借鉴**：按注册表粒度刷新可替换组件；**不采用**：仅部分字段刷新 |
| goose | `bdaead1` | 按用户要求降权 | `crates/goose/src/config/base.rs`（`Config` 全局 `OnceCell`、`load()` 每次访问重读 YAML、secrets `Mutex` 缓存，文档声称 hot reloading） | 读取时重读文件，无快照/代际/校验后原子发布 | Rust；`once_cell` | **不采用**：每次读盘导致同一操作可读到不同版本，缺少一致快照与失败回滚 |
| grok-build | `2bdd1d6` | 直接相关 | `crates/codegen/xai-grok-workspace/src/session/mod.rs`（`mcp_tools_snapshot`/`hub_tools_snapshot` 为 `ArcSwap<Vec<ToolConfig>>`）、`session/sandbox/mod.rs`（`ArcSwapOption<network::NetworkSide>`）、`hub_auth/proactive.rs`（`ArcSwap<TokenSnapshot>`）、`xai-grok-shell/src/util/config/*`（远程 settings 写入） | 运行时可替换状态统一用 `ArcSwap` 快照；远程/本地设置写回 | Rust；`arc-swap`；快照/重建测试 | **采用**：`ArcSwap` 快照模式；**不采用**：远程 settings/campaign 业务模型 |
| minimax-code | `83d6ef8` | 直接相关 | `packages/local-runtime-v2/src/service/model-system/common-config-store.ts`（TTL+抖动刷新、读者同步读最后成功值、失败保留 last values 并告警、下个 tick 重试、`stop()` 丢弃在途）、`service/prompt-config/runtime/runtime-prompt-config.ts`（prompt snapshots bind/rebind）、`third_party/pi-mono/.../3616-settings-inmemory-reload.test.ts`、`2753-reload-stale-resource-settings.test.ts` | 最后成功值保留 + 后台刷新；资源重载后内存设置不丢失、不读过时设置 | TypeScript；settings/reload 回归 | **采用**：失败保留 last-good、重载不得覆盖内存覆盖项/不得读过时缓存；**不采用**：Apollo 远端配置拉取 |
| openclaude | `02223d9` | 相关 | `src/utils/config.ts`（`globalConfigCache` + `fs.watchFile` 轮询 mtime、单调 mtime 防旧快照回退、`insideGetConfig` 重入保护、损坏配置不覆盖好缓存）、`docs/hook-chains.md` | mtime 去重/防回退 + 写穿透缓存 + 重入保护 | TypeScript/Node；单测 | **借鉴**：重入/回退防护思路；**不采用**：轮询文件与写穿透缓存（本配置中心为 DB 事务 + Outbox） |
| opencode | `b12e47f1` | 直接相关 | `specs/v2/catalog-config-plugin-lifecycle.md`（配置编辑→`ReloadScheduler.request()`→防抖/合并→`Reload.all()`；因 transform 可改任意字段，必须全量刷新配置消费者；快照/层模型） | 输入事件合并 + 全量派生消费者重载；避免只刷新部分服务导致不一致 | TypeScript/Effect；spec | **采用**：变更合并、快照整体替换、不得只刷新部分消费者；**不采用**：插件 transform 与运行时模块重写 |
| openhands | `d013c64` | 低 | `src/api/settings-service/settings-service.api.ts`（前端 GET/PATCH settings diff）、`__tests__/api/settings-service.test.ts` | 前端设置同步 API（diff 合并）；当前仓库快照无核心运行中热重载实现 | TypeScript/React | **不采用**：客户端设置同步不等价运行时应用 |
| pi | `a6f957f` | 相关 | `packages/coding-agent/src/core/resource-loader.ts`（`settingsManager.reload()`、project trust 约束、资源重载链）、minimax 镜像 `3616`/`2753` 回归测试 | 显式 reload 保留内存覆盖并刷新资源；project trust 下受信设置 | TypeScript；settings-manager 测试 | **借鉴**：重载保留覆盖、显式刷新路径；**不采用**：文件资源加载器 |
| qwen-code | `b41dd701` | 直接相关 | `docs/design/hot-reload/settings-change-detection.md`（父目录监听+精确 basename 过滤、原子写临时文件忽略、300ms 防抖、`processing` 串行 drain、reload 前后语义 diff 抑制自写、监听者 30s 超时/失败不传播、解析失败保留旧状态）、`packages/harness/resource/src/settings/*`（`SettingsWatcher`/`loadedSettings`）、`config-agents-reload.test.ts` | 事件合并 + 串行处理 + 前后语义 diff + 失败保留旧状态 + 监听者隔离超时 | TypeScript/Node；watcher/semantic diff 测试 | **采用**：串行处理/合并、语义 diff（避免无效替换）、失败保留旧状态、监听者隔离；**不采用**：chokidar 文件监听 |
| rig | `96958b7` | 低 | `references/rig` 检索 `reload|watch` 无运行时配置存储命中；核心为 per-request completion 配置 | 库级按请求配置，无全局运行设置热重载 | Rust | **不采用**：不引入框架；确认应用层需自建热重载层 |
| system-prompts-leaks | `b805324` | 低 | 提示词/技能语料（无运行时源码） | — | 文档语料 | **不采用**：非代码项目 |

## 3. 网络检索记录

检索日期：2026-12-29（Asia/Shanghai）。本次 `web_search` 工具因上游模型供应商错误不可用；改用直接 HTTP 检索 GitHub API、crates.io API、Crossref/OpenAlex、NIST CSRC、RustSec 并记录原始 URL 与响应核对结果。

| 日期 | 查询词/目的 | 来源 URL/文献 | 版本/提交/年份 | 关键结论 | 用于决策 |
|---|---|---|---|---|---|
| 2026-12-29 | AgentScope 最新版本与会话配置更新实现 | `https://api.github.com/repos/agentscope-ai/agentscope`、`.../contents/src/agentscope/app/_router/_session.py?ref=v2.0.13`、`.../contents/tests/session_config_patch_test.py?ref=v2.0.13` | `v2.0.13`（2026-12-08，Apache-2.0，38,136 stars；`pushed_at` 2026-12-29） | `PATCH /sessions/{id}` 在 `session_config_lock` 下合并配置；先检查 `session_lock`，运行中返回 409；写入前校验配置与凭据；仅显式字段生效；只对 `permission_mode` 触碰 `state`，避免覆盖运行中持久化 | §4 外部框架对比；采用“运行中 turn 不被配置修改撕裂”的不变量（以快照隔离代替 409） |
| 2026-12-29 | PydanticAI 设置与依赖注入模型 | `https://api.github.com/repos/pydantic/pydantic-ai/releases/latest`、`.../contents/pydantic_ai_slim/pydantic_ai/settings.py?ref=v2.85.0`、`.../contents/docs/dependencies.md?ref=v2.85.0` | `v2.85.0`（2026-12-28，MIT，21,996 stars） | `ModelSettings` 为模型/Agent/运行级配置对象；`RunContext.deps` 类型安全依赖注入按 run 传入；无全局进程级热重载状态存储 | §4：按 turn 快照/依赖注入语义与本项目一致 |
| 2026-12-29 | OpenAI Agents SDK 配置边界 | `https://api.github.com/repos/openai/openai-agents-python/releases/latest`、`.../contents/docs/config.md?ref=v0.30.0`、`.../contents/docs/ref/run_config.md?ref=v0.30.0` | `v0.30.0`（2026-12-24，MIT，31,645 stars） | SDK 级默认（API key/client/tracing）启动时设定；Agent 与 `RunConfig` 按次运行配置；凭证懒初始化在首次模型调用前解析；无热重载 API | §4：支持“SDK/Provider 级参数重启生效、Agent 运行参数按 turn 读取”的分层 |
| 2026-12-29 | Semantic Kernel Kernel 服务与插件模型 | `https://api.github.com/repos/microsoft/semantic-kernel/releases/latest`、`.../contents/python/semantic_kernel/kernel.py?ref=python-1.48.0` | `python-1.48.0`（2026-12-08，MIT，28,927 stars） | `Kernel` 持有 services 字典与插件集合，`clone()` 浅拷贝服务；服务/插件注册为构建期组合；无集中热重载 | §4：Provider/服务组合属于启动期边界，需显式重启提示 |
| 2026-12-29 | Microsoft Agent Framework 会话存储抽象 | `https://api.github.com/repos/microsoft/agent-framework/releases/latest`、`.../contents/docs/decisions/0045-shared-agent-session-store.md?ref=main` | `python-1.29.0`（2026-12-18，MIT，540 stars） | ADR 0045：`AgentSessionStore`/不可变 `AgentSessionStoreKey` 分区，会话存储为显式抽象；无全局运行配置热重载 | §4：会话状态与运行配置分离；重启/重启边界显式建模 |
| 2026-12-29 | Mastra 实例配置 | `https://api.github.com/repos/mastra-ai/mastra/releases/latest`、`.../contents/docs/src/content/en/reference/configuration.mdx?ref=main` | `@mastra/core@1.91.0`（2026-12-18；仓库 30,413 stars，license `NOASSERTION`） | `Mastra` 构造时配置 agents/storage/backgroundTasks 等，运行期参数按执行上下文；无集中热重载；许可证需单独确认 | §4：不直接复用；确认构造期配置需重启或显式重建 |
| 2026-12-29 | LangGraph 架构定位与配置方式 | `https://api.github.com/repos/langchain-ai/langgraph`、`.../contents/README.md?ref=main` | main（2026-12-29 推送，MIT，46,940 stars；releases/latest 为 `checkpointpostgres==3.3.1`） | 低层编排/持久化执行框架；配置按调用/checkpoint 传入；无进程级设置存储热重载 | §4：排除直接借鉴热重载；持久化执行理念已在 08 设计吸收 |
| 2026-12-29 | 其余外部候选框架元数据与配置模型核对 | `https://api.github.com/repos/{crewAIInc/crewAI,run-llama/llama_index,deepset-ai/haystack,0xPlaygrounds/rig}` | CrewAI `v1.10.0.1`/62,365 stars/MIT；LlamaIndex `v0.14.26`/53,424 stars/MIT；Haystack `v3.7.0-rc0`/27,346 stars/Apache-2.0；rig `v0.47.2`/9,570 stars/MIT | 均为按次/构建期配置模型（Agent/Crew、索引/查询引擎、Pipeline、CompletionRequest），未检索到运行时全局配置热重载抽象 | §4：逐项记录排除理由；rig-core 架构抽象在既有任务已吸收 |
| 2026-12-29 | Rust 原子快照组件 `arc-swap` 成熟度与安全公告 | `https://crates.io/api/v1/crates/arc-swap`、`https://api.github.com/repos/vorner/arc-swap`、`https://rustsec.org/packages/arc-swap.html`、`https://rustsec.org/advisories/RUSTSEC-2020-0091.html` | crates.io `1.9.5`（MIT OR Apache-2.0，2026-11-09，累计 501,193,932 下载）；GitHub 1,480 stars，pushed 2026-12-27；RUSTSEC-2020-0091 影响 `<1.1.0`，`>=1.1.0` 已修复 | 无锁读取 `ArcSwap::load_full` + 原子 `store`；本版本不受旧公告影响；Codex 1.9.0 与 Grok Build 生产使用 | §6：采用 `arc-swap = "=1.9.5"` |
| 2026-12-29 | 运行时可重构/自管理系统理论 | `https://api.openalex.org/works/doi:10.1109/FOSE.2007.19`（Kramer & Magee, 2007, DOI 10.1109/FOSE.2007.19） | FOSE 2007 | 自管理系统需在架构层以反馈回路/运行时模型支持动态组合与变更；变更需一致性与可控性 | §5：不可变快照切换 + 失败保留旧基线 + 可观测代际 |
| 2026-12-29 | 自适应软件研究全景 | `https://api.openalex.org/works/doi:10.1145/1516533.1516538`（Salehie & Tahvildari, 2009, DOI 10.1145/1516533.1516538） | ACM TAAS 2009 | 自适应系统需要监控-分析-计划-执行反馈环，运行时重配置需处理环境变化与成本/风险 | §5：Outbox 事件→重解析→校验→发布→遥测/状态闭环 |
| 2026-12-29 | 动态软件更新综述 | `https://api.openalex.org/works/doi:10.1002/smr.1556`（Seifzadeh, Abolhassani & Moshkenani, 2012, DOI 10.1002/smr.1556） | J. Softw. Evol. Process. 2012 | 运行时更新需评估一致性、时机与回退；不同技术对运行中状态影响不同 | §5：运行中 turn 固定快照、更新在新调用边界生效、失败回退 last-good |
| 2026-12-29 | 配置管理标准 | `https://csrc.nist.gov/pubs/sp/800/128/upd1/final`（NIST SP 800-128, 2011-08） | NIST SP 800-128 | 以配置基线、变更控制、配置审计与回滚支撑安全配置管理 | §5：配置变更经持久 Outbox 审计、校验后发布、保留旧基线用于恢复 |
| 2026-12-29 | 状态：`web_search` 不可用记录 | 工具返回 `error from model provider`（未返回 URL） | 2026-12-29 | 改用上述直接 HTTP 调用完成检索并保存 URL/版本/日期 | §3 方法说明 |

## 4. 外部 Agent 框架对比

候选池（权重相同，逐项记录）：rig-core、AgentScope、LangGraph、AutoGen/Microsoft Agent Framework、Semantic Kernel、OpenAI Agents SDK、PydanticAI、Mastra、CrewAI、LlamaIndex、Haystack。

| 框架/项目 | 版本/提交 | 架构与机制 | 依赖/组件 | 优势 | 代价/风险 | 对 OpenCreative 的适配性 |
|---|---|---|---|---|---|---|
| rig-core | `v0.47.2`（2026-12-02）；本地 `references/rig` `96958b7` | 库级 per-request `CompletionRequest`、Agent 组合；无全局运行设置存储 | Rust | 抽象干净，适合作为 Provider/Agent 组合参考 | Rust 生态无内置配置热重载，需要应用层自建 | **不直接借鉴**：当作 per-request 配置模型与抽象参考；本项目在 `oc-core` 实现 `SettingsProvider`/`LiveSettings` |
| AgentScope | `v2.0.13`（2026-12-08），Apache-2.0 | Session 配置 `PATCH` 在 `session_config_lock` 下合并；运行中 `session_lock` 持有则 409；写入前校验、只更新显式字段；仅 `permission_mode` 触碰 state | Python/FastAPI/Redis | 运行中配置修改与运行状态强隔离；写前校验；部分更新语义清晰 | 服务端多用户/Redis 锁模型；配置修改会拒绝而非排队 | **采用其不变量**：运行中 turn 不被配置修改撕裂；本项目用 turn 快照隔离而非 409（本地单用户、目标是后续调用生效） |
| LangGraph | main（2026-12-29，MIT） | 低层编排；配置随 invocation/checkpoint 传入；持久化执行 | Python/JS | 调用级配置、durable execution | 无进程级热重载/配置版本存储 | **排除**热重载借鉴；持久化/恢复思想已在 08 设计吸收 |
| AutoGen / Microsoft Agent Framework | `python-1.29.0`（2026-12-18），MIT | 会话存储抽象（不可变 `AgentSessionStoreKey` 分区）；agent 运行按会话/运行配置；无集中热重载 | Python/.NET | 会话身份/存储边界清晰；运行与状态分离 | 新仓库（540 stars），配置刷新非核心能力 | **部分借鉴**：显式分离会话状态与运行配置；其他不适用 |
| Semantic Kernel | `python-1.48.0`（2026-12-08），MIT | `Kernel` 持有 services/plugins，`clone()` 浅拷贝服务；组合期注册 | Python/.NET | 服务/插件注入清晰 | 无热重载；服务注册为构建期行为 | **排除**热重载借鉴；用于确认 Provider 属重启边界 |
| OpenAI Agents SDK | `v0.30.0`（2026-12-24），MIT | SDK 级默认启动时设定；Agent、`RunConfig` 按次运行；凭据懒解析 | Python | 启动默认 vs 运行配置边界清楚 | 无全局热重载 API | **借鉴**：拆分 SDK/Provider 级（重启）与 run/turn 级（热读取）配置 |
| PydanticAI | `v2.85.0`（2026-12-28），MIT | `ModelSettings` 按模型/Agent/run；`RunContext.deps` 依赖注入 | Python | 类型安全、运行级注入、易测试 | 无进程级配置存储 | **借鉴**：`SettingsProvider` 作为注入端口、每 turn 快照；不引入 Python 运行时 |
| Mastra | `@mastra/core@1.91.0`（2026-12-18），license `NOASSERTION` | `Mastra` 构造期配置 agents/storage/backgroundTasks；运行期 runtime context | TypeScript | 统一实例配置；background tasks 配置模型 | 许可证需单独确认；无热重载；TS 栈 | **排除**：不直接借鉴/复用；仅确认构造期配置需显式重启 |
| CrewAI | `v1.10.0.1`，MIT | Crew/Agent 构造期配置 | Python | 多 Agent 编排 | 无热重载证据 | **排除**：无直接复用 |
| LlamaIndex | `v0.14.26`，MIT | 索引/查询引擎按构建/调用配置 | Python/TS | RAG 生态 | 无热重载证据 | **排除**：与本主题无关 |
| Haystack | `v3.7.0-rc0`，Apache-2.0 | Pipeline 组件构建期连接 | Python | 管道编排 | 无热重载证据 | **排除**：与本主题无关 |

## 5. 理论基础、论文与标准映射

| 论文/标准/报告 | 作者/机构/年份 | 核心结论 | 落地映射 | 不适用边界 |
|---|---|---|---|---|
| Self-Managed Systems: an Architectural Challenge（FOSE 2007, DOI 10.1109/FOSE.2007.19） | Kramer & Magee，2007 | 自管理系统需要在架构层建立反馈回路与运行时模型，支持动态组合、分析驱动的变更与一致性 | Outbox 事件驱动的“解析→校验→替换→监控/状态”闭环；不可变快照原子切换；代际号用于诊断 | 不引入运行时架构模型/自动规划器或分布式自愈 |
| Self-adaptive software: Landscape and research challenges（ACM TAAS 2009, DOI 10.1145/1516533.1516538） | Salehie & Tahvildari，2009 | 自适应系统围绕监控-分析-计划-执行反馈环；变更需考虑成本、风险与环境 | 配置变更审计/失败保留/状态可查询；重启项显式报告而非静默忽略 | 不实现通用 MAPE-K 框架 |
| A survey of dynamic software updating（2012, DOI 10.1002/smr.1556） | Seifzadeh、Abolhassani、Moshkenani，2012 | 运行时更新需评估一致性、更新时机与回退；不同技术对运行中状态影响不同 | 在 turn/工具调用边界应用新快照（更新时机明确）；运行中 turn 使用旧快照（一致性）；非法配置回退 last-good | 不做动态代码/二进制热替换 |
| NIST SP 800-128（Guide for Security-Focused Configuration Management of Information Systems, 2011） | NIST，2011 | 配置管理需基线、变更控制、配置审计与回滚能力 | 配置写入与 Outbox 同事务（审计基线）；重载前校验；保留上一代快照作为回滚点；重启项是配置基线未生效的显式差距 | 不引入组织流程/合规表单；本地单用户模型 |

## 6. 候选开源组件成熟度矩阵

| 候选 | 版本 | 许可证 | stars/下载量/生产采用 | 最近 release/commit | 维护与安全 | 功能/协议覆盖 | 测试/文档 | 适配性 | 结论 |
|---|---|---|---|---|---|---|---|---|---|
| `arc-swap` | `1.9.5`（2026-11-09） | MIT OR Apache-2.0 | 1,480 stars；501,193,932 累计下载；Codex `codex-rs` 使用 `1.9.0`，Grok Build 多处 `ArcSwap` 快照 | 仓库推送 2026-12-27 | 活跃维护；RustSec 仅 RUSTSEC-2020-0091（`<1.1.0` 受影响，`>=1.1.0` 修复，本版本不受影响） | 原子发布/读取 `Arc<T>`，`load_full()` 返回 owned `Arc`，适合不可变设置快照 | 完整文档/并发测试；高采用度 | 直接匹配单写多读设置快照；无锁读取、无锁中毒 | **采用** |
| `std::sync::RwLock<Arc<T>>` | std | Rust std | 标准库；Crush 使用 `sync.RWMutex` 发布不可变 Config 指针 | 随工具链 | 无外部依赖；需处理锁中毒（或忽略中毒但语义弱）与读锁竞争 | 满足原子替换 | 标准库；无专门 async 支持 | 可用但读写路径持锁，且与 `arc-swap` 相比无优势 | 备选（不新增依赖时） |
| `tokio::sync::watch` | 已在依赖（`tokio 1.54.1`） | MIT | 广泛使用 | 随 tokio | 活跃；异步通知语义 | 适合“变更通知/最新值广播”，同步工具上下文读取需 `borrow()` 并避免跨 await 持 guard | 标准库/文档完善 | 用于通知而非同步快照读取；已有 `ConfigChangeNotifier` 负责广播 | 不用于快照存储 |
| `notify` | 未引入 | MIT | 文件监听生态 | — | 需处理平台差异、临时文件、目录创建、去抖/并发回调 | 监听文件系统事件 | — | 本配置源为 SQLite + Outbox，无文件同步源 | **不采用**（避免无必要 OS 监听与依赖） |

自研边界：`LiveSettings` 只是对 `arc-swap` 的薄适配（校验 + 代际号 + 端口实现），不重写并发原子指针算法；`SettingsProvider`/`TransformedSettings` 属于领域端口与纯变换组合；不引入通用配置框架或文件监听器。

## 7. 方案对比与推荐

### 7.1 备选方案

1. **方案 A（推荐）**：`SettingsProvider`/`LiveSettings`（`arc-swap`）+ `RuntimeSettingsReloader` 由 Outbox `config.changed` 触发重解析；turn 开始快照、工具调用/注入 turn 读取当前快照；保留启动覆盖；失败保留 last-good；显式报告需重启项。
2. **方案 B**：只在下一 turn 开始时重新从 `ConfigService` 解析设置（不引入 Outbox 重载器/共享存储），每 turn 构建一个临时设置；覆盖范围小，工具执行/注入 turn/手动压缩仍易用旧设置，无法在引擎内保持统一设置源。
3. **方案 C**：配置变更后重建整个 `Harness`/`CoreService`（替换全部组件）以覆盖所有配置；但会中断运行中 turn、丢失内存态（turn registry/budget/订阅者/MCP 会话句柄），与“不中断正在执行进程”冲突。

### 7.2 推荐方案

- 推荐：**方案 A**。
- 理由：与 Crush/Codex/Grok 的不可变快照 + 原子发布一致；利用已验收的 Outbox `config.changed` 通道实现事务后可观测重载；turn 快照提供一致性，工具调用/注入 turn 读取新代际满足“下一次调用生效”；失败可收敛且不破坏运行中进程；通过 `RestartRequirements` 显式表达启动期配置边界，不假装支持不支持的热更新。
- 默认选择/配置：不新增配置键；Outbox worker 默认启用（`outbox.enabled=true`）即自动重载；`CoreService::reload_settings()` 可手动触发；`SettingsOverrides` 由 CLI `--model` 注入并在重载时保留。
- 放弃其他方案的原因：B 覆盖不完整且无法保证相同设置源；C 破坏运行中 turn 与内存状态，风险过高；文件监听/整套配置框架不适合 SQLite 配置中心。
- 自研边界：仅实现端口、薄适配、纯分类/重载编排与装配；并发原子交换复用 `arc-swap`；不复制任何第三方源码。

## 8. 用户确认

- 确认方式（ask-user-question/其他）：尝试 `message_user__request_user_input`，工具返回 `request_user_input is unavailable in Default mode`（与历史任务一致）；按 `AGENTS.md` 第 9.8 条记录不可用原因。
- 确认结果：用户在上一项验收时指示“接受并继续”，本次按推荐方案 A 实施；不在关键选择上静默降级。
- 关联 ADR/RFC：`docs/adr/0016-config-hot-reload.md`。

## 9. 实现边界、风险与不采纳项

- 目标/非目标：
  - 目标：热重载默认作用域 `HarnessSettings`（模型、提示词、预算、上下文/压缩、工具上限、Web、记忆/技能预算、Stop Hook、工具并发、命令/终端超时与 shell、后台/团队/子代理/Cron 的运行时限制等），让普通 turn、注入 turn、工具调用、手动压缩读取当前代际；保留覆盖；显式重启项报告。
  - 非目标：`UnitOfWork`/`Projection`、按 `session/mode/agent_profile` 作用域为每会话构造独立 Harness 设置、Provider/MCP/Outbox 实例热重建、配置写 RPC 同步重载、凭据轮换、动态工具注册/注销。
- 端口/适配器与模块边界：
  - `harness/settings/ports.rs`：`SettingsProvider`（`snapshot`/`generation`）+ `HarnessSettings` 静态实现；
  - `harness/settings/live.rs`：`LiveSettings`（`ArcSwap` + `AtomicU64`）；
  - `harness/settings/derived.rs`：`TransformedSettings`（基于基础 provider 的纯变换，用于 Agent prompt override、子代理/teammate 预算收敛，保证派生视图随基础热更新）；
  - `harness/settings/overrides.rs`：`SettingsOverrides`（启动期覆盖，重载时最后应用）；
  - `runtime_config/reload/`：`SettingsReloader` 端口、`RuntimeSettingsReloader`、`SettingsReloadReport`/`SettingsReloadStatus`/`RestartRequirements`、纯分类函数、`ConfigReloadHandler`（OutboxHandler）；
  - 装配：`Harness.settings: Arc<LiveSettings>`；`StateMachineAgentLoop`/`AgentBuildContext`/`ToolExecutorDeps`/`ToolResultPolicy`/`BackgroundRuntime`/`TeamRuntime`/`CronScheduler`/`SubagentManager` 依赖 `Arc<dyn SettingsProvider>`，组合根注入同一 `LiveSettings`；`CoreService` 创建 reloader 并注册 handler。
- 热重载矩阵（生效时机）：
  - 下一 turn 快照生效：`default_model`、`prompt_template`、`identity_prompt`、`agent.*` 预算、`command_*`、`max_file_read_bytes`、`max_tool_output_chars`、`max_list_entries`、`auto_compact`、`context_window_tokens`、`reserve_tokens`、`keep_recent_tokens`、`max_compaction_input_chars`、`prompt_cache_enabled`、`exact_token_counting`、`parallel_tool_calls`、`max_parallel_tool_calls`、`stop_hook_block_cap`、`background.*`、`subagent.max_depth/max_model_calls/max_wait_ms`、`cron.*`、`team.*`（除结构外）、`skills.max_tokens`、`memory.*`、`web_fetch_*`、`web_search.*`、工具/命令/终端限制；
  - 下次工具调用/手动压缩/注入 turn 读取当前代际：`ToolContext.settings` 与结果治理上限、后台完成通知/子代理通知截断、Cron/团队/子代理注入 turn 的 AgentLoop 设置；
  - 需重启（检测变更并写入 `RestartRequirements`）：Provider 协议/base URL/凭据引用/弹性重试限流熔断、MCP 服务器与 MCP 设置、Outbox worker/dispatcher 设置、工具注册开关（`subagent.enabled`/`cron.enabled`/`team.enabled`/`worktree.enabled`/`skills.enabled`）、`subagent.max_concurrent` 信号量容量。
- 失败/取消/恢复/并发/安全风险：
  1. 并发重载由 reloader 内 `tokio::sync::Mutex` 串行化；设置替换为一次原子 `store`，读取 `load_full` 无锁；拒绝在 await 期间持锁。
  2. 解析/校验失败（如跨字段约束被 DB 直接写入破坏）记录 `last_error`/`config.reload.failed` 指标/告警日志，保留上一代设置；不重投 Outbox、不阻断其他处理器。
  3. 启动期覆盖在每次解析后重新应用；覆盖不合法时初始启动即失败（`HarnessSettings::validate`）。
  4. `ConfigReloadHandler` 在 Outbox 处理器顺序中位于 `ConfigChangeNotifier` 之前：先完成设置发布再广播 `config.changed`，订阅者收到事件时读取到新代际；`RestartRequirements` 相对启动基线持续保留；若 reload 失败，订阅者仍收到事件（可重解析/提示）。
  5. 错误/日志不得输出凭据明文；reload 错误仅来自配置键/类型/范围/校验原因。
- 不采纳方案与原因：方案 B/C（见 §7）；文件监听；引入通用配置框架；Provider/MCP 运行时重建（超出本批边界，需独立 ADR）。

## 10. 验收与回归计划

- 验收标准：
  1. `LiveSettings`：成功替换递增 generation；非法设置拒绝且保持旧快照；`HarnessSettings` 静态提供者可工作；`TransformedSettings` 随基础快照变化并应用变换。
  2. `RuntimeSettingsReloader`：从配置中心解析默认作用域并替换；`SettingsOverrides` 保留启动覆盖；`provider/mcp/outbox/tool_registration/subagent_concurrency` 变更在报告中标记需重启；解析失败保留旧设置并记录状态/指标。
  3. `CoreService` + Outbox 闭环：`config.set` 写 DB/Outbox → `dispatch_outbox_once()` → 设置代际更新；下一次普通 turn 请求使用新 `default_model`；运行中 turn 固定旧快照（用阻塞 Provider + 通道验证，不使用固定 sleep）。
  4. 工具热更新：修改 `harness.max_tool_output_chars` 后，下一次工具调用/结果治理按新上限截断；`ToolExecutor`/`ToolContext` 读取当前代际。
  5. 注入 turn 与手动压缩：后台/子代理/Cron/团队共享同一 `SettingsProvider`，新代际对后续注入 turn 生效；`session.compact` 读取当前设置。
  6. 失败路径：直接向仓储写入非法跨字段配置并分发 Outbox，事件成功标记、旧设置不变、状态有错误、运行中服务保持可用。
  7. CLI `--model` 覆盖跨重载保持不变；restart-required 标记出现后重启配置不被破坏。
  8. 门禁：`cargo fmt --all`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`、`cargo xtask check` 通过；无新增配置键（118）、无协议/schema 变更、内置工具 47。
- 测试层级与失败路径：
  - `crates/oc-core/src/testing/settings_live.rs`：`LiveSettings`/`TransformedSettings`/`SettingsOverrides` 白盒单元测试；
  - `crates/oc-core/tests/config_hot_reload.rs`：reloader 端口 + CoreService/Outbox 端到端 + in-flight turn 快照隔离 + 工具上限 + 失败收敛 + 重启项分类；
  - 需要真实本地模型验证时仅使用既有 `#[ignore]` 综合测试，不在默认测试中访问网络/真实 Provider。
- 可观测指标与回滚方案：
  - 指标：`config.reload.applied`、`config.reload.failed`、`config.reload.restart_required`（计数，无敏感属性）；
  - 状态：`CoreService::settings_reload_status()` 暴露 generation/last_applied_at_ms/last_error/restart_required；
  - 回滚：移除 `arc-swap` 依赖与 `RuntimeSettingsReloader` 注册即可恢复启动期快照行为（保留 `SettingsProvider` 端口可用静态实现）；配置数据无 schema 变化无需迁移。

## 11. 实施结果与门禁（2026-12-29）

- 依赖：workspace `Cargo.toml` 新增 `arc-swap = "=1.9.5"`；`crates/oc-core/Cargo.toml` 增加 `arc-swap.workspace = true`；`Cargo.lock` 已更新，未新增其它依赖。
- 代码：
  - `harness/settings/{ports,live,derived,overrides}.rs`：`SettingsProvider`、`LiveSettings`（`ArcSwap` + `AtomicU64`，`replace` 先校验再发布）、`TransformedSettings`、`SettingsOverrides`；`HarnessSettings` 自身实现静态提供者。
  - `runtime_config/reload/{mod,types,ports,classify,service,handler}.rs`：`SettingsReloader` 端口、`RuntimeSettingsReloader`（`reload_lock` 串行 + 解析/覆盖/校验/原子替换 + 指标/状态）、相对启动基线的 `RestartRequirements` 分类、`ConfigReloadHandler`（Outbox 处理器，失败收敛）。
  - `Harness.settings: Arc<LiveSettings>`，`Harness::current_settings()`；`StateMachineAgentLoop` 每 turn 在 `run_turn_internal` 捕获快照放入 `LoopState.settings`，`context_step`/`model_step`/`tool_step`/`stop_hooks`/`support` 全部使用该快照；`auto_compact`/`prompt_cache_enabled` 改为由快照门控（底层默认策略无条件构造），`memory_ranker` 按 turn 设置构造，工具并发按 turn 设置构造。
  - `ToolExecutorDeps.settings`/`AgentBuildContext.settings`/`AgentLoopDeps.settings`/`BackgroundRuntime.settings`/`TeamRuntime.settings`/`DefaultCronScheduler`/`DefaultSubagentManager`/`DefaultBackgroundTaskManager` 改为 `Arc<dyn SettingsProvider>`；工具执行每次读取快照注入 `ToolContext`；`DefaultToolResultPolicy::live` 读取当前 `max_tool_output_chars`；后台/子代理/团队通知与注入 turn、Cron 调度读取当前快照；`ReActCore`/子代理/teammate 使用 `TransformedSettings` 保留 prompt/预算覆盖并跟随基础热更新。
  - `CoreService` 新增 `with_provider_and_runtime_config`（CLI 启动注入完整 `RuntimeConfig` 基线）、`reload_settings()`、`settings_reload_status()`、`current_settings()`；Outbox 处理器顺序为 `[ConfigReloadHandler, ConfigChangeNotifier]`（先发布后广播）；CLI `resolve_runtime` 返回 `(RuntimeConfig, SettingsOverrides)`，`--model` 覆盖跨重载保留。
- 测试：
  - 白盒单元测试（`src/testing/settings_live.rs`，4 项）：原子替换与代际递增、非法替换保留旧快照、静态/派生提供者、覆盖应用；
  - 集成测试（`tests/config_hot_reload.rs`，4 项）：Outbox 驱动重载 + 阻塞 Provider 验证运行中 turn 快照隔离与下一 turn 生效；工具输出上限下一次工具调用生效；原始写入跨字段非法配置时事件成功收敛、旧设置不变、状态记录错误；`RuntimeConfig` 启动基线 + CLI 覆盖保留 + `provider/subagent_concurrency/tool_registration/outbox` 重启项相对启动基线持续报告；
  - 全量工作区测试（见下方门禁）通过；新增测试均为确定性、无真实网络/模型/凭据。
- 门禁（2026-12-29）：
  - `cargo fmt --all` 与 `git diff --check` 通过；
  - `cargo clippy --workspace --all-targets --offline -- -D warnings` 通过；
  - `cargo test --workspace --offline --exclude oc-sandbox-native` 通过（lib 113 项，含新增 `settings_live` 4 项；`tests/config_hot_reload.rs` 4 项）；
  - `cargo xtask schema --check` 通过（无协议/schema 漂移）；
  - `cargo xtask check` 通过（fmt/clippy/全量测试含 `oc-sandbox-native`/doc）；
  - 规模：`tests/config_hot_reload.rs` 346 行（≤500）；新增生产模块 14–134 行；既有最大生产文件 `team/shutdown.rs` 400 行、`rpc/service.rs` 389 行、`subagent/manager.rs` 394 行（均 ≤400）；
  - 无新增配置键（配置总数保持 118）、无协议/schema 变更、内置工具保持 47。
- 边界：未实现 `UnitOfWork`/`Projection`、按作用域逐会话 Harness 设置、Provider/MCP/Outbox 实例热重建、配置写 RPC 同步重载；`provider/mcp/outbox/工具注册开关/subagent.max_concurrent` 变更持续报告需重启；无新增配置键（118）、无协议/schema 变更、内置工具 47。
