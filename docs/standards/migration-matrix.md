# 数据库迁移与备份矩阵

> 适用阶段：0.x 开发期（单一 baseline，版本恒为 1）。

| 场景 | 处理 | 测试 |
|---|---|---|
| 全新数据库 | 事务内执行 `baseline` 全部 DDL 与种子 | `tests/config_center.rs`、`tests/store_and_rpc.rs` |
| 旧多版本数据库（`schema_migrations` 含 v2+ 或缺失基线） | 启动拒绝并提示删除重建；不迁移、不回退 | `tests/web_search_config.rs::incompatible_multi_version_database_is_rejected` |
| 开发期结构变更 | 直接修改单一 baseline 与实体/Mapper/仓储；不保留增量迁移 | `cargo test --workspace` |
| 运行中一致性备份 | `opencreative-core db backup --database <db> --output <backup>`（`VACUUM INTO`） | `tests/database_backup.rs` |
| 恢复 | 停止 Core 后用备份文件替换数据库文件再启动；备份文件经全新打开验证可读 | `tests/database_backup.rs` |
| 备份覆盖保护 | 输出文件已存在时拒绝，不覆盖用户数据 | `tests/database_backup.rs` |

## 正式稳定后的约束（预留）

- 破坏性变更必须走 ADR，并提供备份/导出/恢复步骤。
- 迁移使用 sea-query DDL Builder 向前追加；已发布迁移禁止修改。
- 每个迁移必须有升级测试；跨版本升级矩阵在首个稳定版本发布时建立。
