# 调研：grep/glob 内置工具复用 ripgrep 引擎与其它内置工具评估

- 日期：2026-12-25
- 关联设计：`docs/design/harness/05-工具与执行系统.md`
- 参考快照：`claude-code@ff48a07d3757`、`codex@c38deaad7415`、`opencode@b12e47f12dbd`、`pi@a6f957f279b5`、`gemini-cli@65067659da4d`、`deepseek-harness@e018ed8b99ec`、`openclaude@02223d95c6c8`、`goose@bdaead165409`
- 结论：采用 ripgrep 官方引擎 crate（`ignore` + `grep-searcher` + `grep-regex`）实现 grep/glob；保留 `SearchBackend` 端口，后续打包阶段可切换 bundled `rg` CLI 后端

## 问题与约束

1. 用户指出内置 `grep` 等工具可直接复用成熟开源实现（提到“rig-grep”与 Claude Code 的做法），要求调研其它内置工具的同类方案。
2. 现状问题：原 `grep` 仅支持字面 `contains`，不识别 `.gitignore`/`.ignore`/`.rgignore`，不跳过隐藏/版本库目录，不支持正则、上下文、glob 排除，且把所有文件路径先收集进内存；原 `glob` 仅靠 `walkdir` 遍历，同样不遵循忽略规则。
3. 约束：保持 `ToolRegistry`/`ToolContext` 现有接口；所有搜索必须受工作区路径边界、取消、输出上限与统一审批管线约束；测试不依赖本机是否安装 `rg`。
4. 规范要求：优先复用官方/高 star 开源组件；关键设计先调研 `references/`；领域逻辑保持 trait/port 可替换。

## 事实核查：名称与主流实现

- 不存在名为 **`rig-grep`** 的 Claude Code 组件（`rig` 是 Rust LLM 框架）。Claude Code、OpenCode、Pi、Gemini CLI、DeepSeek Harness 等实际使用的是 **ripgrep（`rg`）**，作者 BurntSushi；其核心 crates 为 `ignore`、`grep-searcher`、`grep-regex`、`grep-printer`、`grep-matcher`。
- Claude Code 打包/内嵌 ripgrep 并通过单一搜索进程执行 Grep/Glob；CHANGELOG 记录 `USE_BUILTIN_RIPGREP=0` 可改用系统 `rg`，Grep/Glob 遵循 `.ignore` 与 `.rgignore`，并记录过 Windows CRLF、符号链接、目录重建等 ripgrep 集成修复；公开类型定义也明确 “Grep and file suggestions honor `.ignore` and `.rgignore` without Git”。
- OpenCode 在 `packages/core/src/ripgrep.ts` 封装 `rg`：`--no-config --json --hidden --no-messages`、`--fixed-strings`、`--ignore-case`、`--glob`、`--files`，解析 JSON 事件并限制单行/子匹配数量，超限时提前终止子进程。
- Pi 的 `packages/coding-agent/src/core/tools/grep.ts` 使用 `ensureTool("rg")`，参数为 `--no-config --json --line-number --color=never --hidden`，支持 regex/literal/ignoreCase/glob/context/limit，解析 `match`/`context` 事件并做行截断与字节截断。
- Gemini CLI 提供 `grep_search_ripgrep` 工具（`packages/core/src/tools/ripGrep.ts`），优先 bundled `rg`，其次校验受信任系统路径；参数覆盖 include/exclude、names_only、case_sensitive、fixed_strings、context/before/after、no_ignore、max_matches_per_file、total_max_matches。
- DeepSeek Harness 的 `packages/util/ripgrep` 只使用打包的 ripgrep（`@vscode/ripgrep` 或单文件 sidecar），每次调用追加 `--no-config`，流式读取 stdout 并在到达上限时提前终止，不依赖系统 `rg`。
- OpenClaude 的 `src/utils/ripgrep.ts` 支持 `system | builtin | embedded` 三种模式，默认 `@vscode/ripgrep`，同样 `--no-config`。
- Codex 的文件搜索（`codex-rs/file-search`）使用 `ignore::WalkBuilder` + `ignore::overrides::OverrideBuilder` 做 gitignore 感知遍历，再用 `nucleo` 模糊匹配路径；发布包同时携带 `rg` 二进制（`scripts/codex_package/ripgrep.py`）。
- Goose 使用 `ignore` crate 解析 `.gitignore`/`.ignore`（`goose/src/hints/*`）；grep 场景交给 shell 或 `rg`。

## 对比表

| 项目 | 机制 | 接口/数据流 | 失败模式 | 优点 | 代价 | 对 OpenCreative 的适配性 |
|---|---|---|---|---|---|---|
| Claude Code | bundled/embedded ripgrep，单一搜索进程 | 工具参数 → `rg` 参数/JSON → 行渲染；Grep/Glob 遵循 `.ignore`/`.rgignore` | `rg` 缺失走安装提示；Windows 路径/CRLF/符号链接有专门修复 | 行为与 ripgrep 完全一致，性能最好 | 需要按平台打包二进制与安全校验 | 作为目标行为基准；当前阶段先复用同源 crates |
| OpenCode | 打包 ripgrep 子进程 + Effect 流式 JSON 解析 | `Ripgrep.Service` → `rg --json` → `Match`/`Entry`；`--no-config` 隔离外部配置 | 区分 `InvalidGlobError`/`InvalidPatternError`/退出码；超限提前终止 | 引擎成熟、输出结构化、超限即停 | 子进程管理、二进制分发、JSON 兼容处理 | 证明 `--no-config`、JSON 解析与错误分类是必要细节 |
| Pi | 首次使用下载 ripgrep（tools-manager）并 spawn | `--no-config --json --line-number --color=never --hidden`；解析 `match`/`context` | 中止时 kill 子进程；匹配上限与字节上限双重截断 | 语义完整、上下文/行截断成熟 | 依赖下载源与网络；启动开销 | 参数与输出格式可直接对照 |
| Gemini CLI | bundled rg 优先，系统 rg 需受信任路径 | 参数映射 + JSON/纯文本结果渲染；缺失时 fallback 遥测 | 校验受信任路径防 PATH 劫持；`rg` 不可用走 fallback | 参数覆盖最全（before/after、no_ignore、per-file 上限） | 集成面较大 | 说明系统 `rg` 解析需信任校验 |
| DeepSeek Harness | 仅打包 rg（sidecar / `@vscode/ripgrep`），无系统 fallback | `spawnRipgrep` 强制 `--no-config`；`readRipgrepLines` 流式消费可提前终止 | 解析/启动失败显式报错；进程族清理 | 确定性高、安全面小 | 打包体积与平台矩阵 | 未来 bundled `rg` 后端的参考 |
| Codex | `ignore` crate 遍历 + `nucleo` 模糊匹配；包内携带 `rg` | `WalkBuilder` + `OverrideBuilder` → 文件列表 → 打分 | 取消用 `WalkState::Quit`；错误条目跳过 | 纯 Rust、无外部进程、gitignore 语义完整 | 需自建匹配与排序 | 与本文采纳的 `ignore` 方案一致 |
| 旧实现（OpenCreative） | 手写 `read_dir` + `str::contains` + `walkdir` | 先收集全部文件 → 逐文件读全量 → 字面匹配 | 忽略 `.gitignore`、`target/`、`.git/` 会拖慢/污染结果；无正则/上下文 | 实现简单 | 行为落后、性能差 | 需替换 |

## 方案选项与推荐

1. **继续自研字面搜索**：不引入依赖，但无法提供正则、忽略规则、上下文、二进制检测与性能，且与主流 Agent 体验差距大。**不采纳**。
2. **内嵌 ripgrep 引擎 crates**（`ignore 0.4.35` + `grep-searcher 0.1.18` + `grep-regex 0.1.15`）：与 `rg` 使用同一套遍历、忽略、二进制检测与正则匹配实现；无需分发外部二进制；可在 `spawn_blocking` 中运行，精确控制取消、限额与排序；测试不依赖本机 `rg`。**采纳（v1）**。
3. **直接 spawn bundled/system `rg` CLI**：与 Claude Code/OpenCode/Pi 完全同构，解析 `--json`；但当前仓库尚无跨平台 sidecar 打包/更新与受信任路径校验机制，且测试环境不保证有 `rg`。**暂缓**，作为后续打包阶段可插拔后端。
4. **混合 auto（有 `rg` 用 CLI，否则用引擎 crates）**：两条路径需保证输出与错误语义一致，测试与排障成本翻倍。**不采纳**。

### 架构与端口

- 新增 `harness::search` 模块：`SearchBackend` 端口（`grep`/`glob`）、请求/结果 DTO、`SearchError` 与默认实现 `RipgrepSearch`。
- `GrepTool`/`GlobTool` 只依赖 `Arc<dyn SearchBackend>`；`InMemoryToolRegistry::builtin_code()` 注入 `RipgrepSearch`，新增 `builtin_code_with_search(...)` 便于测试替身与未来切换 `rg` CLI 后端。
- 搜索在 `tokio::task::spawn_blocking` 中执行，避免阻塞 Tokio 工作线程；`CancelToken` 在遍历回调与逐行 sink 中双重点检，取消后返回 `ToolError::Cancelled`。

### 行为细节（与 ripgrep 对齐）

- **遍历**：`ignore::WalkBuilder`，默认遵循 `.gitignore`（仅在 Git 仓库生效，`require_git(true)`）、`.ignore`，并注册 `.rgignore` 自定义忽略文件名；`follow_links(false)`；始终通过 `filter_entry` 跳过 `.git` 目录。
- **隐藏文件**：`grep` 默认包含隐藏文件（与 OpenCode/Pi 的 `--hidden` 一致），可用 `hidden: false` 关闭；`glob` 默认跳过隐藏文件（与 OpenCode 一致），可用 `hidden: true` 开启。
- **glob 语义**：使用 `ignore::overrides::OverrideBuilder`（与 ripgrep `--glob` 同源）：无 `/` 的模式匹配任意层级 basename，`!` 前缀表示排除；显式白名单 glob 会覆盖文件级忽略规则（目录级忽略仍先剪枝），与 `rg --glob` 实测一致。
- **grep 参数**：`pattern` 默认按正则（`grep-regex`，与 Claude Code/OpenCode 一致），`literal: true` 时 `fixed_strings`；`case_sensitive` 默认 `true`；`glob` 作为 include/exclude 过滤；`context` 支持匹配前后行（显示为 `path-line- text`，匹配为 `path:line: text`），上限 50 行防异常参数放大。
- **二进制与单行截断**：`BinaryDetection::quit(0)` + sink `binary_data -> false` 跳过二进制；单行最多 500 字符（与 Pi 的 `GREP_MAX_LINE_LENGTH` 同量级），超长追加 `...`。
- **限额与确定性**：`max_list_entries` 作为返回行/文件上限，超限设置 `truncated` 并提前 `WalkState::Quit`；结果按 `(path, line_number)` 稳定排序，便于测试与缓存。
- **错误映射**：非法正则/glob → `ToolError::InvalidArguments`；路径不存在/类型不符 → `ToolError::NotAFile`；取消 → `ToolError::Cancelled`；其余 → `ToolError::Io`。

## 其它内置工具评估

| 工具 | 复用/实现 | 结论 |
|---|---|---|
| `grep` | `ignore` + `grep-searcher` + `grep-regex` | 已替换为 ripgrep 引擎 |
| `glob` | `ignore::WalkBuilder` + `OverrideBuilder` | 已替换；替换上一轮的 `globset`/`walkdir` 直接依赖（`ignore` 内部使用二者） |
| `edit_file` | std fs + 精确字符串替换 | 无通用 crate 优于精确替换模型；补齐 Claude Code 语义：多处命中且未 `replace_all` 时拒绝执行，避免误改 |
| `read_file` / `write_file` / `delete_file` / `move_file` / `list_dir` | std `fs` | 标准库即最小充分方案；未找到值得替代的高 star 通用库且不引入额外安全面（原子写入/行范围读取列为后续增强） |
| `run_command` | `ExecutionEnvironment` + Tokio 进程 | 保持统一执行环境抽象与审批；OS 沙箱后端待 H4 |
| `todo_write` | 纯会话状态 | 领域逻辑，无外部组件需求 |
| `web_fetch` / `web_search` | 尚未实现 | H4 待补；预研方向：`reqwest` + HTML 提取/可读性库（如 `scraper`/`readability`）与搜索 API 适配器，届时按调研流程确认 |

## 用户确认

用户在对话中指出 grep 等工具应复用成熟开源实现（提及“rig-grep”/Claude Code），并要求评估其它内置工具的同类方案。本文核实实际组件为 **ripgrep**，并记录采用其官方引擎 crates 的决策；Default 模式下 `request_user_input` 不可用，故按推荐方案实施并留痕。若后续打包阶段需要与 Claude Code 完全一致的 bundled `rg` 行为，可在不改工具层的前提下新增 `RipgrepCliSearch` 实现 `SearchBackend`。

## 实现边界与不采纳项

- 不复制 Claude Code/OpenCode/Pi/Gemini/DeepSeek 的源码；只借鉴参数、忽略规则、限额与错误分类思路。
- 本轮不引入 `rg`/`fd` 外部二进制依赖，不做 sidecar 下载与受信任路径解析（后续打包/发布阶段单独 ADR）。
- 暂不暴露 ripgrep 的 `--type`、`output_mode`（files_with_matches/count）、多行匹配、`--no-ignore` 开关；这些可在 `GrepRequest`/`GlobRequest` 上向后兼容扩展。
- 取消检查粒度为遍历条目的间隙与匹配行回调；单个超大文件且无匹配时无法即时中断（与同步 `grep-searcher` API 限制一致），后续可用分块读取或 CLI 后端补齐。
