use std::fs;
use std::net::IpAddr;
use std::path::Path;

use argon2::Argon2;
use argon2::password_hash::phc::PasswordHash;
use argon2::password_hash::{PasswordHasher, PasswordVerifier};
use axum::http::Uri;
use secrecy::{ExposeSecret, SecretString};

pub mod crypto;

pub use crypto::{EncryptedCredential, EncryptionKey, decrypt_credential, encrypt_credential};

const MAX_SECRET_BYTES: u64 = 4096;
const MIN_PASSWORD_LENGTH: usize = 12;

pub fn read_secret_file(path: impl AsRef<Path>) -> Result<SecretString, String> {
    let path = path.as_ref();
    let metadata = fs::metadata(path).map_err(|_| "secret file cannot be read".to_string())?;
    if !metadata.is_file() {
        return Err("secret path is not a file".to_string());
    }
    if metadata.len() > MAX_SECRET_BYTES {
        return Err("secret file is too large".to_string());
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if metadata.mode() & 0o022 != 0 {
            return Err("secret file is writable by group or others".to_string());
        }
    }

    let bytes = fs::read(path).map_err(|_| "secret file cannot be read".to_string())?;
    let text =
        String::from_utf8(bytes).map_err(|_| "secret file must be valid UTF-8".to_string())?;
    let value = text.trim_end_matches(['\r', '\n']);
    if value.is_empty() {
        return Err("secret file is empty".to_string());
    }

    Ok(SecretString::from(value.to_string()))
}

pub fn load_encryption_key(config: &crate::config::Config) -> Result<EncryptionKey, String> {
    let path = config
        .encryption_key_file
        .as_ref()
        .ok_or_else(|| "LISTBRIDGE_ENCRYPTION_KEY_FILE is required".to_string())?;
    let secret = read_secret_file(path)?;
    EncryptionKey::from_secret(&secret, config.encryption_key_version.clone())
}

pub fn validate_sharepoint_url(input: &str) -> Result<(), String> {
    let uri = input
        .parse::<Uri>()
        .map_err(|_| "SharePoint URL must be a valid URI".to_string())?;
    if uri.scheme_str() != Some("https") {
        return Err("SharePoint URL must use HTTPS".to_string());
    }

    let authority = uri
        .authority()
        .ok_or_else(|| "SharePoint URL must include a host".to_string())?;
    if authority.as_str().contains('@') {
        return Err("SharePoint URL must not include userinfo".to_string());
    }
    if let Some(port) = authority.port_u16()
        && port != 443
    {
        return Err("SharePoint URL must use port 443".to_string());
    }

    let host = authority.host().trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() || host.parse::<IpAddr>().is_ok() {
        return Err("SharePoint URL host must be a Microsoft domain".to_string());
    }
    let allowed = [
        "sharepoint.com",
        "sharepoint.us",
        "sharepoint.cn",
        "sharepoint.de",
    ];
    if !allowed
        .iter()
        .any(|suffix| host == *suffix || host.ends_with(&format!(".{suffix}")))
    {
        return Err("SharePoint URL host is not allowed".to_string());
    }

    if uri.query().is_some() {
        return Err("SharePoint URL must not include a query string".to_string());
    }

    Ok(())
}

pub fn validate_password(password: &SecretString) -> Result<(), String> {
    let value = password.expose_secret();
    if value.chars().count() < MIN_PASSWORD_LENGTH {
        return Err("password must be at least 12 characters".to_string());
    }

    let lowered = value.to_ascii_lowercase();
    for denied in ["password", "admin123", "changeme", "listbridge", "welcome"] {
        if lowered.contains(denied) {
            return Err("password contains a common pattern".to_string());
        }
    }

    let mut classes = 0;
    if value
        .chars()
        .any(|character| character.is_ascii_lowercase())
    {
        classes += 1;
    }
    if value
        .chars()
        .any(|character| character.is_ascii_uppercase())
    {
        classes += 1;
    }
    if value.chars().any(|character| character.is_ascii_digit()) {
        classes += 1;
    }
    if value
        .chars()
        .any(|character| !character.is_ascii_alphanumeric())
    {
        classes += 1;
    }
    if classes < 3 {
        return Err("password must mix at least three character classes".to_string());
    }

    Ok(())
}

pub fn hash_password(password: &SecretString) -> Result<String, String> {
    Argon2::default()
        .hash_password(password.expose_secret().as_bytes())
        .map(|hash| hash.to_string())
        .map_err(|_| "password hashing failed".to_string())
}

pub fn verify_password(password: &SecretString, hash: &str) -> bool {
    let parsed = match PasswordHash::new(hash) {
        Ok(parsed) => parsed,
        Err(_) => return false,
    };
    Argon2::default()
        .verify_password(password.expose_secret().as_bytes(), &parsed)
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::{
        hash_password, read_secret_file, validate_password, validate_sharepoint_url,
        verify_password,
    };
    use secrecy::{ExposeSecret, SecretString};
    use std::fs;
    use uuid::Uuid;

    fn temp_secret_file(contents: &str) -> std::path::PathBuf {
        let path =
            std::env::temp_dir().join(format!("listbridge-secret-test-{}.txt", Uuid::new_v4()));
        fs::write(&path, contents).expect("write secret file");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600))
                .expect("set secret file permissions");
        }
        path
    }

    #[test]
    fn reads_secret_file_and_redacts_debug() {
        let path = temp_secret_file("s3cret-value\n");
        let secret = read_secret_file(&path).expect("read secret");
        assert_eq!(secret.expose_secret(), "s3cret-value");
        assert!(!format!("{secret:?}").contains("s3cret-value"));
        fs::remove_file(path).expect("remove secret file");
    }

    #[test]
    fn rejects_empty_secret_file() {
        let path = temp_secret_file("\n");
        assert!(read_secret_file(&path).is_err());
        fs::remove_file(path).expect("remove secret file");
    }

    #[test]
    fn accepts_read_only_world_readable_secret_file() {
        let path =
            std::env::temp_dir().join(format!("listbridge-secret-test-{}.txt", Uuid::new_v4()));
        fs::write(&path, "docker-secret\n").expect("write secret file");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o444))
                .expect("set secret file permissions");
        }
        let secret = read_secret_file(&path).expect("read read-only secret");
        assert_eq!(secret.expose_secret(), "docker-secret");
        fs::remove_file(path).expect("remove secret file");
    }

    #[test]
    fn rejects_weak_password() {
        let weak = SecretString::from("password123".to_string());
        assert!(validate_password(&weak).is_err());
    }

    #[test]
    fn accepts_strong_password() {
        let strong = SecretString::from("Tr0ub4dor&3-right".to_string());
        assert!(validate_password(&strong).is_ok());
    }

    #[test]
    fn hashes_and_verifies_password() {
        let password = SecretString::from("Tr0ub4dor&3-right".to_string());
        let hash = hash_password(&password).expect("hash password");
        assert!(hash.starts_with("$argon2id$"));
        assert!(verify_password(&password, &hash));
        let wrong = SecretString::from("wrong-password-42".to_string());
        assert!(!verify_password(&wrong, &hash));
    }

    #[test]
    fn accepts_sharepoint_https_url() {
        let url = "https://contoso.sharepoint.com/sites/Ops/Lists/Items";
        assert!(validate_sharepoint_url(url).is_ok());
    }

    #[test]
    fn rejects_non_https_sharepoint_url() {
        let url = "http://contoso.sharepoint.com/sites/Ops";
        assert!(validate_sharepoint_url(url).is_err());
    }

    #[test]
    fn rejects_private_ip_sharepoint_url() {
        let url = "https://127.0.0.1/sites/Ops";
        assert!(validate_sharepoint_url(url).is_err());
    }

    #[test]
    fn rejects_unknown_sharepoint_host() {
        let url = "https://internal.example.test/sites/Ops";
        assert!(validate_sharepoint_url(url).is_err());
    }

    #[test]
    fn rejects_custom_port_sharepoint_url() {
        let url = "https://contoso.sharepoint.com:8443/sites/Ops";
        assert!(validate_sharepoint_url(url).is_err());
    }

    #[test]
    fn rejects_userinfo_sharepoint_url() {
        let url = "https://user@contoso.sharepoint.com/sites/Ops";
        assert!(validate_sharepoint_url(url).is_err());
    }
}
