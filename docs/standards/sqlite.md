# SQLite、SeaORM 与迁移规范

- SQLite 是本地唯一真相源；启用 WAL、外键与 `busy_timeout`，连接池 `max_connections(1)` 保持单写者串行写语义。
- 数据访问统一使用 SeaORM 2 实体、ActiveModel 与查询构建器；禁止在仓储层之外手写 SQL 或直接引用 `sea_orm`/`sqlx` 类型。
- 严格 DDD 分层：
  - `domain/repositories.rs`：仓储接口（Port）与 `Repositories` 聚合；
  - `domain/models.rs`：持久化值对象；
  - `infrastructure/persistence/entities/<table>.rs`：SeaORM 实体，与表一一对应；
  - `infrastructure/persistence/mappers/<aggregate>.rs`：实体↔领域 DTO、JSON 列、时间戳与枚举转换；
  - `infrastructure/persistence/repositories/<aggregate>.rs`：仓储实现，负责事务、CAS 与 Outbox 同事务写入；
  - `infrastructure/persistence/migrations/{runner,common,baseline,seeds}/`：sea-query DDL Builder 单一基线建库与领域化种子写入；
  - `infrastructure/persistence/store/`：`Store` 兼容门面与 `ConfigRepository` 转发，不得包含 SQL 或业务状态。
- 正式稳定前（0.x）只维护单一 `baseline` 基线，schema/种子每次可破坏性滚动更新，不保留 v2+ 增量迁移；已记录版本与当前基线不一致的旧开发库必须明确拒绝并提示删除重建。稳定后迁移只能向前追加，已发布迁移禁止修改；破坏性变更必须走 ADR 并提供备份/导出路径。
- 多语句写操作必须在 Repository 实现内使用同一事务；配置写入必须与 `config_history`、`outbox_events` 原子提交；压缩记录与 `ContextCompacted` 事件原子提交。
- 消息、工具调用、审批、压缩与审计事件只追加不改写；需要修正时追加补偿事件。
- 表名与列名使用 snake_case；时间使用 UTC Unix 毫秒，同一表内保持一致。
- 禁止把 Secret 明文写入 SQLite；凭据引用只保存 `credential:` 标识与元数据。
- 新增表必须同时提供：实体、Mapper、仓储接口与实现、迁移、仓储契约测试。
- 基线必须有全新库建库测试、旧多版本库拒绝测试；涉及恢复语义的改动必须覆盖进程重启与 WAL 恢复。
- 本规范的架构决策编号为 ADR-0003；执行时以本文件与根目录 `AGENTS.md` 的强制规则为准。
