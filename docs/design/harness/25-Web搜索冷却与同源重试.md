# 25 Web 搜索 Provider 冷却与同源重试

- 状态：已实施（2026-12-30）
- 关联调研：`docs/research/20261230-web-search-cooldown.md`
- 关联 ADR：`docs/adr/0034-web-search-cooldown.md`
- 范围：`config_system`（2 条新键）、`migrations/seeds/web_search.rs`、`runtime_config/resolver/web_search.rs`、`harness/web/{types,settings,search/router}.rs`、`harness/tools/web/search.rs`、测试与文档。

## 1. 目标与非目标

- 目标：
  1. auto 模式 provider 失败后进入进程内冷却，冷却期内后续搜索优先跳过该 provider；所有候选均冷却时软回退到原候选顺序（不返回硬错误）。
  2. 同一 provider 内先做有界同源重试（默认 1 次，可配置 0..=3），仍失败才降级到下一个候选并记录冷却；成功清除该 provider 冷却。
  3. `cooldown_ms`（默认 60000，0..=3600000）与 `max_retries`（默认 1，0..=3）进入配置中心并支持作用域覆盖；时钟通过 `Clock` 端口注入以支持确定性测试。
- 非目标：跨进程共享冷却；显式 provider 模式冷却；基于 Retry-After 的精确冷却（仍由 provider 适配器返回 `RateLimited` 错误，路由器统一按配置冷却）；指数退避。

## 2. 路由流程

```text
search_auto:
  candidates = 可用且已注册的 provider（按 auto.targets）
  usable = candidates 中未在冷却期内的项
  if usable 为空: usable = candidates（软回退）
  按 strategy(ordered/round_robin/random) 旋转 usable
  run_candidates(request, usable):
    for candidate in usable:
      for attempt in 0..=max_retries:
        if deadline 耗尽: 记录失败并结束
        provider.search(...):
          Ok -> clear_cooldown(id); return Ok
          Cancelled -> return Err(Cancelled)
          Timeout -> return Err(Timeout)
          Err(e):
            若还有重试次数且未超时: continue（同源重试）
            记录 cooldown(id, now + cooldown_ms)（cooldown_ms=0 时忽略）
            记录失败摘要; 进入下一个候选
```

## 3. 配置与类型

| 键 | 类型 | 默认 | 约束 | 说明 |
|---|---|---|---|---|
| `tools.web_search.auto.cooldown_ms` | duration_ms | 60000 | 0..=3600000 | provider 失败冷却时间；0 关闭 |
| `tools.web_search.auto.max_retries` | integer | 1 | 0..=3 | 同一 provider 额外重试次数 |

- `WebSearchAutoSettings { strategy, order, cooldown_ms, max_retries }`；`WebSearchAutoRequest` 同步携带二者。
- `CompositeWebSearchBackend` 新增 `clock: Arc<dyn Clock>` 与 `cooldowns: Mutex<BTreeMap<WebSearchProviderId, u64>>`；新增 `from_providers_with_clock`（`from_providers`/`builtin` 使用 `SystemClock`）。

## 4. 测试与验收

- `tests/web_search_cooldown.rs`：失败 provider 冷却期内跳过、到期后重试；同源重试成功时不降级；全部冷却时软回退并恢复。
- 回归：`web_search_config`、`runtime_config`、`web_tools`、`web_search_routing` 与全量门禁。
