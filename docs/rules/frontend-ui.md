# Web 前端强制规则

适用对象：`apps/desktop` Renderer、后续 Web 客户端与 `packages/ui`。完整解释见 `docs/standards/shadcn-ui.md`。

1. **MUST** 所有页面、布局与交互组件基于 shadcn/ui 体系实现；禁止引入 antd、MUI、Chakra、Mantine 等替代 UI 框架。
2. **MUST** 新增 UI 前先检索 shadcn 官网 Blocks/Examples/Registry、可信 shadcn 兼容 registry（如 AI Elements）与 `packages/ui`；有现成组合时优先复用。
3. **MUST** 没有现成组合时，只用 shadcn 官方原子组件组合实现；禁止自造 Dialog、Select、Dropdown、Toast、Input、ScrollArea 等基础件。
4. **MUST** Chat/Conversation、Prompt Input、AI Message、File、Model Select、Session List、Tool/Diff、Approval、Settings 等能力优先寻找现成组件或 registry 包，不得从零造轮子。
5. **MUST** 在 PR 或调研记录中写明检索过的组件来源、采用方案与未采用原因；涉及第三方 shadcn registry 时记录版本、提交与许可证。
6. **MUST** 首期支持 Light/Dark 切换，使用 shadcn CSS variables 与 `.dark` 主题方案；禁止页面散落未适配双主题的颜色。
7. **MUST** 首期支持 `zh-CN` / `en-US` 切换，所有用户可见文案与无障碍标签通过 i18n key 管理，默认 `zh-CN`。
8. **MUST** 主题与语言选择本地持久化，并在所有页面、弹窗、Toast、错误/空态、代码块与第三方引擎外层生效。
9. **MAY** 仅对 shadcn 无法替代的专业领域引擎（Monaco、xterm、PDF/Office/画布）引入第三方组件，但外层必须使用 shadcn 组件与 token，并在 PR 中说明。
