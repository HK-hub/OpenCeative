# TypeScript 编码规范

## 编译与格式

- 开启 `strict`、`noUncheckedIndexedAccess`、`exactOptionalPropertyTypes`、`noImplicitOverride`、`noFallthroughCasesInSwitch`。
- 使用 ESM；模块解析与目标由工作区统一配置。
- 使用 ESLint flat config 与 Prettier；禁止在源文件中关闭规则而不写原因。
- 不使用 `any`；边界未知数据先验证再收窄为领域类型。

## 类型与边界

- 跨进程协议类型只能来自 `@opencreative/protocol` 的生成文件；生成物禁止手改。
- 外部输入（环境变量、IPC、JSON、HTTP、文件）在边界处验证；不要用类型断言替代验证。
- 领域使用判别联合表达状态，不用多个可选布尔字段表示互斥状态。
- 公共函数与导出类型提供明确返回类型；内部局部变量可依赖推断。

## 错误与日志

- 捕获错误后要么恢复、要么附加上下文后抛出；禁止空 `catch`。
- 日志不输出 Token、密钥、Authorization header、完整环境变量或私密用户内容。
- 用户可见错误使用中文文案与稳定错误码；开发者诊断信息保持英文标识符。

## 注释与文档

- 非平凡模块在文件顶部使用中文说明职责与边界；复杂状态机、副作用、缓存、并发与协议映射必须说明意图与不变量。
- 导出的类型、接口、类与函数使用 JSDoc 说明契约；组件 props 需说明关键语义、主题与无障碍约束。
- 不写逐行复述代码的注释，不保留注释掉的旧实现；修改行为时同步更新注释。
- 详细规则见 `docs/standards/comments.md`。

## 依赖与模块

- `packages/protocol` 只依赖 Node/协议所需的最小包，不依赖 React、Electron 或 UI。
- `packages/ui` 不依赖业务协议与应用状态。
- `apps/desktop` 的 Renderer 不导入 Node 内置模块；Node 能力集中在 Electron main。
- Web UI 只能使用 shadcn/ui 体系及其允许的 Radix/Tailwind 配套；禁止引入其他替代 UI 框架。
- 用 dependency-cruiser 强制依赖方向；不得通过相对路径穿透其他 package 的 `src`。

## 测试

- 纯函数与协议映射用 Vitest 单元测试。
- UI 行为用 Testing Library/Playwright 验证，不依赖实现细节。
- 异步测试必须等待确定条件，禁止固定 `sleep` 作为同步手段。
