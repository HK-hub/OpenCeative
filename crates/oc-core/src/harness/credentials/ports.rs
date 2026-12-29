//! 凭据解析端口与错误类型。

use secrecy::SecretString;

/// 凭据解析错误；错误消息不得包含密码/Token 明文。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CredentialError {
    /// 引用格式不合法。
    #[error("凭据引用无效：{0}")]
    InvalidReference(String),
    /// 引用指向的凭据不存在。
    #[error("凭据不存在：{0}")]
    NotFound(String),
    /// 系统凭据库不可用（未初始化、拒绝访问或平台不支持）。
    #[error("系统凭据库不可用：{0}")]
    Unavailable(String),
    /// 凭据读取或权限校验失败。
    #[error("凭据读取失败：{0}")]
    Io(String),
}

/// 凭据解析端口。
pub trait CredentialProvider: Send + Sync {
    /// 按引用解析出秘密值。
    fn resolve(&self, reference: &str) -> Result<SecretString, CredentialError>;
}
