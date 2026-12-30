# ADR-0034：Web 搜索 Provider 冷却与同源重试

- 状态：已接受（2026-12-30）
- 调研：`docs/research/20261230-web-search-cooldown.md`
- 设计：`docs/design/harness/25-Web搜索冷却与同源重试.md`

## 决策

1. 新增配置 `tools.web_search.auto.cooldown_ms`（默认 60000，0..=3600000）与 `tools.web_search.auto.max_retries`（默认 1，0..=3），进入配置种子（177 → 179）、RuntimeConfig、HarnessSettings 与作用域 overlay。
2. `CompositeWebSearchBackend` 持有注入 `Clock` 与进程内 provider 冷却表；auto 模式优先跳过冷却中 provider，全部冷却时软回退；同一 provider 按 `max_retries` 有界重试，最终失败记冷却，成功清除；`Cancelled`/`Timeout` 直接返回不记冷却。
3. 新增 `from_providers_with_clock` 允许测试注入 `ManualClock`；生产默认 `SystemClock`。
4. 不新增依赖、协议变更或数据库变更。

## 不变式与后果

- 冷却只影响 auto 候选排序，不改变显式 provider 模式；`cooldown_ms=0` 完全关闭冷却；全冷却时仍会尝试（避免单 provider 永久不可用）。
- 同源重试受总超时 `timeout_ms` 约束；不会在超时后继续重试。
- 冷却表为进程内状态，重启清空；不持久化（本地单进程运行时足够）。
- 已同步 `docs/design/harness/README.md`、`docs/adr/README.md` 与 `docs/standards/agent-verified-components.md`。
