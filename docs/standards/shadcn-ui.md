# shadcn/ui 前端开发规范

适用对象：`apps/desktop` Renderer、后续 Web 客户端、`packages/ui` 以及所有用户可见的桌面界面。

## 1. 唯一 UI 体系

- 所有 Web 前端页面、布局、交互控件、状态反馈与业务组合必须基于 **shadcn/ui + Tailwind CSS + Radix primitives** 实现。
- 使用 shadcn/ui 官方源码归项目所有（copy-in）模式、CSS variables、`cn` 工具、variants 与无障碍行为；不得另建一套视觉基础组件库。
- 允许的配套：`lucide-react` 图标、`sonner` Toast、`next-themes` 主题切换、shadcn 官方文档推荐的 React 工具。
- 禁止引入 antd、MUI、Chakra UI、Mantine、Naive UI、Element Plus 或其他替代 UI 框架，也禁止混用两套 Dialog/Select/Toast/Form 基础件。
- 业务页面不得用裸 `<div>`、原生 `<select>`、自研 Dialog/Toast/Dropdown 复制 shadcn 已提供的交互能力。

## 2. 组件获取优先级

开发任何页面或组件前，必须按以下顺序寻找现成实现，并在 PR/调研记录中写明检索结果：

1. **shadcn/ui 官网 Blocks、Examples、Registry 中的现成组合案例**。
2. **可信的 shadcn 兼容 registry / 组件包**，例如 AI Elements 等基于 shadcn/ui 的 AI 组件集合；使用前确认维护状态、版本、许可证与依赖。
3. **项目内 `packages/ui` 已有组件或已沉淀的业务组合**。
4. **用 shadcn/ui 官方原子组件组合实现**：如 `Sidebar`、`ScrollArea`、`Textarea`、`Input`、`Button`、`Command`、`Popover`、`Select`、`DropdownMenu`、`Dialog`、`Sheet`、`Tabs`、`Card`、`Badge`、`Tooltip`、`Resizable`、`Collapsible`、`Skeleton`、`Alert`、`Progress`。
5. 仅当专业领域引擎无法由 shadcn 提供时（如 Monaco、xterm、PDF/Office/画布渲染器），允许引入领域组件，但外层控件、工具栏、弹窗、状态与主题必须使用 shadcn/ui 包装并遵守 token。

不得跳过前四步直接“自己写一个差不多的组件”。确实没有可复用方案时，必须记录搜索来源、未采用原因与最终组合方式。

## 3. 必须优先复用的功能组合

以下能力在实现前必须先检索 shadcn 官方案例或兼容 registry，禁止从零手写外观与交互：

| 功能域 | 优先寻找的组件/组合 |
|---|---|
| 对话工作台 | Chat / Conversation、消息时间线、虚拟列表、滚动到底部、空态 |
| 提示词输入 | Prompt Input / Composer、附件、`@` 提及、slash 命令、快捷发送与停止 |
| AI 消息 | AI Message / Response、Markdown、Code Block、Reasoning、引用来源、复制/重试/分支 |
| 工具与过程 | Tool / Tool Call 卡片、终端输出、Diff/Review、进度与等待状态 |
| 文件 | File、File Tree、附件卡片、拖拽上传、路径选择、预览入口 |
| 模型选择 | Model Select / Model Selector、Provider 分组、能力标签、上下文长度提示 |
| 会话与项目 | Session List、Sidebar、项目切换、搜索、分组、置顶、重命名、删除确认 |
| 审批与反馈 | Approval / Confirmation Dialog、风险提示、允许/拒绝/记住选择、Toast、Inline Alert |
| 设置与配置 | Settings Sheet/Dialog、Tabs、表单、凭据输入、Provider 配置 |
| 命令与导航 | Command Palette、快捷键提示、面包屑、Tabs、Resizable Panels |

组件名称可以随 registry 版本变化；检索关键词至少覆盖上表的中英文名称与同义词。

## 4. 引入与归属

- 通过 shadcn CLI 或 registry 流程把组件源码放入 `packages/ui`，不依赖远程运行时脚本或在线 iframe 组件。
- 记录来源 registry、组件名、版本/提交与许可证；需要保留归属声明的必须保留。
- 共享基础组件放 `packages/ui`；引用业务协议与页面状态的组合组件放 `apps/desktop`。
- 对引入组件做的最小修改必须保留可追踪说明；不得悄悄分叉成无法升级的私有版本。

## 5. Dark / Light 主题

首期必须支持暗色与亮色模式切换，不能作为后续增强。

- 使用 shadcn/ui 官方主题方式：`packages/ui` 定义 `:root` 与 `.dark` 的 CSS variables，组件只使用语义 token。
- 推荐使用 shadcn 文档中的 `next-themes` `ThemeProvider` 管理 `.dark` class、系统偏好与持久化；具体实现需在工程骨架阶段确认版本。
- 语义颜色使用 `background`、`foreground`、`card`、`popover`、`primary`、`secondary`、`muted`、`accent`、`destructive`、`border`、`input`、`ring` 等 token；禁止在页面组件散落十六进制色值或只适配单一主题的 Tailwind 色板。
- 首期提供显式亮色/暗色切换控件（可额外提供“跟随系统”）；选择本地持久化，窗口首次渲染不得出现明显主题闪烁。
- 所有页面、弹窗、Sidebar、Toast、空态、错误/加载态、代码块、Diff、图表与第三方引擎外层都必须同时验证亮色与暗色。

## 6. 国际化

首期必须支持简体中文（`zh-CN`）与英文（`en-US`）切换。

- 默认语言为 `zh-CN`，用户可切换为 `en-US`；选择本地持久化并立即生效。
- 语言切换控件必须使用 shadcn/ui 的 `DropdownMenu`、`Select` 或等效官方组件；不得自造下拉控件。
- 所有用户可见文案（按钮、标题、空态、错误、Toast、审批、工具状态、快捷键说明、设置项、aria-label、title）必须通过 i18n key 获取，禁止硬编码在组件中。
- 应用层使用轻量 i18n 运行时与字典文件（工程骨架阶段确认，例如 `i18next + react-i18next`）；shadcn/ui 负责界面控件与布局，不重复发明 i18n 引擎。
- 日期、时间、数字、货币与相对时间使用 `Intl.*` 或 i18n 运行时格式化，不手工拼接。
- 布局必须容忍英文更长文案、中文标点与不同语序；不得用固定宽度裁切关键操作。
- 业务协议中的稳定枚举使用英文标识，界面通过字典映射展示中文/英文文案。

## 7. 可访问性与交互

- 保留 shadcn/Radix 提供的键盘导航、焦点管理、ARIA 语义与关闭行为，不得为样式覆盖破坏可访问性。
- 图标按钮必须有可读的 `aria-label` 或 Tooltip；颜色不能是唯一状态表达。
- 审批、删除、覆盖、凭据等高风险操作使用 shadcn `AlertDialog`/`Dialog`，明确显示风险与取消路径。
- 亮色与暗色下的文本对比度、焦点环、禁用态和错误态均需验证。

## 8. 验收与自动化

- 依赖检查：仓库中不得出现被禁止的替代 UI 框架。
- 组件检索记录：新增大型页面/组合前，PR 说明已检索 shadcn 官网、兼容 registry 与 `packages/ui` 的结果。
- 主题矩阵：关键页面与组件在 Light / Dark 下均有截图或端到端断言。
- 语言矩阵：关键流程在 `zh-CN` / `en-US` 下均通过，且无硬编码用户文案。
- 视觉回归：至少覆盖聊天、输入框、AI 消息、文件、模型选择、会话列表、审批、设置与错误恢复状态。
- 无障碍：核心流程可通过键盘完成，焦点可见，Dialog/Sheet 能正确关闭并归还焦点。
