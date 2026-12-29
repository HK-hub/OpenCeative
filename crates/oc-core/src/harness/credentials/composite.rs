//! 组合凭据提供者：按引用 scheme 路由到对应方案。

use std::sync::Arc;

use secrecy::SecretString;

use super::env::EnvCredentialProvider;
use super::file::FileCredentialProvider;
use super::keyring::KeyringCredentialProvider;
use super::ports::{CredentialError, CredentialProvider};
use super::reference::parse_credential_reference;

/// 组合凭据提供者：按引用 scheme 由对应 provider 解析。
pub struct CompositeCredentialProvider {
    providers: Vec<Arc<dyn CredentialProvider>>,
}

impl CompositeCredentialProvider {
    /// 使用给定提供者顺序创建组合解析器。
    pub fn new(providers: Vec<Arc<dyn CredentialProvider>>) -> Self {
        Self { providers }
    }

    /// 创建包含系统凭据库、受限文件与环境变量方案的默认组合。
    pub fn builtin() -> Self {
        Self::new(vec![
            Arc::new(KeyringCredentialProvider::new()),
            Arc::new(FileCredentialProvider),
            Arc::new(EnvCredentialProvider),
        ])
    }
}

impl CredentialProvider for CompositeCredentialProvider {
    fn resolve(&self, reference: &str) -> Result<SecretString, CredentialError> {
        let _ = parse_credential_reference(reference)?;
        for provider in &self.providers {
            match provider.resolve(reference) {
                Ok(secret) => return Ok(secret),
                Err(CredentialError::InvalidReference(_)) => continue,
                Err(error) => return Err(error),
            }
        }
        Err(CredentialError::InvalidReference(reference.to_owned()))
    }
}
