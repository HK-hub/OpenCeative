//! 项目实体到领域对象映射。

use oc_protocol::Project;

use super::common::to_u64;
use crate::infrastructure::persistence::entities;

pub(crate) fn project_to_domain(model: entities::project::Model) -> Project {
    Project {
        id: model.id,
        path: model.path,
        name: model.name,
        created_at_ms: to_u64(model.created_at_ms),
    }
}
