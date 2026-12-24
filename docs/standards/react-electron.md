# React 与 Electron 规范

## Electron 安全底线

- `BrowserWindow` 必须设置 `contextIsolation: true`、`nodeIntegration: false`、`sandbox: true`。
- Renderer 不得直接访问 `ipcRenderer`；只能通过 `contextBridge.exposeInMainWorld` 暴露白名单方法。
- 禁止向 Renderer 暴露任意 `invoke(channel, ...args)` 形态的通用桥。
- 外部链接在系统浏览器打开；禁止任意导航与新窗口。
- 启用 CSP；生产包不允许远程脚本与明文敏感配置。
- Main 进程持有 Core 连接、控制权租约与凭据引用；Renderer 只消费协议事件与类型化视图状态。

## UI 结构

- 所有 Web UI 必须基于 shadcn/ui 体系；完整强制规则见 `docs/standards/shadcn-ui.md`，禁止引入其他 UI 框架或自造基础组件。
- 新增页面前先检索 shadcn 官方 Blocks/Registry、可信 shadcn 兼容 registry（如 AI Elements）与 `packages/ui`，优先复用 Chat、Prompt Input、AI Message、File、Model Select、Session List 等组合。
- 基础组件放在 `packages/ui`，使用 shadcn/ui 的源码归项目所有模式与 Tailwind CSS token。
- 页面/业务组件放在 `apps/desktop`，按功能域组织，不按“组件/容器”机械分层。
- 服务端/协议状态使用 TanStack Query 的缓存语义；仅影响本地 UI 的瞬态状态使用 Zustand。
- 运行时状态使用判别联合表达，不复制协议状态为多份互相矛盾的布尔值。
- 首期必须支持 Light/Dark 主题与 `zh-CN` / `en-US` 切换；默认语言 `zh-CN`，主题与语言选择持久化。
- 所有用户可见文案、错误、Toast、工具状态与 aria-label 通过 i18n key 组织；不在组件中拼接未本地化的句子。
- 主题只使用 shadcn 语义 token（`:root` / `.dark`），禁止页面散落十六进制色值或只适配单一主题的样式。

## 渲染与性能

- 长会话列表必须虚拟化；流式文本更新按帧/批次合并，禁止每个 token 触发整棵树重渲染。
- Monaco、xterm、重型 Markdown 高亮按路由/面板懒加载。
- 共享 UI 不绑定具体协议；业务状态由应用层适配器转换。

## 桌面进程生命周期

- Electron main 负责发现、启动、附着与关闭 Core；退出时先释放控制器再终止由它启动的进程。
- 连接断开时 UI 显示可恢复状态，不等于会话失败；以 Core 持久化状态为准。
- 自动更新与 Core 二进制版本绑定；协议不兼容时拒绝连接并给出明确升级提示。
