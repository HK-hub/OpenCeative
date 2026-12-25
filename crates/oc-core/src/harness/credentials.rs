//! 凭据引用解析、凭据端口与脱敏工具。
//!
//! 配置中心与数据库只保存 `credential:<scheme>/<locator>` 引用，
//! 明文只在调用 Provider 或工具前通过 [`CredentialProvider`] 短暂解析。

use std::fmt;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

/// `credential:` 引用前缀。
pub const CREDENTIAL_REF_SCHEME: &str = "credential:";
/// 环境变量凭据方案。
pub const CREDENTIAL_SCHEME_ENV: &str = "env";
/// 受限文件凭据方案。
pub const CREDENTIAL_SCHEME_FILE: &str = "file";
/// 脱敏替换文本。
pub const REDACTED_PLACEHOLDER: &str = "***";

/// 脱敏字符串；`Debug` 输出不会泄露明文。
#[derive(Clone, PartialEq, Eq)]
pub struct SecretString(String);

impl SecretString {
    /// 包装明文秘密。
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// 仅在真正需要发送请求或写入凭据库的瞬间读取明文。
    pub fn expose_secret(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for SecretString {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SecretString(<redacted>)")
    }
}

/// 凭据解析错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CredentialError {
    /// 引用格式不合法。
    #[error("凭据引用无效：{0}")]
    InvalidReference(String),
    /// 引用指向的凭据不存在。
    #[error("凭据不存在：{0}")]
    NotFound(String),
    /// 凭据读取或权限校验失败。
    #[error("凭据读取失败：{0}")]
    Io(String),
}

/// 凭据解析端口。
pub trait CredentialProvider: Send + Sync {
    /// 按引用解析出秘密值。
    fn resolve(&self, reference: &str) -> Result<SecretString, CredentialError>;
}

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
        Ok(SecretString::new(value))
    }
}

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
        Ok(SecretString::new(trimmed.to_owned()))
    }
}

/// 组合凭据提供者：按顺序尝试，直到某个方案解析成功。
pub struct CompositeCredentialProvider {
    providers: Vec<Arc<dyn CredentialProvider>>,
}

impl CompositeCredentialProvider {
    /// 使用给定提供者顺序创建组合解析器。
    pub fn new(providers: Vec<Arc<dyn CredentialProvider>>) -> Self {
        Self { providers }
    }

    /// 创建包含环境变量与受限文件方案的默认组合。
    pub fn builtin() -> Self {
        Self::new(vec![
            Arc::new(EnvCredentialProvider),
            Arc::new(FileCredentialProvider),
        ])
    }
}

impl CredentialProvider for CompositeCredentialProvider {
    fn resolve(&self, reference: &str) -> Result<SecretString, CredentialError> {
        let (scheme, _) = parse_credential_reference(reference)?;
        for provider in &self.providers {
            match provider.resolve(reference) {
                Ok(secret) => return Ok(secret),
                Err(CredentialError::NotFound(_)) if scheme == CREDENTIAL_SCHEME_ENV => continue,
                Err(CredentialError::InvalidReference(_)) => continue,
                Err(error) => return Err(error),
            }
        }
        Err(CredentialError::NotFound(reference.to_owned()))
    }
}

/// 将文本中出现的已知秘密替换为脱敏占位符。
pub fn redact_secret(text: &str, secret: &SecretString) -> String {
    let value = secret.expose_secret();
    if value.is_empty() {
        return text.to_owned();
    }
    text.replace(value, REDACTED_PLACEHOLDER)
}

#[cfg(test)]
mod tests {
    use super::{
        CredentialProvider, EnvCredentialProvider, FileCredentialProvider, SecretString,
        parse_credential_reference, redact_secret,
    };

    #[test]
    fn parses_valid_and_invalid_references() {
        assert_eq!(
            parse_credential_reference("credential:env/OPENAI_API_KEY").expect("合法引用"),
            ("env", "OPENAI_API_KEY")
        );
        assert!(parse_credential_reference("plain-text").is_err());
        assert!(parse_credential_reference("credential:env/").is_err());
    }

    #[test]
    fn resolves_env_and_file_credentials_without_debug_leak() {
        let secret = EnvCredentialProvider
            .resolve("credential:env/PATH")
            .expect("环境变量凭据可解析");
        assert!(!secret.expose_secret().is_empty());
        assert_eq!(format!("{secret:?}"), "SecretString(<redacted>)");
        assert_eq!(
            redact_secret(
                &format!("token={}", secret.expose_secret()),
                &SecretString::new(secret.expose_secret().to_owned())
            ),
            "token=***"
        );

        let path = std::env::temp_dir().join(format!(
            "opencreative-credential-{}.txt",
            uuid::Uuid::new_v4()
        ));
        std::fs::write(&path, "file-secret\n").expect("写入测试凭据文件");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))
                .expect("设置 0600 权限");
        }
        let reference = format!("credential:file/{}", path.display());
        let resolved = FileCredentialProvider
            .resolve(&reference)
            .expect("文件凭据可解析");
        assert_eq!(resolved.expose_secret(), "file-secret");
        let _ = std::fs::remove_file(&path);
        assert_eq!(SecretString::new("x").expose_secret(), "x");
    }
}
