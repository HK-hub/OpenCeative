//! 凭据引用解析与脱敏测试。

use oc_core::harness::credentials::{
    CredentialProvider, EnvCredentialProvider, ExposeSecret, FileCredentialProvider, SecretString,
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
    let debug = format!("{secret:?}");
    assert!(
        debug.contains("REDACTED") && !debug.contains(secret.expose_secret()),
        "Debug 输出不得包含明文：{debug}"
    );
    assert_eq!(
        redact_secret(
            &format!("token={}", secret.expose_secret()),
            &SecretString::from(secret.expose_secret().to_owned())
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
    assert_eq!(SecretString::from("x").expose_secret(), "x");
}
