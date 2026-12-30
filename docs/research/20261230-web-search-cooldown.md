# 调研与决策：Web 搜索 Provider 冷却与同源重试

- 日期：2026-12-30
- 关联设计：`docs/design/harness/25-Web搜索冷却与同源重试.md`
- 关联 ADR：`docs/adr/0034-web-search-cooldown.md`
- 关联规则：`AGENTS.md` 第 9、10 节、`docs/rules/reference-research.md`
- 用户要求：继续推进剩余清单中的“搜索 provider 同源重试与 cooldown”。

## 1. 问题与约束

- 现状：`CompositeWebSearchBackend` 在 auto 模式下按 `strategy` 依次/轮询/随机尝试候选 provider，失败后直接切换下一个；没有失败冷却记忆与同 provider 重试，导致高延迟/限流 provider 在每次搜索都被优先重试，或瞬时失败直接降级到下一个 provider。
- 主流实践：OpenCode `websearch.ts` 对 provider 失败记录 cooldown；Codex/Qwen/Grok 等对搜索/网络调用采用失败退避或同源重试；OpenAI Agents SDK/PydanticAI 强调有界重试与可配置超时。参考本仓 `docs/research/20261225-web-search-providers.md` 中“cooldown/半开探测思路”后续项。
- 约束：不新增依赖；新增阈值进入配置中心（seed + RuntimeConfig + HarnessSettings + 作用域 overlay + 校验）；`PROTOCOL_VERSION` 不变（无协议变更）；冷却必须使用注入时钟以支持确定性测试；冷却为软冷却（全部候选均在冷却时仍按原顺序尝试，避免完全不可用）；取消/总超时语义保持不变。

## 2. 本地参考 Agent 全量调研（快照 2026-12-30）

| 项目 | 提交号 | 相关性 | 证据/检查路径 | 采用与否 |
|---|---|---|---|---|
| opencode | `b12e47f1` | 高 | `packages/core/src/websearch.ts`（provider 失败 cooldown）、`packages/core/src/tool/plugin/websearch.ts`（搜索工具错误处理） | **采用**：provider 级失败冷却；**不采用**：固定硬编码时长（本项目配置化） |
| codex | `c38deaa` | 中 | `codex-rs` provider 重试/退避、`tools` 错误处理 | 采用：有界重试思路；实际搜索实现不在本轮复用 |
| qwen-code | `b41dd701` | 中 | `packages/core/src/utils/retryErrorClassification.ts`、web 搜索工具 | 采用：重试分类/有界重试思想 |
| grok-build | `2bdd1d6` | 中 | `crates/common/xai-tool-runtime` 工具错误/重试 | 采用：错误边界与重试策略分离思路 |
| openclaude | `02223d9` | 低 | 检索 web search | 无 cooldown 专项实现；排除 |
| deepseek-harness / minimax-code / rig / pi / crush / cline / gemini-cli / aider / goose / openhands / claude-code / system-prompts-leaks | 见快照 | 低 | 各仓检索 `websearch`/`cooldown`/`retry` | 无直接可复用实现或仅提示词语料；已检查排除 |

## 3. 网络检索记录（2026-12-30）

| 来源 | 结论 |
|---|---|
| `https://arxiv.org/abs/2210.03629`（ReAct，HTTP 200） | 工具失败也是观察，应在策略内重试/降级 |
| `https://arxiv.org/abs/2407.01502`（AI Agents That Matter，HTTP 200） | 成本与延迟可控；避免对已知失败 provider 反复重试 |
| `https://raw.githubusercontent.com/openai/openai-agents-python/main/README.md`、`https://raw.githubusercontent.com/pydantic/pydantic-ai/main/README.md`（HTTP 200） | 重试有界、超时可配置是主流工程实践 |
| Claude Code / Codex 官方文档 | 本轮抓取 TLS 失败；使用本地 `references/` 源码为准 |

## 4. 外部 Agent 框架对比

LangGraph/AutoGen 等无内建 Web 搜索路由冷却；AgentScope Toolkit 与 PydanticAI 通过能力/工具层可插拔实现重试。本项目定位为 `CompositeWebSearchBackend` 内部策略（端口不变），复用现有 `WebSearchProvider` 适配器。

## 5. 理论基础与标准映射

| 来源 | 结论 | 落地 |
|---|---|---|
| ReAct（arXiv:2210.03629） | 失败观察驱动下一动作 | 单 provider 重试后失败再降级 |
| Circuit Breaker/Cooldown（工程实践） | 失败后短期跳过以避免放大故障 | provider 级 `cooldown_ms` 软冷却，成功后清除 |
| HTTP Retry-After（RFC 9110） | 服务端可声明等待时间 | 继续由 provider 适配器将 429 映射为带 `retry_after_ms` 的错误；路由器仅做本地冷却 |

## 6. 候选组件成熟度矩阵

无新增依赖：复用 `std::sync::Mutex`、`std::collections::BTreeMap`、`Clock` 端口、`uuid`；不引入 `backoff` 等重试 crate（路由层只需简单有界循环）。

## 7. 方案对比与推荐

1. **方案 A（推荐）**：`WebSearchAutoRequest`/`WebSearchAutoSettings` 新增 `cooldown_ms` 与 `max_retries`（配置键 `tools.web_search.auto.cooldown_ms` 默认 60000、`tools.web_search.auto.max_retries` 默认 1，上限分别为 3600000/3）；`CompositeWebSearchBackend` 持有注入 `Clock` 与 provider 冷却表；auto 模式优先过滤冷却中 provider（全冷却时软回退原候选）；单 provider 失败按 `max_retries` 同源重试，最终失败记录冷却，成功清除冷却；构造器新增 `from_providers_with_clock` 供确定性测试。
2. **方案 B（硬冷却）**：全部候选冷却时直接返回 `NoAvailableProvider`。体验差，不采用。
3. **方案 C**：仅在 provider 内部做重试（不改路由）。无法跨搜索共享失败冷却，不满足清单。

## 8. 用户确认

Default 模式下选项式提问不可用（历史已记录）；用户明确要求继续剩余清单，按规则记录并采用方案 A。

## 9. 实现边界与风险

- 配置：新增 2 条种子（配置总数 177 → 179）；`WebSearchAutoSettings` 增加字段并在 `WebSearchSettings::validate` 校验上限；resolver 解析 `u64/u32` 越界报 `invalid_value`。
- 路由：`WebSearchAutoRequest` 携带 `cooldown_ms/max_retries`；`CompositeWebSearchBackend` 新增 `clock`、`cooldowns: Mutex<BTreeMap<Id,u64>>`、`from_providers_with_clock`；`search_auto` 选候选前过滤冷却并保留全冷却软回退；`run_candidates` 对同 provider 尝试 `1+max_retries` 次、成功清冷却、最终失败记冷却；`Cancelled`/`Timeout` 语义保持原样（直接返回，不记冷却）。
- 风险：冷却表仅在进程内（重启清空，符合本地单进程架构）；并发搜索共用 Mutex 短临界区；`cooldown_ms=0` 完全关闭冷却；显式 provider 模式不走冷却（只影响 auto）。
- 测试：`tests/web_search_cooldown.rs` 覆盖冷却跳过与到期重试、同源重试优先于降级、全冷却软回退；`tests/web_search_config.rs`/`runtime_config.rs`/`web_tools.rs`/`web_search_routing.rs` 回归。

## 10. 验收

- 上述测试全部通过；`cargo fmt --check`、`cargo clippy --workspace --all-targets --offline -- -D warnings`、`cargo doc --workspace --no-deps --offline`、`cargo test --workspace --offline --exclude oc-sandbox-native`、`cargo xtask schema --check` 通过。
