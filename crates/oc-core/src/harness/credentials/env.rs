//! 环境变量凭据提供者。

use secrecy::SecretString;

use super::ports::{CredentialError, CredentialProvider};
use super::reference::{CREDENTIAL_SCHEME_ENV, parse_credential_reference};

/// 从环境变量读取凭据；引用格式 `credential:env/VAR_NAME`。
#[derive(Debug, Default, Clone, Copy)]
pub struct EnvCredentialProvider;

impl CredentialProvider for EnvCredentialProvider {
    fn resolve(&self, reference: &str) -> Result<SecretString, CredentialError> {
        let (scheme, locator) = parse_credential_reference(reference)?;
        if scheme != CREDENTIAL_SCHEME_ENV {
            return Err(CredentialError::InvalidReference(reference.to_owned()));
        }
        let value =
            std::env::var(locator).map_err(|_| CredentialError::NotFound(locator.to_owned()))?;
        if value.trim().is_empty() {
            return Err(CredentialError::NotFound(locator.to_owned()));
        }
        Ok(SecretString::from(value))
    }
}
