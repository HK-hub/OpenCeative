//! `credential:` 引用解析与 keyring locator 校验。

use super::ports::CredentialError;

/// `credential:` 引用前缀。
pub const CREDENTIAL_REF_SCHEME: &str = "credential:";
/// 环境变量凭据方案。
pub const CREDENTIAL_SCHEME_ENV: &str = "env";
/// 受限文件凭据方案。
pub const CREDENTIAL_SCHEME_FILE: &str = "file";
/// 系统凭据库方案。
pub const CREDENTIAL_SCHEME_KEYRING: &str = "keyring";
/// keyring service/account 单段最大字符数。
pub const MAX_KEYRING_PART_CHARS: usize = 256;

/// 解析 `credential:<scheme>/<locator>` 引用。
pub fn parse_credential_reference(reference: &str) -> Result<(&str, &str), CredentialError> {
    let body = reference
        .strip_prefix(CREDENTIAL_REF_SCHEME)
        .ok_or_else(|| CredentialError::InvalidReference(reference.to_owned()))?;
    let (scheme, locator) = body
        .split_once('/')
        .ok_or_else(|| CredentialError::InvalidReference(reference.to_owned()))?;
    if scheme.trim().is_empty() || locator.trim().is_empty() {
        return Err(CredentialError::InvalidReference(reference.to_owned()));
    }
    Ok((scheme, locator))
}

/// 解析 `credential:keyring/<service>/<account>` 中的 service 与 account。
///
/// 两段都必须非空、无首尾空白、无控制字符且各自不超过
/// [`MAX_KEYRING_PART_CHARS`] 字符；account 不得再包含 `/`。
pub fn parse_keyring_locator(reference: &str) -> Result<(&str, &str), CredentialError> {
    let (scheme, locator) = parse_credential_reference(reference)?;
    if scheme != CREDENTIAL_SCHEME_KEYRING {
        return Err(CredentialError::InvalidReference(reference.to_owned()));
    }
    let (service, account) = locator
        .split_once('/')
        .ok_or_else(|| CredentialError::InvalidReference(reference.to_owned()))?;
    if invalid_keyring_part(service) || invalid_keyring_part(account) || account.contains('/') {
        return Err(CredentialError::InvalidReference(reference.to_owned()));
    }
    Ok((service, account))
}

fn invalid_keyring_part(part: &str) -> bool {
    let trimmed = part.trim();
    trimmed.is_empty()
        || trimmed != part
        || trimmed.chars().count() > MAX_KEYRING_PART_CHARS
        || trimmed.chars().any(char::is_control)
}
