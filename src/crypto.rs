use aes::cipher::{block_padding::Pkcs7, BlockDecryptMut, KeyIvInit};
use anyhow::{bail, Context, Result};
use pbkdf2::pbkdf2_hmac;
use rand::RngCore;
use sha1::Sha1;

type Aes128CbcDec = cbc::Decryptor<aes::Aes128>;

/// Generate a random locally-administered pseudo-MAC address (e.g. `02-AB-CD-EF-12-34`).
pub fn generate_user_id() -> String {
    let mut raw = [0u8; 6];
    rand::thread_rng().fill_bytes(&mut raw);
    raw[0] = (raw[0] & 0xFE) | 0x02; // unicast, locally administered
    raw.iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join("-")
}

/// Decrypt the REGZA pairing password using PBKDF2-HMAC-SHA1 (1331 iterations, 16-byte key)
/// and AES-128-CBC with an all-zero 16-byte IV and PKCS#7 padding.
pub fn decrypt_password(pin: &str, salt: &str, encrypted_hex: &str) -> Result<String> {
    let encrypted_bytes =
        hex::decode(encrypted_hex.trim()).context("Failed to decode encrypted password hex")?;
    if encrypted_bytes.is_empty() || encrypted_bytes.len() % 16 != 0 {
        bail!(
            "Invalid encrypted password length: {} bytes",
            encrypted_bytes.len()
        );
    }

    let mut key = [0u8; 16];
    pbkdf2_hmac::<Sha1>(pin.as_bytes(), salt.as_bytes(), 1331, &mut key);

    let iv = [0u8; 16];
    let decrypted = Aes128CbcDec::new(&key.into(), &iv.into())
        .decrypt_padded_vec_mut::<Pkcs7>(&encrypted_bytes)
        .map_err(|_| anyhow::anyhow!("Failed to decrypt password (wrong PIN or corrupted data)"))?;

    String::from_utf8(decrypted).context("Decrypted password is not valid UTF-8/ASCII")
}

#[cfg(test)]
mod tests {
    use super::*;
    use aes::cipher::{block_padding::Pkcs7, BlockEncryptMut, KeyIvInit};

    type Aes128CbcEnc = cbc::Encryptor<aes::Aes128>;

    #[test]
    fn test_generate_user_id_format() {
        let uid = generate_user_id();
        let parts: Vec<&str> = uid.split('-').collect();
        assert_eq!(parts.len(), 6);
        let first = u8::from_str_radix(parts[0], 16).unwrap();
        assert_eq!(first & 0x03, 0x02, "must be unicast & locally administered");
    }

    #[test]
    fn test_decrypt_password_roundtrip() {
        let pin = "1234";
        let salt = "test_salt_value";
        let plaintext = b"REGZA_SECRET_PW";

        let mut key = [0u8; 16];
        pbkdf2_hmac::<Sha1>(pin.as_bytes(), salt.as_bytes(), 1331, &mut key);
        let iv = [0u8; 16];
        let ciphertext = Aes128CbcEnc::new(&key.into(), &iv.into())
            .encrypt_padded_vec_mut::<Pkcs7>(plaintext);

        let encrypted_hex = hex::encode(ciphertext);
        let decrypted = decrypt_password(pin, salt, &encrypted_hex).unwrap();
        assert_eq!(decrypted, "REGZA_SECRET_PW");
    }
}
