//! 仓储层稳定文本与分页常量。

pub(super) const OUTBOX_TOPIC_CONFIG_CHANGED: &str = "config.changed";
pub(super) const UNSET_ACTOR: &str = "system";
pub(super) const UNSET_REASON: &str = "unset";
pub(super) const EXPIRED_DECISION: &str = "expired";
pub(super) const OUTBOX_DEFAULT_PAGE_LIMIT: u32 = 100;
pub(super) const OUTBOX_MAX_PAGE_LIMIT: u32 = 1_000;
pub(super) const OUTBOX_FIELD_CONFIG_KEY: &str = "config_key";
pub(super) const OUTBOX_FIELD_SCOPE_TYPE: &str = "scope_type";
pub(super) const OUTBOX_FIELD_SCOPE_ID: &str = "scope_id";
pub(super) const OUTBOX_FIELD_VERSION: &str = "version";
pub(super) const OUTBOX_FIELD_VALUE: &str = "value";
pub(super) const OUTBOX_FIELD_DELETED: &str = "deleted";
