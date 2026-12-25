# ADR-0003：数据库访问统一采用 SeaORM 与 DDD 仓储分层

- 状态：接受
- 日期：2026-12-25
- 决策者：OpenCreative 团队
- 取代：无

## 背景

Core 的 SQLite 访问原先使用 `rusqlite` 并在 `store.rs` 中手写 SQL（约 2500 行）。
这带来三个问题：

1. 业务/RPC/Driver 直接依赖具体存储句柄，表结构变更容易穿透到应用层；
2. 手写 SQL 分散在命令分发与业务逻辑之间，缺少统一的实体、映射与查询构建边界；
3. 新增审计、Outbox、快照、审批等表时重复编写 DTO↔行转换，难以保证一致性。

用户明确要求：数据库操作采用 ORM 方案而非手写 SQL，并且所有 SQL 操作必须遵循
DDD 架构，具备 Mapper 与 Repository 接口。

## 备选方案

| 方案 | 优点 | 代价/风险 | 结论 |
|---|---|---|---|
| SeaORM 2 + SQLx（SQLite） | 异步原生适配 tokio；实体/ActiveModel/查询构建器/DDL Builder 完整；天然支持 Repository + Mapper 分层；SQLite 单连接池可保持串行写 | 编译时间上升；复杂统计查询仍需 query builder 或少量原生 SQL | **采用** |
| Diesel | 编译期 SQL 类型检查最强、成熟 | 同步 API 需要 actor/spawn_blocking；动态查询与迁移样板多；异步组合根割裂 | 不采用 |
| SQLx 裸用 | 轻量异步、编译期检查 SQL | 仍手写 SQL，不是 ORM，不符合“拒绝手写 SQL”的诉求 | 不采用 |
| rbatis | 类 MyBatis 动态 SQL | 生态与工程成熟度不足，不符合工业级目标 | 不采用 |
| 保留 rusqlite + 仅做分层 | 编译最快、SQLite 特性可控 | 继续手写 SQL，违背本次决策 | 不采用 |

## 决策

1. **数据访问统一使用 SeaORM 2.0.4**（`sqlx-sqlite` + `runtime-tokio-rustls`），移除 `rusqlite` 依赖。
2. **严格 DDD 分层**：
   - `domain/repositories.rs`：仓储接口（Port）与 `Repositories` 聚合，应用层只依赖接口；
   - `domain/models.rs`：`RunSnapshot`、`SpillRef`、`OutboxEvent`、`ApprovalRecord` 等领域值对象；
   - `infrastructure/persistence/entities/`：按表拆分的 SeaORM 实体，与表一一对应，不暴露给应用层；
   - `infrastructure/persistence/mappers/`：按聚合拆分的实体↔领域/协议 DTO 及 JSON 列、时间戳、枚举转换；
   - `infrastructure/persistence/repositories/`：按聚合拆分的仓储实现，使用 Entity/Query Builder 完成查询与写入，
     负责事务、版本 CAS 与 Outbox 同事务写入；
   - `infrastructure/persistence/migrations/`：基于 `sea_query` DDL Builder 的单一 `baseline` 基线建库与领域化种子写入；
     正式稳定前只维护这一份基线并允许破坏性更新，不保留历史 v2+ 升级链，旧多版本开发库会被拒绝并要求重建。
3. **禁止越界**：`infrastructure::persistence` 之外不得出现 SQL、`sea_orm` 类型或裸连接调用；
   应用服务通过 `Arc<dyn XxxRepository>` 或 `Repositories` 注入。
4. **SQLite 运行参数**：连接池固定 `max_connections(1)` 保持单写者语义；启用 WAL、外键、
   `busy_timeout=5s` 与 `create_if_missing`。
5. **无兼容门面**：删除过渡期 `Store` 转发层与旧 `settings`/`provider_configs` 表；CLI、组合根与测试
   直接使用 `SqliteDatabase::repositories()` 返回的 `Repositories`，不保留任何旧架构兼容入口。
6. **测试契约**：每个仓储具备集成测试（见 `crates/oc-core/tests/persistence_ddd.rs`），
   覆盖事务原子性、版本冲突、Outbox、审批过期与快照版本拒绝。

## 后果

收益：

- 应用层彻底不感知表结构与 SQL，替换 Postgres/远程存储只需新增 Repository 适配器；
- 表结构、JSON 列与时间转换集中在 Mapper，测试可针对仓储接口注入内存实现；
- 写入语义（配置值+历史+Outbox、压缩+事件、会话+事件）在仓储事务内原子完成；
- 迁移由 sea-query Builder 生成，结构变更可类型化、可重构。

成本与后续：

- 依赖与编译时间增加；通过精简 SeaORM feature（关闭默认时间/Decimal/Arrow 等）控制；
- 少量 SQLite 特性（如 rowid 稳定排序）通过 query builder 表达式封装在仓储内部；
- 仍需补齐：`UnitOfWork` 跨仓储事务端口、Projection 重建、Outbox dispatcher；正式稳定后再设计版本化升级链与升级测试矩阵；
- 新增表必须同时提供 entity、mapper、repository 接口与实现、迁移与契约测试。

## 验证

- `cargo clippy --workspace --all-targets -- -D warnings` 与 `cargo xtask check` 通过；
- `crates/oc-core/tests/persistence_ddd.rs` 验证快照/Spill/Outbox/审批仓储契约；
- `crates/oc-core/tests/store_and_rpc.rs` 与 `harness_flow.rs` 验证原有持久化与 RPC 行为不回归；
- 评审检查：`rg "sea_orm|rusqlite|SELECT |INSERT |UPDATE |DELETE " crates/oc-core/src` 仅允许命中
  `infrastructure/persistence` 目录内。
