# 调研与决策：可插拔多引擎 Web Search

- 日期：2026-12-25
- 关联方案：`docs/design/harness/05-工具与执行系统.md`、`docs/design/harness/07-策略审批与安全.md`、`docs/design/harness/14-配置中心与执行环境.md`
- 关联规则：`AGENTS.md` 第 9/10 节、`docs/rules/reference-research.md`
- 决策：将搜索引擎抽象为 `WebSearchProvider` 接口，内置 DuckDuckGo、Brave、Tavily、Exa、Firecrawl、Perplexity 六种实现，由 `CompositeWebSearchBackend` 按配置路由；支持指定具体 provider 或显式配置 `auto`（`ordered` / `round_robin` / `random` + 可配置顺序/失败降级）。默认仍使用免密钥 DuckDuckGo，其余 provider 在设置中配置各自 `api_key` 凭据引用后生效。禁止自写 HTTP/TLS 栈与 HTML 解析器，DDG 页面解析复用成熟 `scraper` crate。

## 1. 问题与约束

1. 当前 `WebSearchBackend` 只有 Brave 单一实现，且 `base_url`/`api_key` 是全局单值，无法在设置中切换多个搜索引擎，也无法为不同引擎保存独立凭据。
2. 本地个人 Agent 需要开箱即用的免密钥搜索（DuckDuckGo），同时允许用户按需启用带 API Key 的主流搜索服务（Brave、Tavily、Exa、Firecrawl、Perplexity）。
3. 所有 provider 必须继续复用统一安全客户端：公网 DNS 校验、禁止环境代理绕过、禁用自动重定向、响应大小上限、超时与取消传播、凭据引用隔离。
4. 不能在用户未选择时静默切换到付费 provider 或产生额外调用；显式选择失败必须 fail loudly，并给出可操作的配置错误。
5. 配置必须进入数据库配置中心并按 `base_url`/`api_key` 分 provider 存放；开发期采用单一基线，允许破坏性更新，不要求保留旧库兼容迁移。
6. 新增 provider 不得修改 `web_search` 工具和 `ToolExecutor`；工具只依赖统一端口，provider 负责协议与响应归一化。

## 2. 全量参考项目调研

调研快照（2026-12-25）：

| 项目 | 提交 |
|---|---|
| aider | `5dc9490` |
| claude-code | `ff48a07` |
| cline | `9989d14` |
| codex | `c38deaa` |
| crush | `815e019` |
| deepseek-harness | `e018ed8b` |
| gemini-cli | `6506765` |
| goose | `bdaead1` |
| openclaude | `02223d9` |
| opencode | `b12e47f1` |
| openhands | `d013c64` |
| pi | `a6f957f` |
| qwen-code | `b41dd701` |
| rig | `96958b7` |

### 2.1 源码级对比

| 项目 | 证据路径 | 搜索抽象与内置实现 | 认证/选择/失败策略 | 可借鉴与不采用 |
|---|---|---|---|---|
| **openclaude** | `src/tools/WebSearchTool/providers/{types,index,duckduckgo,brave,tavily,exa,firecrawl,bing,jina,mojeek,linkup,you}.ts`；`src/tools/firecrawl/client.ts` | `SearchProvider { name, isConfigured, search }`；内置 DuckDuckGo、Brave、Tavily、Exa、Firecrawl、Bing、Jina、Mojeek、Linkup、You 等 15+ provider；共享 `normalizeHit` 与域名过滤 | `auto` 按优先级尝试，显式模式失败即报错；凭据来自环境变量；DDG 检测 anomaly/429 并给出切换后端提示；超时/AbortSignal 贯穿；Firecrawl 校验 `success` 与 `data` 信封 | 采用 provider 注册表、显式模式 fail-fast、DDG 限流识别、统一结果归一化；不采用自动 fallback（可能产生未预期费用）与 15+ 全量内置 |
| **opencode** | `packages/core/src/websearch.ts`；`packages/core/src/plugin/websearch/{provider,index,tavily,exa,firecrawl,perplexity,parallel}.ts`；`packages/schema/src/config/websearch.ts` | `WebSearch` 服务 + `ProviderImplementation` 插件；内置 Exa、Firecrawl、Parallel、Perplexity、Tavily、TinyFish；`provider` 可显式或 `random` | 凭据通过 integration/connection resolve；401/403 直接暴露，429/402/432 进入 cooldown 并可在 random 模式换 provider；未配置密钥的 provider 不出现在可用列表；使用 `retry-after` | 采用 provider 接口 + 显式选择 + 凭据端口 + 缺少密钥时不静默降级；不采用 random 负载均衡与 MCP 内嵌解析（当前无需） |
| **deepseek-harness** | `packages/web/web/src/{types,index}.ts`；`packages/web/web-search-deepseek/src/provider.ts`；`packages/web/web-deepseek-api/src/search.ts` | `ctx.web` 服务注册 `WebSearchProvider { id, title, available(), ready(), search() }`；DeepSeek 官方搜索与独立 Search API provider | 配置显式 `searchProvider`，缺省仅一个可用 provider 时自动选择；缺失/不可用/多个可用均有结构化 `WEB_*` 错误；设置变更下一次调用生效 | 采用显式 provider 选择、`available/requires credential` 元数据、结构化错误与不依赖注册顺序；不采用其“多可用自动歧义”机制 |
| **qwen-code** | `packages/core/src/tools/web-search-backend.ts`、`web-search.ts`、`web-search-dashscope.ts`、`web-search-subscription.ts` | `WebSearchBackend` 接口 + `DashScopeWebSearchBackend`/`SubscriptionWebSearchBackend`；输入按 backend 类型配置端点、凭据与超时 | 主模型 provider 推导或显式配置；allowedHosts 白名单；总超时覆盖重试；每会话配额；backend 错误映射统一 `ToolErrorType`；结果截断与安全 footer 由工具层统一负责 | 采用“工具负责权限/格式化/截断，backend 只负责一次搜索”的职责边界、统一超时与预算、错误分类；不采用 provider-native 绑定 |
| **crush** | `internal/agent/tools/search.go`、`web_search.go`、`search_test.go` | 内置 DuckDuckGo Lite HTML 解析：`a.result-link` + `td.result-snippet`；`cleanDuckDuckGoURL` 解 `uddg` 重定向 | 202 / anomaly 页面明确识别为限流；结果最多 20；随机化浏览器请求头；tests 覆盖 202、200 anomaly、正常页面解析 | 采用 DDG URL 解码、202/anomaly 识别与 20 条上限；不采用随机伪装 UA（透明 UA，必要时由用户切换 API 引擎） |
| **gemini-cli** | `packages/core/src/tools/web-search.ts`、`packages/core/src/utils/fetch.ts` | 仅 Gemini grounding 原生搜索，无外部 provider 注册表 | 60s 总超时覆盖重试；AbortSignal；grounding chunks 归一化；不可信内容包装 | 采用总超时/取消与不可信输出；不采用 provider-native-only 方案 |
| **codex** | `codex-rs/tools/src/tool_spec.rs`；`codex-rs/core/src/search_mcp.rs`；`codex-rs/core/src/web_search.rs` | Responses `web_search` server tool 与受管搜索 MCP；无本地多引擎适配器 | `web_search_mode` 控制 disabled/cached/live；按模型路由与权限决定可用性 | 未来可作为 provider-native 后端接入；本轮不内置 |
| **goose** | `crates/oi-kit-provider-types/src/conversation.rs`；provider 搜索配置 | provider-native `web_search` 工具，无本地引擎注册表 | 搜索能力随模型 provider 提供；无独立 API Key 配置模型 | 不直接适用于多引擎切换 |
| **cline** | `sdk/examples/plugins/web-search.ts`；`sdk/packages/llms/src/providers/vendors/{openai,google,vertex}.ts` | 示例插件用 Exa REST API 注册 `web_search`；主流程把搜索意图翻译为 provider 原生工具 | 插件从 `EXA_API_KEY` 读取密钥；provider 不支持时返回明确能力错误 | 采用“一个 provider 一个适配器 + 工具由注册表暴露”的思路；不把 Exa 写死在核心 |
| **openhands** | 浏览器/会话事件相关源码 | 以浏览器/computer-use 能力为主，未见本地搜索 provider 注册表 | 搜索动作通过浏览器或外部扩展完成 | 浏览器工具未来独立设计，不作为文本搜索后端 |
| **pi** | `packages/coding-agent`、`packages/ai` | 未内置通用本地搜索 provider；能力由扩展/MCP 提供 | 极简内核，不绑定搜索 API | 搜索不应进入 AgentLoop 内核；继续由工具 + provider 端口提供 |
| **rig** | provider 扩展与 `rig-cassette` 的 `web_search_citations` | provider-native 搜索/引用事件，无独立多引擎注册表 | 搜索作为 provider 流事件进入会话；录制回放用于测试 | 未来 provider-native 结果可映射进统一响应；本轮不引入 rig 依赖 |
| **aider** | 源码未发现独立 web search 实现 | 无本地搜索 provider | 无对应能力 | 无直接可借鉴实现，排除 |
| **claude-code** | 参考快照为配置/文档/CHANGELOG（`examples/settings/README.md`、`CHANGELOG.md`） | WebSearch 为内置工具，支持 MCP 搜索与权限策略；无公开 provider 源码 | 会话级搜索预算、权限 deny/auto、MCP 搜索回退相关文档记录；无源码级 provider 实现 | 仅借鉴权限/预算/不可信输出原则，不作为 provider 协议源码证据 |

### 2.2 横向模式总结

1. **统一抽象**：成熟项目均将“工具展示/权限/预算”与“provider 协议调用”分离（Qwen `WebSearchBackend`、DeepSeek `WebSearchProvider`、OpenClaude `SearchProvider`、OpenCode `ProviderImplementation`）。
2. **显式选择优先，auto 必须显式开启**：DeepSeek 与 OpenCode 都支持显式 provider；OpenClaude 的 `auto` 是唯一允许自动串联的模式，并明确写入注释说明“只有 auto 才静默 fallthrough”。OpenCreative 默认仍使用具体 provider（DuckDuckGo），只有用户将 `provider` 设为 `auto` 时才启用多 provider 选择与失败降级。
3. **凭据独立**：OpenCode 通过 integration/credential 解析；OpenClaude 使用各 provider 独立环境变量；本地 Agent 继续使用已有 `credential:env/*` / `credential:file/*` 端口，不把明文写入配置。
4. **输出归一化**：各项目都统一为 `title/url/description/source` 并限制结果数；HTML 抓取必须使用解析器（Crush 用 Go `html`，OpenClaude 用 `duck-duck-scrape`）。OpenCreative 采用 Rust 成熟 `scraper` crate 解析 DDG HTML，禁止正则清洗。
5. **失败可操作**：限流/认证/协议错误应分类；DDG 202 与 anomaly 页面不能当作空结果。

### 2.3 候选开源组件/SDK 对比

| 能力 | 候选 | 版本/许可证/现状 | 结论与理由 |
|---|---|---|---|
| HTTP 客户端 | `reqwest`（已有 workspace） | `0.12.28`，MIT/Apache-2.0，持续维护 | **采用**；复用 `PublicOnlyResolver`、禁用代理/重定向、流式有界读取与取消。 |
| HTML 解析/选择器 | `scraper` | `0.29.0`，ISC，基于 html5ever 的成熟 CSS 选择器库 | **采用**；仅用于 DuckDuckGo HTML/Lite 结果解析，不手写正则或标签扫描。 |
| 多引擎搜索库 | `websearch` | `0.1.1`，MIT；0.x 早期版本，内部新建 `reqwest::Client`，无 SSRF resolver/取消/凭据端口 | 不采用；无法满足安全与统一预算，且生产验证不足。 |
| DuckDuckGo SDK | `duckduckgo` | `0.3.5`，MIT；`Browser` 内部私有 `reqwest 0.13` 客户端，Builder 仅支持 UA/cookie/proxy，无法注入 SSRF resolver/no-proxy/no-redirect；`lite_search` 使用无界 `.text()`、无取消/状态码/anomaly 识别，且返回未解码 `uddg` 链接 | 不采用为核心 provider 传输层；核心路径继续使用共享 `reqwest 0.12` 安全客户端 + `scraper 0.29` 解析。TUI/SDK 可复用 provider 元数据，但不应绕过同一安全边界。 |
| Tavily SDK | `tavily` | `4.1.0`，MIT；依赖 `reqwest 0.13`，自带重试与字面 API Key，无法注入本项目安全客户端 | 不采用第三方 SDK；**Tavily 协议本身由内置 `TavilySearchProvider` 完整支持**（`provider=tavily` + `tools.web_search.tavily.api_key`），复用统一凭据/安全/取消层。 |
| JSON 编解码 | `serde` / `serde_json`（已有） | 生态标准 | **采用**。 |
| 凭据包装 | `secrecy`（已有） | 已用于凭据端口 | **采用**；provider 仅通过 `CredentialProvider` 解析。 |

> 说明：各搜索 API 的请求路径、认证头和响应字段属于 provider 适配器职责；本项目只编写协议适配与响应映射，不重写 HTTP/TLS、HTML 解析、重试框架或密钥存储。自动重试暂不内置，避免对付费搜索产生重复计费；由上层未来统一重试策略编排。

### 2.4 auto 选择策略补充调研（2026-12-25）

| 项目 | 策略源码证据 | 关键机制 | 借鉴与取舍 |
|---|---|---|---|
| **openclaude** | `src/tools/WebSearchTool/providers/index.ts:185-250` | `auto` 按固定优先级遍历已配置 provider；单个 provider 失败记录错误后继续下一个；`AbortError` 立即终止不降级；显式模式失败即抛错；保留“过滤后为空”的候选结果 | 采用“显式 auto 才降级、取消立即停止、失败汇总、单候选保留原始错误”；不采用隐式默认 auto |
| **opencode** | `packages/core/src/websearch.ts:145-245` | `random` 模式随机选 provider，429/402/432 或 MCP 配额错误进入 cooldown 并切换到未尝试 provider；401/403 直接暴露；按 session 保持 affinity | 采用可用性过滤 + 尝试集合 + 失败切换 + 不重复尝试同一 provider；cooldown/会话亲和作为后续扩展，不在本轮引入内存状态 |
| **deepseek-harness** | `packages/web/web/src/index.ts:285-330` | 显式 `searchProvider`；缺省仅一个可用 provider 才自动选择；多个可用返回 `WEB_PROVIDER_AMBIGUOUS` | 采用 `is_available` 本地可用性检查与结构化“无可用 provider”错误；不采用歧义自动挑选 |
| **qwen-code / gemini-cli** | `packages/core/src/tools/web-search-backend.ts`、`web-search.ts` | 单 backend + 总超时覆盖重试/调用；每会话配额；错误统一映射 | 采用单次搜索总超时预算；不将多 provider 逻辑塞进工具或 AgentLoop |

决策：新增 `provider=auto` 显式模式，策略枚举为 `ordered`（按配置顺序依次尝试，失败切换下一个，即顺序重试/降级）、`round_robin`（轮询起点后循环尝试）、`random`（随机起点后循环尝试）；`auto.order` 可配置候选顺序；仅尝试本地可用（凭据可解析）的 provider；每次搜索总超时覆盖全部尝试；单个候选失败返回原始错误类型，多候选失败返回聚合错误；本轮不实现同 provider 重试与 cooldown，避免重复计费。

## 3. 方案选项

1. **保持单 backend，只换 URL/Key**：无法同时保留多引擎参数，也无法在设置中切换；拒绝。
2. **显式 provider 注册表 + 路由后端（采用）**：
   - `WebSearchProvider` 为单引擎接口（`id()` + `search()`）；
   - `CompositeWebSearchBackend` 实现现有 `WebSearchBackend`，按请求中的 provider id 路由；
   - `WebSearchTool` 只读取当前选择的 provider 配置并构造请求；
   - 默认 DuckDuckGo（免密钥），其余 provider 需配置各自凭据；具体 provider 模式失败不自动切换。
   - 新增显式 `provider=auto`：按 `auto.strategy`（`ordered`/`round_robin`/`random`）与 `auto.order` 在可用 provider 间选择，失败可按策略切换；auto 不会隐式开启。
3. **无条件隐式 auto / 默认随机**：会产生不可预期付费调用与不可审计行为；拒绝，auto 必须由用户显式配置。

## 4. 目标设计

### 4.1 接口与路由

```rust
pub enum WebSearchProviderId {
    DuckDuckGo,
    Brave,
    Tavily,
    Exa,
    Firecrawl,
    Perplexity,
}

pub trait WebSearchProvider: Send + Sync {
    fn id(&self) -> WebSearchProviderId;
    fn search(
        &self,
        request: WebSearchRequest,
        cancel: CancelToken,
    ) -> WebFuture<'_, Result<WebSearchResponse, WebSearchError>>;
}

pub trait WebSearchBackend: Send + Sync {
    fn search(
        &self,
        request: WebSearchRequest,
        cancel: CancelToken,
    ) -> WebFuture<'_, Result<WebSearchResponse, WebSearchError>>;
}
```

- `CompositeWebSearchBackend` 持有 `BTreeMap<WebSearchProviderId, Arc<dyn WebSearchProvider>>`，实现 `WebSearchBackend`；未知 provider 返回 `UnsupportedProvider`。
- `BuiltinToolDeps::default().web_search` 装配全部内置 provider，共享一个安全 `reqwest::Client` 与一个 `CredentialProvider`。
- provider 元数据（展示名、是否需要密钥、默认端点、环境变量名）由 `WebSearchProviderId` 提供，供未来 Settings UI 与 RPC 展示。

### 4.2 内置 provider 协议

| provider | 默认端点 | 凭据 | 请求 | 响应映射 |
|---|---|---|---|---|
| DuckDuckGo | `https://html.duckduckgo.com/html/` | 无 | GET `q`、`kl=wt-wt`，`Accept: text/html` | `scraper` 解析 HTML（`div.result`/`a.result__a`/`.result__snippet`）与 Lite（`a.result-link`/`td.result-snippet`）；解 `uddg` 重定向；202/anomaly → `RateLimited` |
| Brave | `https://api.search.brave.com/res/v1/web/search` | `X-Subscription-Token` | GET `q`、`count` | `web.results[].{title,url,description}` |
| Tavily | `https://api.tavily.com/search` | `Authorization: Bearer` | POST JSON `query`、`max_results`、`search_depth=basic`、`include_answer=false` | `results[].{title,url,content/snippet}` |
| Exa | `https://api.exa.ai/search` | `x-api-key` | POST JSON `query`、`numResults`、`type=auto`、`contents.highlights=true` | `results[].{title,url,highlights[],summary/text}`，最多拼接 3 条 highlight |
| Firecrawl | `https://api.firecrawl.dev/v2/search` | `Authorization: Bearer` | POST JSON `query`、`limit` | 校验 `success=true` 与 `data.web[].{title,url,description}` |
| Perplexity | `https://api.perplexity.ai/search` | `Authorization: Bearer` | POST JSON `query`、`max_results` | `results[].{title,url,snippet}` |

公共行为：

- 所有端点先经 `parse_public_url` 校验；HTTP 请求复用 `SearchHttp`（`public_client_builder`：禁用自动重定向、禁用环境代理、`PublicOnlyResolver`）。
- 响应体上限 2 MiB；JSON 错误体上限 8 KiB；统一 `401/403 → Auth`、`429 → RateLimited{retry_after_ms}`、其它非 2xx → `HttpStatus`。
- 统一 `CancelToken` + 总超时 `execute_budgeted`；查询非空、结果数 `1..=20`；响应的 `truncated` 表示原始结果超过上限。
- 结果统一归一化 `title/url/description/source`；输出仍附加不可信外部内容提示并进入 `ToolExecutor` 策略/审批/截断/Spill 管线。
- 凭据只从 `CredentialProvider` 解析；缺密钥/解析失败/404 等返回明确错误，不自动切换 provider。
- 具体 provider 模式保持 fail-fast；`auto` 模式先做本地 `is_available`（凭据可解析）过滤，再按策略尝试候选，取消立即停止，单次搜索总超时覆盖全部尝试；结果响应 `provider` 为实际成功引擎。

### 4.3 配置中心与单一基线

全局配置：

- `tools.web_search.provider`：枚举 `auto|duckduckgo|brave|tavily|exa|firecrawl|perplexity`，默认 `duckduckgo`
- `tools.web_search.timeout_ms`（默认 30000）
- `tools.web_search.max_results`（默认 10，最大 20）
- `tools.web_search.auto.strategy`：枚举 `ordered|round_robin|random`，默认 `ordered`
- `tools.web_search.auto.order`：字符串数组，默认 `["duckduckgo","brave","tavily","exa","firecrawl","perplexity"]`

每 provider 独立配置：

- `tools.web_search.duckduckgo.base_url`
- `tools.web_search.{brave,tavily,exa,firecrawl,perplexity}.base_url`
- `tools.web_search.{brave,tavily,exa,firecrawl,perplexity}.api_key`（`credential_ref`，默认 `credential:env/<PROVIDER>_API_KEY`）

单一 `baseline` 基线直接包含上述 16 条 Web 搜索配置种子（5 条全局选择/预算 + 11 条 provider 端点/凭据）；开发期允许破坏性更新，不保留旧 `tools.web_search.base_url`/`api_key` 兼容键和 v2+ 增量迁移。检测到旧多版本开发库时 runner 明确拒绝并提示删除重建；`RuntimeConfig::resolve()` 解析 `WebSearchSelection` 与 `WebSearchAutoSettings`。

### 4.4 关键不变量

1. 所有 provider 实现同一 `WebSearchProvider` 接口；新增引擎只需新增适配器并注册，不修改工具层。
2. `WebSearchTool` 不包含具体 provider 分支；只按 `WebSearchSelection` 与 `WebSearchSettings` 构造“具体 provider”或“auto 候选目标列表”。
3. 默认请求不得访问网络凭据；DuckDuckGo 是唯一免密钥默认；选择带密钥 provider 但未配置有效凭据时必须失败并给出可操作错误。
4. 任何 provider 都不得绕过 `SearchHttp` 直接构造无 SSRF 校验的 `reqwest::Client`。
5. 配置写入/迁移过程不得记录明文 API Key；只保存 `credential:` 引用。
6. auto 模式下 `auto.order` 不允许为空或重复；可用性检查不得发起网络请求；取消必须终止后续候选尝试。

## 5. 测试与验收

- **Provider 协议契约**：DDG HTML/Lite 解析与 `uddg` 解码；Brave/Tavily/Exa/Firecrawl/Perplexity 请求方法、路径、认证头、JSON body 与响应归一化；Firecrawl `success=false`、非法 JSON、429/401 错误分类。
- **路由与元数据**：`CompositeWebSearchBackend` 正确分发 6 个内置 provider，未知 provider 返回 `UnsupportedProvider`，`providers()` 元数据完整；auto 的 ordered 降级、round_robin 起点轮转、random 仅选可用 provider、聚合错误与取消传播。
- **安全/预算**：私网/内部端点被拒绝；超时与取消；响应超过 2 MiB 拒绝；结果截断；DDG 202 与 anomaly 页面识别为限流。
- **配置/基线**：baseline 种子默认值与 `HarnessSettings::default()` 一致；provider/auto 覆盖解析；旧兼容键不存在；旧多版本开发库被明确拒绝。
- **工具契约**：`web_search` 输出的不可信提示、provider 展示名、失败信息与统一 `ToolExecutor` 管线不回归。
- **全量质量门**：`cargo fmt --all`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`、`cargo xtask schema --check`、`cargo xtask check`。

## 6. 不采纳项与后续

- 不默认开启 `auto`；`auto` 必须显式配置。本轮不实现同 provider 重试、provider cooldown/熔断、跨调用会话亲和；后续可作为独立调度策略引入，避免重复计费与隐藏状态。
- 暂不内置 Parallel、TinyFish、Jina、You、Linkup、Mojeek、Bing、Serper、SearXNG、provider-native 搜索；`WebSearchProvider` 接口已为后续扩展留出位置（Bing 新用户 API 已退役，不列入默认候选）。
- 不实现浏览器自动化搜索；浏览器工具后续独立设计。
- 不将自写 HTML 解析、HTTP 客户端或第三方 Tavily SDK 引入本组件；Tavily 协议由内置 `TavilySearchProvider` 支持。
