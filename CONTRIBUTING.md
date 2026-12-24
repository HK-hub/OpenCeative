# 贡献指南

## 开发前

1. 阅读 `AGENTS.md` 与 `docs/rules/`。
2. 涉及公共接口、协议、依赖方向或持久化模型时，先提交 RFC/ADR。
3. 涉及具体技术方案或关键组件时，先调研 `references/` 中的主流项目并留下对比记录，再询问并确认方案。
4. 保持改动聚焦，一个 PR 只解决一个问题。

## 提交信息

提交主题使用中文，并保留 Conventional Commits 的英文类型与 scope：

```text
feat(core): 支持会话控制器租约
fix(protocol): 修复事件游标边界
docs(rules): 补充 Rust unsafe 审批规则
```

允许类型：`feat`、`fix`、`refactor`、`docs`、`test`、`chore`、`perf`、`build`、`ci`、`revert`。scope 使用英文 crate、package 或目录名。

## 合并前

- `cargo xtask check` 必须通过（包含协议 schema 漂移、fmt、clippy、测试与文档检查）。
- 协议生成物与 Rust 类型一致。
- 新增行为有测试，架构规则有自动化检查或明确评审依据。
- 不提交密钥、本地数据库、构建产物与个人 IDE 配置。
