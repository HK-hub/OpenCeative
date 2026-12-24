# ADR-0002：Web 前端统一采用 shadcn/ui 与首期主题/国际化能力

- 状态：接受
- 日期：2026-12-24
- 决策者：OpenCreative 团队
- 取代：无

## 背景

OpenCreative 桌面端以 React + Tailwind 构建，原型后续提供。为避免页面各自造组件、交互不一致或引入多套 UI 框架，需要固定组件来源、主题与国际化基线。

## 决策

- 所有 Web 前端页面、布局与交互组件统一基于 shadcn/ui 体系，不引入 antd/MUI/Chakra 等替代 UI 框架。
- 新页面/组件先检索 shadcn 官网 Blocks/Examples/Registry 与可信 shadcn 兼容 registry，再使用 `packages/ui` 或 shadcn 原子组件组合；禁止自造基础件。
- Chat、Prompt Input、AI Message、File、Model Select、Session List、Tool/Diff、Approval 等优先复用现成 shadcn 组件或兼容包，并记录来源、版本与许可证。
- 首期必须支持 Light/Dark 主题切换与 `zh-CN` / `en-US` 切换；主题使用 shadcn CSS variables，语言切换控件使用 shadcn 组件，i18n 文案由应用层字典管理。

## 后果

- 客户端实现必须先完成组件检索并记录证据，增加少量调研成本。
- 视觉与交互一致性更强，组件可升级、可审计。
- 主题与语言成为首期验收项，不允许作为后续再补功能。

## 验证

- 依赖门禁禁止替代 UI 框架。
- PR 模板检查组件检索记录、主题/语言验证。
- 关键页面覆盖 Light/Dark × `zh-CN`/`en-US` 矩阵测试与视觉回归。
