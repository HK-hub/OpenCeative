//! 凭据引用解析、凭据端口、提供者实现与脱敏工具。
//!
//! 配置中心与数据库只保存 `credential:<scheme>/<locator>` 引用，
//! 明文只在调用 Provider 或工具前通过 [`CredentialProvider`] 短暂解析。
//!
//! - `reference`：引用与 keyring locator 解析/校验；
//! - `ports`：`CredentialProvider` 端口与错误；
//! - `env`/`file`/`keyring`：环境变量、受限文件与系统凭据库适配；
//! - `composite`：按 scheme 路由的组合提供者；
//! - `redaction`：`SecretString` 与秘密脱敏。

mod composite;
mod env;
mod file;
mod keyring;
mod ports;
mod redaction;
mod reference;

pub use composite::CompositeCredentialProvider;
pub use env::EnvCredentialProvider;
pub use file::FileCredentialProvider;
pub use keyring::{KeyringCredentialProvider, KeyringStore, OsKeyringStore};
pub use ports::{CredentialError, CredentialProvider};
pub use redaction::{ExposeSecret, REDACTED_PLACEHOLDER, SecretString, redact_secret};
pub use reference::{
    CREDENTIAL_REF_SCHEME, CREDENTIAL_SCHEME_ENV, CREDENTIAL_SCHEME_FILE,
    CREDENTIAL_SCHEME_KEYRING, MAX_KEYRING_PART_CHARS, parse_credential_reference,
    parse_keyring_locator,
};
