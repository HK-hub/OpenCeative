# ADR-0026：AskUserQuestion 工具与系统提示词分节装配

- 状态：已接受（2026-12-30）
- 日期：2026-12-30
- 决策者：OpenCreative 团队

## 背景

Harness 缺少面向用户的交互式提问能力，且系统提示词仅由单个风格模板拼接，未按会话模式自动装配身份、工具、Skill、工作区、平台与项目指令，也不支持用户修改五种身份与装配模板。

## 决策

1. 新增 `ask_user_question` 工具与 `QuestionBroker`：默认不超时、一直等待用户作答（`question.timeout_ms=0`）；阻塞等待 controller 回答，持久化 `question_requested/question_resolved` 事件，提供 `question.list/question.respond` RPC；支持单选/多选、逐题自定义答案、最终补充回答、可选超时与取消。答案经结构化校验后以 JSON 工具结果回传模型。
2. 新增 `PromptSettings`、`PromptAssembler`、`TemplatePromptAssembler` 与 section 缓存：五套内置身份（code/work/design/team/general）与五套默认装配模板进入配置中心；模板占位符控制 section 顺序，Skill 仅注入索引、正文按需 `load_skill`。
3. 系统提示在每轮模型步自动装配，静态/会话级 section 通过内容指纹缓存按需重算；项目指令、环境与 Skill 索引不再作为重复上下文消息注入。
4. 配置种子增加 `prompt.*` 10 条与 `question.*` 2 条（基线种子 163 条、内置工具 53 个）；`PROTOCOL_VERSION` 保持 `0.1.0`，schema 与生成物同步更新。
5. 新增 `question_requests` 表与 `QuestionRepository` 持久化待回答问题：进程异常退出后 `question.list` 仍可恢复问题；`question.respond` 对无内存等待者的恢复记录补齐原 assistant 消息缺失的 tool result（含同批次中断调用占位结果），同一 UnitOfWork 内完成状态迁移、事件与消息落库，并在会话空闲时经 `Harness::spawn_resume_turn` 启动注入 turn 续跑。

## 后果

- 收益：模型可向用户发起结构化问题并拿到可靠答案；提示词具备可配置身份与装配模板，桌面端后续可直接编辑。
- 成本：协议新增事件/RPC/工具与 PromptPreview 参数；eval cassette 需因系统提示结构变化重录；新增 `question_requests` 表与问题仓储/恢复链路。
- 边界：本批不实现桌面端 UI 编辑器与问题对话框，仅提供事件/RPC/配置契约。
