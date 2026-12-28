//! Linux Landlock：只读全盘 + 指定路径可写。
//!
//! 规则集在助手进程内建立并 `restrict_self`，随后 `exec` 目标命令；因此限制
//! 对目标进程及其子进程生效，且不需要 `unsafe` 或 `pre_exec`。

use std::path::Path;

use landlock::{
    ABI, Access, AccessFs, PathBeneath, PathFd, Ruleset, RulesetAttr, RulesetCreatedAttr,
    RulesetStatus,
};

/// Landlock 不可用或应用失败的原因。
#[derive(Debug, thiserror::Error)]
pub enum LandlockError {
    /// 当前内核不支持 Landlock。
    #[error("当前内核不支持 Landlock（ABI 不可用）：{0}")]
    Unsupported(String),
    /// 规则集或路径规则构建失败。
    #[error("Landlock 规则应用失败：{0}")]
    Apply(String),
}

/// 应用 Landlock：读+执行全盘放行，仅 `write_paths` 可写。
pub fn apply(write_paths: &[String]) -> Result<(), LandlockError> {
    let abi = ABI::V1;
    let mut ruleset = Ruleset::default()
        .handle_access(AccessFs::from_all(abi))
        .map_err(|error| LandlockError::Unsupported(error.to_string()))?
        .create()
        .map_err(|error| LandlockError::Apply(error.to_string()))?;

    let read_only_root =
        PathFd::new(Path::new("/")).map_err(|error| LandlockError::Apply(error.to_string()))?;
    ruleset = ruleset
        .add_rule(PathBeneath::new(read_only_root, AccessFs::from_read(abi)))
        .map_err(|error| LandlockError::Apply(error.to_string()))?;

    for path in write_paths {
        let fd = PathFd::new(Path::new(path))
            .map_err(|error| LandlockError::Apply(format!("{path}: {error}")))?;
        ruleset = ruleset
            .add_rule(PathBeneath::new(fd, AccessFs::from_all(abi)))
            .map_err(|error| LandlockError::Apply(format!("{path}: {error}")))?;
    }

    let status = ruleset
        .restrict_self()
        .map_err(|error| LandlockError::Apply(error.to_string()))?;
    match status.ruleset {
        RulesetStatus::FullyEnforced | RulesetStatus::PartiallyEnforced => Ok(()),
        RulesetStatus::NotEnforced => {
            Err(LandlockError::Unsupported("内核未启用 Landlock".to_owned()))
        }
    }
}
