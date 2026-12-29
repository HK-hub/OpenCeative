//! 系统凭据库适配：Windows Credential Manager / macOS Keychain / Linux Secret Service。

use std::sync::Arc;

use secrecy::SecretString;

use super::ports::{CredentialError, CredentialProvider};
use super::reference::parse_keyring_locator;

/// 可注入的系统凭据库访问端口；测试可用内存 fake 替代，避免触碰本机凭据。
pub trait KeyringStore: Send + Sync {
    /// 读取 `(service, account)` 对应密码；不存在返回 [`CredentialError::NotFound`]。
    fn get_password(&self, service: &str, account: &str) -> Result<String, CredentialError>;
}

/// 基于 `keyring` crate（默认 `v1` 特性）的跨平台系统凭据库实现。
#[derive(Debug, Default, Clone, Copy)]
pub struct OsKeyringStore;

impl KeyringStore for OsKeyringStore {
    fn get_password(&self, service: &str, account: &str) -> Result<String, CredentialError> {
        let entry = keyring::Entry::new(service, account).map_err(map_keyring_error)?;
        entry.get_password().map_err(map_keyring_error)
    }
}

/// 系统凭据库凭据提供者；引用格式 `credential:keyring/<service>/<account>`。
pub struct KeyringCredentialProvider {
    store: Arc<dyn KeyringStore>,
}

impl KeyringCredentialProvider {
    /// 使用系统凭据库（`keyring::Entry`）创建提供者。
    pub fn new() -> Self {
        Self {
            store: Arc::new(OsKeyringStore),
        }
    }

    /// 使用自定义凭据库存储创建提供者（测试或平台适配）。
    pub fn with_store(store: Arc<dyn KeyringStore>) -> Self {
        Self { store }
    }
}

impl Default for KeyringCredentialProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl CredentialProvider for KeyringCredentialProvider {
    fn resolve(&self, reference: &str) -> Result<SecretString, CredentialError> {
        let (service, account) = parse_keyring_locator(reference)?;
        let value = self.store.get_password(service, account)?;
        if value.trim().is_empty() {
            return Err(CredentialError::NotFound(reference.to_owned()));
        }
        Ok(SecretString::from(value))
    }
}

fn map_keyring_error(error: keyring::Error) -> CredentialError {
    match error {
        keyring::Error::NoEntry => CredentialError::NotFound("keyring 条目不存在".to_owned()),
        keyring::Error::NoStorageAccess(inner) | keyring::Error::PlatformFailure(inner) => {
            CredentialError::Unavailable(inner.to_string())
        }
        keyring::Error::NoDefaultStore => {
            CredentialError::Unavailable("系统凭据库未初始化".to_owned())
        }
        keyring::Error::NotSupportedByStore(reason) => {
            CredentialError::Unavailable(format!("系统凭据库不支持该操作：{reason}"))
        }
        keyring::Error::Invalid(attribute, reason) => {
            CredentialError::InvalidReference(format!("keyring 参数 {attribute} 无效：{reason}"))
        }
        keyring::Error::TooLong(name, limit) => {
            CredentialError::InvalidReference(format!("keyring 参数 {name} 超过长度上限 {limit}"))
        }
        other => CredentialError::Io(other.to_string()),
    }
}
