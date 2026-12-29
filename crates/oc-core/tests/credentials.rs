//! 凭据引用解析与脱敏测试。

use std::collections::HashMap;
use std::sync::Arc;

use oc_core::harness::credentials::CredentialProvider;
use oc_core::harness::credentials::{
    CompositeCredentialProvider, CredentialError, EnvCredentialProvider, ExposeSecret,
    FileCredentialProvider, KeyringCredentialProvider, KeyringStore, SecretString,
    parse_credential_reference, parse_keyring_locator, redact_secret,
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

#[derive(Default)]
struct FakeKeyringStore {
    entries: HashMap<(String, String), String>,
    unavailable: bool,
}

impl KeyringStore for FakeKeyringStore {
    fn get_password(&self, service: &str, account: &str) -> Result<String, CredentialError> {
        if self.unavailable {
            return Err(CredentialError::Unavailable("凭据库已锁定".to_owned()));
        }
        self.entries
            .get(&(service.to_owned(), account.to_owned()))
            .cloned()
            .ok_or_else(|| CredentialError::NotFound(format!("{service}/{account}")))
    }
}

#[test]
fn parses_keyring_references_and_rejects_invalid_parts() {
    assert_eq!(
        parse_keyring_locator("credential:keyring/opencreative/OPENAI_API_KEY")
            .expect("合法 keyring 引用"),
        ("opencreative", "OPENAI_API_KEY")
    );
    for invalid in [
        "credential:keyring/opencreative",
        "credential:keyring//OPENAI_API_KEY",
        "credential:keyring/opencreative/",
        "credential:keyring/opencreative/a/b",
        "credential:keyring/ opencreative/OPENAI_API_KEY",
        "credential:keyring/open\ncreative/OPENAI_API_KEY",
        "credential:env/OPENAI_API_KEY",
    ] {
        assert!(
            matches!(
                parse_keyring_locator(invalid),
                Err(CredentialError::InvalidReference(_))
            ),
            "应拒绝：{invalid}"
        );
    }
    let long_service = "s".repeat(257);
    let reference = format!("credential:keyring/{long_service}/OPENAI_API_KEY");
    assert!(matches!(
        parse_keyring_locator(&reference),
        Err(CredentialError::InvalidReference(_))
    ));
}

#[test]
fn keyring_provider_resolves_with_fake_store_and_maps_errors() {
    let mut store = FakeKeyringStore::default();
    store.entries.insert(
        ("opencreative".to_owned(), "OPENAI_API_KEY".to_owned()),
        "sk-test-secret".to_owned(),
    );
    store.entries.insert(
        ("opencreative".to_owned(), "EMPTY".to_owned()),
        "  ".to_owned(),
    );
    let provider = KeyringCredentialProvider::with_store(Arc::new(store));
    let secret = provider
        .resolve("credential:keyring/opencreative/OPENAI_API_KEY")
        .expect("fake keyring 可解析");
    assert_eq!(secret.expose_secret(), "sk-test-secret");
    let debug = format!("{secret:?}");
    assert!(
        !debug.contains("sk-test-secret") && debug.contains("REDACTED"),
        "Debug 输出不得泄漏秘密：{debug}"
    );
    assert!(matches!(
        provider.resolve("credential:keyring/opencreative/MISSING"),
        Err(CredentialError::NotFound(_))
    ));
    assert!(matches!(
        provider.resolve("credential:keyring/opencreative/EMPTY"),
        Err(CredentialError::NotFound(_))
    ));
    assert!(matches!(
        provider.resolve("credential:keyring/opencreative"),
        Err(CredentialError::InvalidReference(_))
    ));

    let unavailable = KeyringCredentialProvider::with_store(Arc::new(FakeKeyringStore {
        unavailable: true,
        ..FakeKeyringStore::default()
    }));
    assert_eq!(
        unavailable
            .resolve("credential:keyring/opencreative/OPENAI_API_KEY")
            .err(),
        Some(CredentialError::Unavailable("凭据库已锁定".to_owned()))
    );
}

#[test]
fn composite_routes_by_scheme_without_masking_keyring_failures() {
    let mut store = FakeKeyringStore::default();
    store.entries.insert(
        ("opencreative".to_owned(), "KEY".to_owned()),
        "keyring-value".to_owned(),
    );
    let composite = CompositeCredentialProvider::new(vec![
        Arc::new(KeyringCredentialProvider::with_store(Arc::new(store))),
        Arc::new(FileCredentialProvider),
        Arc::new(EnvCredentialProvider),
    ]);
    assert!(
        !composite
            .resolve("credential:env/PATH")
            .expect("env 路由")
            .expose_secret()
            .is_empty()
    );
    assert_eq!(
        composite
            .resolve("credential:keyring/opencreative/KEY")
            .expect("keyring 路由")
            .expose_secret(),
        "keyring-value"
    );
    assert!(matches!(
        composite.resolve("credential:keyring/opencreative/MISSING"),
        Err(CredentialError::NotFound(_))
    ));

    let unavailable = CompositeCredentialProvider::new(vec![
        Arc::new(KeyringCredentialProvider::with_store(Arc::new(
            FakeKeyringStore {
                unavailable: true,
                ..FakeKeyringStore::default()
            },
        ))),
        Arc::new(EnvCredentialProvider),
    ]);
    assert!(matches!(
        unavailable.resolve("credential:keyring/opencreative/KEY"),
        Err(CredentialError::Unavailable(_))
    ));
    assert!(
        !CompositeCredentialProvider::builtin()
            .resolve("credential:env/PATH")
            .expect("builtin env 路由")
            .expose_secret()
            .is_empty()
    );
}

#[test]
#[ignore = "需要本机系统凭据库；显式运行 --ignored"]
fn os_keyring_roundtrip_when_explicitly_enabled() {
    let service = "opencreative-test";
    let account = format!("roundtrip-{}", std::process::id());
    let reference = format!("credential:keyring/{service}/{account}");
    let entry = keyring::Entry::new(service, &account).expect("打开系统凭据库条目");
    let _ = entry.delete_credential();
    entry
        .set_password("keyring-test-secret")
        .expect("写入测试凭据");
    let provider = KeyringCredentialProvider::new();
    let secret = provider.resolve(&reference).expect("读取系统凭据");
    assert_eq!(secret.expose_secret(), "keyring-test-secret");
    entry.delete_credential().expect("清理测试凭据");
}
