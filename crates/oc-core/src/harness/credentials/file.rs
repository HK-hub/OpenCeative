//! 受限权限文件凭据提供者。

use std::fs;
use std::path::PathBuf;

use secrecy::SecretString;

use super::ports::{CredentialError, CredentialProvider};
use super::reference::{CREDENTIAL_SCHEME_FILE, parse_credential_reference};

/// 从受限权限文件读取凭据；引用格式 `credential:file/<path>`。
///
/// Unix 下要求文件权限不向组或其他用户开放（`0600` 语义）；
/// Windows 依赖用户目录 ACL 隔离。
#[derive(Debug, Default, Clone, Copy)]
pub struct FileCredentialProvider;

impl CredentialProvider for FileCredentialProvider {
    fn resolve(&self, reference: &str) -> Result<SecretString, CredentialError> {
        let (scheme, locator) = parse_credential_reference(reference)?;
        if scheme != CREDENTIAL_SCHEME_FILE {
            return Err(CredentialError::InvalidReference(reference.to_owned()));
        }
        let path = PathBuf::from(locator);
        if !path.is_file() {
            return Err(CredentialError::NotFound(locator.to_owned()));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let metadata =
                fs::metadata(&path).map_err(|error| CredentialError::Io(error.to_string()))?;
            if metadata.permissions().mode() & 0o077 != 0 {
                return Err(CredentialError::Io(format!(
                    "凭据文件权限过宽，要求仅当前用户可读写：{}",
                    path.display()
                )));
            }
        }
        let content =
            fs::read_to_string(&path).map_err(|error| CredentialError::Io(error.to_string()))?;
        let trimmed = content.trim();
        if trimmed.is_empty() {
            return Err(CredentialError::NotFound(locator.to_owned()));
        }
        Ok(SecretString::from(trimmed.to_owned()))
    }
}
