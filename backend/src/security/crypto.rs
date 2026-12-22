use std::fmt;

use aes_gcm::{Aes256Gcm, KeyInit, Nonce, aead::Aead};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use rand::{RngCore, rngs::OsRng};
use secrecy::{ExposeSecret, SecretBox, SecretString};

const KEY_BYTES: usize = 32;
const NONCE_BYTES: usize = 12;
const TAG_BYTES: usize = 16;

pub struct EncryptionKey {
    version: String,
    material: SecretBox<[u8; KEY_BYTES]>,
}

impl fmt::Debug for EncryptionKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("EncryptionKey")
            .field("version", &self.version)
            .field("material", &"[REDACTED]")
            .finish()
    }
}

impl EncryptionKey {
    pub fn from_secret(secret: &SecretString, version: impl Into<String>) -> Result<Self, String> {
        let version = version.into();
        if version.trim().is_empty() {
            return Err("encryption key version cannot be empty".to_string());
        }
        let bytes = decode_key(secret)?;
        Ok(Self {
            version,
            material: SecretBox::new(Box::new(bytes)),
        })
    }

    pub fn version(&self) -> &str {
        &self.version
    }

    fn cipher(&self) -> Result<Aes256Gcm, String> {
        Aes256Gcm::new_from_slice(self.material.expose_secret().as_slice())
            .map_err(|_| "invalid encryption key".to_string())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncryptedCredential {
    pub ciphertext: Vec<u8>,
    pub nonce: Vec<u8>,
    pub tag: Vec<u8>,
    pub key_version: String,
}

pub fn encrypt_credential(
    plaintext: &SecretString,
    key: &EncryptionKey,
) -> Result<EncryptedCredential, String> {
    let cipher = key.cipher()?;
    let mut nonce_bytes = [0u8; NONCE_BYTES];
    OsRng.fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);

    let combined = cipher
        .encrypt(nonce, plaintext.expose_secret().as_bytes())
        .map_err(|_| "credential encryption failed".to_string())?;
    if combined.len() <= TAG_BYTES {
        return Err("credential encryption produced invalid output".to_string());
    }
    let split = combined.len() - TAG_BYTES;

    Ok(EncryptedCredential {
        ciphertext: combined[..split].to_vec(),
        nonce: nonce_bytes.to_vec(),
        tag: combined[split..].to_vec(),
        key_version: key.version().to_string(),
    })
}

pub fn decrypt_credential(
    encrypted: &EncryptedCredential,
    key: &EncryptionKey,
) -> Result<SecretString, String> {
    if encrypted.key_version != key.version() {
        return Err("encryption key version mismatch".to_string());
    }
    if encrypted.nonce.len() != NONCE_BYTES || encrypted.tag.len() != TAG_BYTES {
        return Err("encrypted credential has invalid length".to_string());
    }

    let cipher = key.cipher()?;
    let nonce = Nonce::from_slice(&encrypted.nonce);
    let mut combined = Vec::with_capacity(encrypted.ciphertext.len() + TAG_BYTES);
    combined.extend_from_slice(&encrypted.ciphertext);
    combined.extend_from_slice(&encrypted.tag);

    let plaintext = cipher
        .decrypt(nonce, combined.as_slice())
        .map_err(|_| "credential decryption failed".to_string())?;
    let text = String::from_utf8(plaintext)
        .map_err(|_| "decrypted credential is not valid UTF-8".to_string())?;
    Ok(SecretString::from(text))
}

fn decode_key(secret: &SecretString) -> Result<[u8; KEY_BYTES], String> {
    let encoded = secret.expose_secret().trim();
    let bytes = if encoded.len() == KEY_BYTES * 2 && encoded.bytes().all(|b| b.is_ascii_hexdigit())
    {
        decode_hex(encoded)?
    } else {
        BASE64
            .decode(encoded)
            .map_err(|_| "encryption key must be 32-byte hex or base64".to_string())?
    };

    bytes
        .try_into()
        .map_err(|_| "encryption key must be exactly 32 bytes".to_string())
}

fn decode_hex(input: &str) -> Result<Vec<u8>, String> {
    input
        .as_bytes()
        .chunks(2)
        .map(|pair| {
            let text = std::str::from_utf8(pair).map_err(|_| "invalid hex key".to_string())?;
            u8::from_str_radix(text, 16).map_err(|_| "invalid hex key".to_string())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{EncryptionKey, decrypt_credential, encrypt_credential};
    use secrecy::{ExposeSecret, SecretString};

    const KEY_HEX: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";

    fn test_key(version: &str) -> EncryptionKey {
        EncryptionKey::from_secret(&SecretString::from(KEY_HEX.to_string()), version)
            .expect("valid test key")
    }

    #[test]
    fn roundtrip_decrypts_original_credential() {
        let key = test_key("v1");
        let plaintext = SecretString::from("pilot-password-9x!Y".to_string());

        let encrypted = encrypt_credential(&plaintext, &key).expect("encrypt");
        let decrypted = decrypt_credential(&encrypted, &key).expect("decrypt");

        assert_eq!(decrypted.expose_secret(), plaintext.expose_secret());
        assert_eq!(encrypted.key_version, "v1");
        assert_ne!(encrypted.ciphertext, plaintext.expose_secret().as_bytes());
    }

    #[test]
    fn rejects_tampered_tag() {
        let key = test_key("v1");
        let plaintext = SecretString::from("pilot-password-9x!Y".to_string());
        let mut encrypted = encrypt_credential(&plaintext, &key).expect("encrypt");
        encrypted.tag[0] ^= 0xff;

        assert!(decrypt_credential(&encrypted, &key).is_err());
    }

    #[test]
    fn rejects_wrong_key_version() {
        let key = test_key("v1");
        let plaintext = SecretString::from("pilot-password-9x!Y".to_string());
        let mut encrypted = encrypt_credential(&plaintext, &key).expect("encrypt");
        encrypted.key_version = "v2".to_string();

        assert!(decrypt_credential(&encrypted, &key).is_err());
    }

    #[test]
    fn rejects_short_key() {
        let secret = SecretString::from("too-short".to_string());
        assert!(EncryptionKey::from_secret(&secret, "v1").is_err());
    }

    #[test]
    fn debug_output_redacts_key() {
        let rendered = format!("{:?}", test_key("v1"));
        assert!(!rendered.contains(KEY_HEX));
        assert!(rendered.contains("[REDACTED]"));
    }

    #[test]
    fn encrypted_credential_debug_has_no_plaintext() {
        let key = test_key("v1");
        let plaintext = SecretString::from("pilot-password-9x!Y".to_string());
        let encrypted = encrypt_credential(&plaintext, &key).expect("encrypt");
        let rendered = format!("{encrypted:?}");

        assert!(!rendered.contains("pilot-password"));
        assert_ne!(encrypted.ciphertext, plaintext.expose_secret().as_bytes());
        assert_eq!(encrypted.key_version, key.version());
    }
}
