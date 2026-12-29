# ADR-0025：Harness P2 能力补齐（流式事件、Provider 多模态/搜索、记忆、Hook/审批/Skill、Worktree、MCP）

- 状态：已接受（2026-12-29，用户要求完成全部剩余 Harness P1/P2 后统一验收）
- 日期：2026-12-29
- 决策者：OpenCreative 团队
- 取代：无（关闭设计 16 §4 剩余项）

## 背景

设计 16 与 P1 实施记录仍缺少：模型/工具 token 级流式事件、Provider 多模态与原生搜索、动态模型目录与 prompt cache retention、记忆语义检索与自动提炼、命令 Hook 配置化、审批记忆与 TTL、Skill 工具白名单强制与资源 RPC、Worktree 合并/PR/清理、Cron/后台管理 RPC，以及 MCP OAuth/Sampling/Elicitation/Tasks。

## 决策

1. **流式事件**：新增瞬时事件通道 `event.delta`（`TransientEventNotification`），`ProviderEvent` 的文本/reasoning/工具参数增量在模型流消费时即时广播，不写入 SQLite；持久事件仍由 `event.notify` 与游标补发负责。`turn.submit` 为异步路径，`turn.start` 保持同步便捷语义。
2. **Provider**：`ChatMessage` 升级为多模态 content parts（文本/图片/文件），OpenAI Chat/Responses/Anthropic 适配并按 `ModelCapabilities` 校验；支持配置化的 OpenAI 兼容模型目录刷新（`GET /models` + 静态回退）；支持 provider-native `web_search`；OpenAI Responses 增加可配置 `prompt_cache_retention`。
3. **记忆**：保持 `MemoryRetriever` 端口，新增 OpenAI 兼容 `EmbeddingProvider` 端口与混合检索器（词面 + 向量 + 时间/频次/来源/类型信号），SQLite 持久化向量；turn 完成后经 `MemoryExtractor` 端口按配置自动提炼，复用脱敏与去重。
4. **Hooks**：Hook 端口升级为异步；新增 `SessionStart`/`SessionEnd`/`SubagentStart`/`SubagentStop`；通过 `hooks.commands` 配置命令 Hook（argv、事件、matcher、timeout、cwd、env 白名单、失败策略、输出上限），以 JSON stdin/stdout 交互、exit 2 阻断，显式 opt-in。
5. **审批**：`ApprovalDecision` 扩展 `AllowSession`/`AllowAlways`；审批允许后经 `PermissionRuleWriter` 写入会话/用户作用域规则；审批 TTL 配置化（`permission.approval_ttl_ms`）；新增 `approval.list` 与 `permission.explain` RPC。
6. **Skill**：`load_skill` 在加载时激活 `allowed-tools` 约束，模型工具列表与工具调用校验同步收窄；`SkillCatalog` 增加 `references/`、`scripts/` 资源列举；新增 `skill.list`/`skill.load` RPC；内置示例 Skill 与 provenance 字段。
7. **Worktree**：扩展 `WorktreeGit`/`WorktreeManager` 支持合并、状态、清理与 PR（通过 `gh`/`git` 适配器端口）；新增工具/RPC 并保持脏工作区与任务占用保护。
8. **Cron/后台**：新增 Cron 暂停/恢复/立即执行/更新与列表/删除 RPC；后台任务保留 `interrupt` 恢复语义并补充管理 RPC 与日志/artifact 路径暴露。
9. **MCP**：启用 `rmcp` 的 `auth` 与 `elicitation` feature，HTTP 传输支持 OAuth 客户端凭据（复用 `OAuthState`/`AuthorizationManager`/`AuthClient`）与既有 Bearer 凭据；声明并处理 Sampling/Elicitation（默认拒绝，可注入策略端口）；支持 SEP-2663 Tasks：调用返回 task 时按 `poll_interval_ms` 轮询 `tasks/get` 并遵守取消/超时；声明 Tasks 扩展能力。
10. **不变式**：`PROTOCOL_VERSION=0.1.0`；协议破坏性更新并重新生成 schema；所有新配置进入 `config_definitions` 种子、`HarnessSettings` 与 `RuntimeConfig` 解析；无内部旧格式兼容。

## 后果

- 收益：TUI/桌面端可获得 token 级流式反馈；Provider 支持图片/文件与原生搜索；记忆具备语义召回与自动沉淀；治理层支持命令 Hook、审批记忆与 Skill 白名单；MCP 覆盖 OAuth/Tasks/Sampling/Elicitation。
- 成本：`ChatMessage` 结构变化需要同步三个 Provider、cassette 与相关测试；新增配置与协议 DTO 需要更新种子、schema、TS 生成物与文档；命令 Hook/MCP 交互需要严格的超时与安全测试。
- 风险与缓解：MCP Sampling 默认拒绝并要求显式配置；命令 Hook 默认不执行且 argv 化；Embedding 未配置时自动回退词面检索；流式 delta 不落库、断线以持久事件重同步。

## 验证

- 单元/契约测试：Provider 多模态/原生搜索/模型目录/缓存保留、流式 delta 订阅、记忆向量召回与自动提炼、命令 Hook 阻断/注入/超时、审批记忆落库、Skill 白名单与资源、Worktree 合并/PR、Cron/后台 RPC、MCP OAuth/Tasks/Sampling/Elicitation；
- 全量门禁：`cargo xtask schema`、`cargo fmt --all`、`cargo clippy --workspace --all-targets --offline -- -D warnings`、`cargo test --workspace --offline --exclude oc-sandbox-native`、`cargo doc --workspace --no-deps --offline`。

## 实施结果与剩余边界

- 实施后配置种子 151、内置工具 52；新测试 `*_p2.rs` 全部通过；`PROTOCOL_VERSION` 仍为 `0.1.0`。
- 交互式 MCP 浏览器 OAuth/Elicitation UI、Team 跨重启恢复、Background PTY reattach、Cron pause/resume、子代理 worktree 隔离与 ACP/Sidecar 属于客户端/后续批次边界，已在设计 16 §9 明示，不以最小演示实现冒充完成。
