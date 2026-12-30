//! 会话检查点子系统：对话时间线锚点、待办/工作区快照、选择性恢复与安全检查点。

mod error;
mod manager;
mod ports;
mod settings;
mod types;
mod workspace;

pub use error::CheckpointError;
pub use manager::{CheckpointManagerDeps, DefaultCheckpointManager, NoopCheckpointManager};
pub use ports::{CheckpointFuture, CheckpointManager, WorkspaceSnapshotBackend};
pub use settings::{
    CheckpointSettings, CheckpointSettingsError, DEFAULT_CHECKPOINT_EXCLUDE_GLOBS,
    DEFAULT_CHECKPOINT_MAX_FILE_BYTES, DEFAULT_CHECKPOINT_MAX_FILES,
    DEFAULT_CHECKPOINT_MAX_TOTAL_BYTES, DEFAULT_CHECKPOINT_OPERATION_TIMEOUT_MS,
    DEFAULT_CHECKPOINT_RETENTION_COUNT, MAX_CHECKPOINT_MAX_FILES,
    MAX_CHECKPOINT_OPERATION_TIMEOUT_MS, MAX_CHECKPOINT_RETENTION_COUNT,
};
pub use types::{
    CheckpointRestoreOutcome, GIT_SHADOW_BACKEND_ID, MAX_CHECKPOINT_LABEL_CHARS,
    REASON_CHECKPOINT_RESTORED, RestoreCheckpointRequest, RestorePolicy, SnapshotCapture,
    SnapshotChange, SnapshotChangeKind, SnapshotPolicy, SnapshotRef, SnapshotRestoreReport,
    TurnCheckpointContext,
};
pub use workspace::{GitShadowWorkspaceSnapshotBackend, default_app_data_dir};
