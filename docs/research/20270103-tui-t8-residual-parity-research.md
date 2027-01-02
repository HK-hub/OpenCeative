# 调研与决策：TUI T8 剩余差距对齐（多仓库 Diff / Shell / BTW / 图像 / 内联 Scrollback）

- 日期：2027-01-03
- 关联设计：`docs/design/48-TUI客户端架构与实施计划.md`
- 关联 ADR：ADR-0062
- 前置调研：`docs/research/20270102-tui-t7-full-parity-research.md`
- 结论：T7 已交付上下文真实用量、Diff 2.0、Worktree、多根工作区与效率体验；本轮补齐剩余五项：多仓库 Diff tabs、`!` Shell 模式、`/btw` 侧问、终端图像预览、内联 scrollback 模式。

> 选项确认说明：当前环境未提供 ask-user-question / `request_user_input` 工具；用户已通过 `/goal` 明确授权“全部按推荐方案执行、完成全部未覆盖功能后再总结”。按 `AGENTS.md` §9.8 记录原因并采用以下推荐方案。

## 1. 问题与目标

1. `/diff` 只查看会话主 cwd，多根工作区无法按仓库切换。
2. `!` 命令没有协议级执行链路；若在 TUI 直接启动进程会绕过策略、审批、沙箱与审计。
3. `/btw` 需要一次性侧问，不污染会话转录，不应触发工具或修改会话历史。
4. 图片附件只能显示文件名，无法在终端查看；需要支持 Sixel/Kitty/iTerm2/Unicode 半块降级。
5. 当前固定 alt-screen；需要提供可选内联模式，让历史进入终端原生 scrollback 并可使用终端复制/搜索。

## 2. 本地参考项目全量检查

快照日期：2027-01-03。以下 17 个项目均已检查；与五项能力无关者记录排除原因。

| 项目（已知快照） | 证据路径 | 本轮提取 / 排除结论 |
|---|---|---|
| **codex** `c38deaa` | `codex-rs/tui/src/{get_git_diff.rs,image_decode.rs,transcript_image.rs,insert_history.rs}`、`chatwidget/{input_submission.rs,exec_flow.rs}`、`slash_command.rs` | 分面 diff 与安全 Git 参数；图片解码限额、EXIF 方向、协议降级；`!` 用户 Shell 渲染；`Viewport::Inline` 语义参考 `insert_history.rs` |
| **opencode** `b12e47f1` | `packages/tui/src/feature-plugins/prompt/btw.tsx`、`routes/session/composer/shell-tab.tsx`、`component/{dialog-image-preview.rs,component/dialog-shell-output.tsx}`、`packages/core/src/session/{generate.ts,session.ts}`、`packages/schema/src/{session-event.ts,shell.ts}` | `/btw` 使用无工具一次性 generate；Shell 为 session 级阻塞 RPC + started/ended 事件 + 取消；图片预览支持多图切换与失败降级 |
| **claude-code** `ff48a07` | `CHANGELOG.md`（`/diff` 多仓库 tabs、`/btw`、`!` shell、图片缩略图、fullscreen/classic） | `/diff` 按会话仓库分 tabs；`/btw` 独立面板、可滚动/复制、不污染主转录；图片缩略图覆盖 iTerm2/kitty/Ghostty 并有禁用开关；Shell 与主会话隔离 |
| **openclaude** `02223d9` | `src/commands/btw/{index.ts,btw.tsx}` | `/btw` 独立组件、请求完成后展示、键盘滚动/关闭；仅参考行为，不复制实现 |
| **qwen-code** `b41dd701` | `packages/cli/src/ui/commands/diff.ts` | `/diff` 命令入口与错误提示；不采用 Ink |
| **gemini-cli** `6506765` | `packages/cli/src/ui/commands/*` | 终端命令分组与帮助展示；不采用 React/Ink |
| **crush** `815e019` | `internal/*`、`go.mod` | 终端交互分层；不采用 Go/Bubble Tea |
| **grok-build** `2bdd1d6` | `xai-grok-pager/src/{app,views,slash}` | 分派/副作用分层；不复制渲染器 |
| **minimax-code** `83d6ef8` | `packages/tui/src` | 面板与状态栏交互；不采用自研引擎 |
| **cline** `9989d14` | `package.json`、`apps/examples/desktop-app` | 桌面侧；不适用于 TUI 五项能力 |
| **deepseek-harness** `e018ed8b` | `apps/desktop` | Electron 桌面；不适用 |
| **openhands** `d013c64` | `electron/package.json` | 桌面 diff；不适用 |
| **pi** `a6f957f` | `apps/p2/src/tui` | React TUI；不采用 |
| **goose** `bdaead1` | `crates/goose-cli/src/session/elicitation` | 交互表单参考；不作为主对标 |
| **aider** `5dc9490` | `requirements.txt` | 非 TUI 框架；排除 |
| **rig** `96958b7` | `plugins/rig-acp`、`rig-core` 抽象 | 端口/适配器与一次性调用抽象；不提供 TUI |
| **system-prompts-leaks** `b805324` | 提示词快照 | 与五项能力无关；排除 |

## 3. 网络检索记录

`web_search` 当前供应商不可用；按规范改用 `gh api`、`cargo info --registry crates-io` 与 GitHub Raw 完成实际网络核验。

| 日期 | 检索对象 | 来源 | 版本 / 提交 | 关键结论 |
|---|---|---|---|---|
| 2027-01-03 | OpenCode 当前源码 | `github.com/anomalyco/opencode` | `dev` `a9774d9` | `session.shell` 为阻塞 RPC；持久事件 `session.shell.started/ended`；`session.generate` 不修改历史但计入用量；TUI 支持 shell 列表、输出 dialog、取消 |
| 2027-01-03 | Codex 当前源码 | `github.com/openai/codex` | `main` `cfbdbdc` | `/diff` 安全禁用 hooks/filter/textconv；图片解码有 32 MiB 分配上限、768 预览边与 EXIF 方向处理；`insert_history.rs` 使用原生 scrollback |
| 2027-01-03 | Claude Code 公开记录 | `github.com/anthropics/claude-code` | `main` `d4c2149` | CHANGELOG 确认 `/diff` 多仓库 tabs、`/btw` 侧问、`!` shell、图片缩略图与 fullscreen/classic 模式 |
| 2027-01-03 | `ratatui-image` | crates.io + `github.com/ratatui/ratatui-image` | `12.0.0` MIT；repo `436` stars，2026-12-30 活跃 | 支持 Sixel/Kitty/iTerm2/Unicode 半块；`Picker::from_query_stdio` 必须在事件读取前调用；默认 `chafa-dyn` 需关闭；`Image + Protocol` 固定布局不阻塞渲染 |
| 2027-01-03 | `image` | crates.io + `github.com/image-rs/image` | `0.25.10` MIT/Apache-2.0；repo `5958` stars，2026-12-29 活跃 | 提供解码、缩放、方向处理与 `Limits` 内存上限；适合作为本地预览解码器 |
| 2027-01-03 | ratatui 内联视口 | 本地 crate `ratatui-0.30.2` 源码 | `0.30.2` | 内置 `Viewport::Inline(height)` 与 `Terminal::insert_before`，历史行可直接写入终端 scrollback；无需重复实现 Codex 自研终端层 |
| 2027-01-03 | AgentScope | `github.com/agentscope-ai/agentscope` | `818e574` | `_tool_dispatch.py` 将授权检查与执行流分离并在 dispatcher 边界复核；`_bash.py` 注入 backend/middleware/max_output；`_budget.py` 以中间件持有可恢复预算状态 |
| 2027-01-03 | rig | `github.com/0xPlaygrounds/rig` | `6cfc025` | `hook.rs` 提供类型化生命周期 Hook 与 HookStack；`completion.rs` 提供一次性 `prompt()`；每轮固定工具快照，避免请求与执行集合漂移 |
| 2027-01-03 | LangGraph | `github.com/langchain-ai/langgraph` | `b6a2199` | HITL `interrupt` 明确 accept/ignore/respond/edit 动作；文档强调 durable execution、checkpoint 与流式恢复 |

## 4. 外部 Agent 框架对比（权重相同）

| 框架 | 候选证据 | 架构/机制 | 可取项 | 不适配点 |
|---|---|---|---|---|
| rig-core | `0xPlaygrounds/rig` `6cfc025` `crates/rig-agent/src/agent/{hook.rs,completion.rs}` | 类型化 HookStack；一次性 prompt；每轮工具快照 | `/btw` 用无工具一次性请求；Shell 仍复用工具执行管线 | 无终端 UI/图像协议 |
| AgentScope | `818e574` `src/agentscope/agent/_tool_dispatch.py`、`tool/_builtin/_bash.py`、`middleware/_budget.py` | 工具分发与授权边界分离；可替换 backend/middleware；预算状态可恢复 | Shell 必须经统一授权/执行环境；命令输出限额与含取消 | Python 运行时；不直接复用 |
| LangGraph | `b6a2199` `libs/prebuilt/langgraph/prebuilt/interrupt.py`、README | 显式 HITL 动作与可恢复中断；durable execution | Shell 审批仍走本项目 ApprovalBroker；取消/超时显式化 | 图执行模型与本地 Rust 状态机不同 |
| PydanticAI / OpenAI Agents SDK / AutoGen / Semantic Kernel / Mastra / CrewAI / LlamaIndex / Haystack | 前次调研已记录；本轮无新增 TUI/Shell/图像直接实现 | 类型化 Agent、Runner、Workflow、RAG | 仅作边界/事件流对照 | 均不提供可复用的 Rust 终端组件 |

## 5. 理论基础与标准映射

| 来源 | 作者/机构/年份 | 结论 | 落地映射 | 边界 |
|---|---|---|---|---|
| NIST SP 800-53 Rev.5 AC-6 | NIST，2020 | 最小权限与按操作授权 | `!` Shell 复用 `run_command` 策略、审批、沙箱、审计，不允许 TUI 直启进程 | 不替代本地 OS 沙箱实现 |
| xterm Control Sequences | Invisible Island | alt-screen、scrollback、sixel、OSC 等终端语义 | 内联模式复用 ratatui `Viewport::Inline`；图像能力由 `Picker` 探测，未知终端降级 halfblocks | 不同终端对图形协议支持有差异 |
| The Elm Architecture | Evan Czaplicki，2012 | 单向数据流 | Shell/BTW/图片浮层全部通过 `AppEvent -> update -> Effect` | 不采用浏览器 VDOM |
| Event Sourcing / CQRS | Martin Fowler，2005 | 追加事件 + 投影 | Shell 完成写入 append-only `ToolCallCompleted` 事件；`/btw` 不写事件/消息只记账 | 瞬时侧问无需进入会话事件流 |
| Unicode UAX #11 / #29 | Unicode Consortium | 东亚宽度与字素分段 | 新浮层与内联历史沿用统一宽度/截断工具 | 不解决终端图形协议 |
| Nielsen response-time limits | Jakob Nielsen，1993 | 0.1s/1s/10s 反馈阈值 | 图片解码/协议编码在打开前完成并显示失败提示；Shell 运行期间可取消 | 渲染阻塞仍需避免 |

## 6. 开源组件成熟度矩阵

| 组件 | 版本 | 许可证 | 采用证据 | 结论 |
|---|---|---|---|---|
| `ratatui` | `=0.30.2` | MIT | 已有核心 TUI 依赖；原生 `Viewport::Inline` | 保持，并用于内联模式 |
| `ratatui-image` | `=12.0.0` | MIT | 官方 ratatui 生态，436 stars，2026-12-30 活跃；支持四类终端协议 | 采用；关闭默认 `chafa-dyn`，只用 `crossterm` |
| `image` | `=0.25.10` | MIT/Apache-2.0 | 5958 stars，活跃；支持限额与方向 | 采用，启用 png/jpeg/gif/webp/bmp |
| 自研图像协议编码 | — | — | — | 禁止；复用 `ratatui-image` |
| Shell 执行框架 | 本项目 `ToolExecutor` | — | 已有策略/审批/沙箱/结果治理 | 复用统一管线，新增用户 Shell 服务适配 |
| Git diff | 系统 `git` + 现有 `WorkspaceDiffer` | — | Codex/Claude 同为 Git CLI 安全参数 | 扩展多仓库聚合，不引入 libgit2 |

## 7. 差距矩阵与决策

| 能力 | 代表 Agent 行为 | 当前 OpenCreative | 决策 |
|---|---|---|---|
| 多仓库 `/diff` | Claude 按会话仓库 tabs；`/add-dir` 仓库可见 | 仅主 cwd 单仓库 | `workspace.git_diff` 返回 `repositories[]` + `skipped[]`；TUI 仓库 tabs + 分面 tabs + 文件跳转 |
| `!` Shell | Claude/Codex/OpenCode 用户 shell，不依赖模型 loop | 无协议级 shell | 新增 `session.shell` / `session.shell.cancel`；Core 复用 ToolExecutor 策略/审批/执行环境；append-only 完成事件；TUI `!cmd` 输入、运行状态、取消、输出浮层 |
| `/btw` | OpenCode/Claude 一次性侧问，不写入会话 | 无 | 新增 `session.btw`；无工具、无消息/事件写入；ContextAssembler 复用现有上下文与压缩摘要；记录 `side_question` 账单；TUI 独立浮层支持滚动/复制 |
| 图像预览 | Claude/Codex/OpenCode 终端协议 + fallback | 仅附件名 | 引入 `ratatui-image` + `image`；`/preview [N]` 打开图片浮层，左右切换，协议自适应与 halfblocks 降级 |
| 内联 scrollback | Codex inline mode 使用原生 scrollback | alt-screen + `/raw` | 增加 `--inline`；ratatui `Viewport::Inline` + `insert_before`，仅提交稳定前缀，动态区保留未提交项与流式输出 |

## 8. 自我否定批评

1. **在 TUI 直接 `std::process::Command` 实现 `!`**：会绕过审批、沙箱、事件与审计，拒绝。
2. **把 `/btw` 当作普通 turn 提交**：会污染上下文与转录；必须单独一次性请求且不写消息。
3. **自写 sixel/kitty 编码器**：已有生产验证的 `ratatui-image`；拒绝重复造轮子。
4. **内联模式把所有历史继续留在 viewport 里**：会重复显示且破坏原生 scrollback；必须提交稳定前缀并更新游标。
5. **图片解码直接 `image::open`**：无内存/维度上限，恶意大图可拖垮进程；必须使用 `Limits`、字节上限与方向修正。
6. **Shell 事件只发瞬时不落库**：崩溃后无审计；完成结果必须追加事件并能在重载后显示。
7. **一次性提交五项**：不可验收；拆成 T8.1–T8.5 独立提交，最后统一门禁。

## 9. 方案对比与推荐

| 方案 | 内容 | 结论 |
|---|---|---|
| **A（推荐）** | 每项功能均走协议/Core/Client/TUI 全链路；Shell 复用 ToolExecutor；BTW 独立服务；图像复用成熟 crate；内联复用 ratatui Inline API | **采用** |
| B | 仅 TUI 本地实现 | 假数据、绕过安全/审计，拒绝 |
| C | 先做外部网关/云侧能力 | 偏离本地优先与当前剩余差距，拒绝 |

## 10. 验收计划

- `workspace.git_diff`：主仓库 + `/add-dir` 多仓库、非 Git 附加目录跳过记录、去重、分面与截断。
- `session.shell`：控制器校验、策略拒绝、审批拒绝、成功/失败输出、取消、并发限制、事件落库与重载投影。
- `session.btw`：上下文包含当前消息/压缩摘要、无工具定义、不新增消息/事件、扣除账单、模型失败透传。
- TUI：`/diff` 仓库 tab、`!cmd` 提交/取消/输出、`/btw` 浮层、`/preview` 多图切换与不可用格式降级、`--inline` 历史提交与 resize。
- 全量：`cargo xtask check`、schema 漂移、文档与 ADR 同步。

## 11. 用户确认与关联决策

- 用户已授权按推荐方案自动推进；本报告与 ADR-0062 作为实施门禁记录。
- 关联 ADR：`docs/adr/0062-tui-t8-multi-repo-diff-shell-btw-image-inline.md`。
