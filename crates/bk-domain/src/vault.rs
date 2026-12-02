//! 2-Layer **AES-256-GCM** Envelope Encryption for HUST Computer & Research Lab Door PINs.
//!
//! Security properties (NIST SP 800-38D):
//! - Layer 1 (DEK): Every credential row uses a fresh CSPRNG 256-bit Data Encryption Key (DEK)
//!   and 96-bit nonce (`pin_nonce`) encrypting the plaintext PIN with canonical AAD
//!   `pin|<lab_id>|<cred_id>|<kek_id>`.
//! - Layer 2 (KEK): The 32-byte DEK is wrapped with AES-256-GCM under the active Key Encryption
//!   Key (`kek_id`) and a fresh 96-bit nonce (`dek_nonce`) with canonical AAD
//!   `dek|<lab_id>|<cred_id>|<kek_id>`.
//! - All secret key material and decrypted PINs live in `zeroize::Zeroizing` buffers so memory
//!   is scrubbed on drop.
//! - Key-ring rotation: older `kek_id`s remain readable until re-wrapped via [`LabVaultCipher::rewrap_envelope`].

use std::collections::BTreeMap;

use aes_gcm::{
    Aes256Gcm, Nonce,
    aead::{Aead, KeyInit, Payload},
};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use thiserror::Error;
use uuid::Uuid;
use zeroize::Zeroizing;

type HmacSha256 = Hmac<Sha256>;

/// Required byte length of an AES-256 key (DEK or KEK).
pub const AES_256_KEY_LEN: usize = 32;
/// Required byte length of an AES-GCM standard 96-bit nonce.
pub const AES_GCM_NONCE_LEN: usize = 12;
/// AES-GCM authentication tag size in bytes.
pub const AES_GCM_TAG_LEN: usize = 16;
/// Exact byte length of a wrapped 32-byte DEK (`32 + 16` tag).
pub const WRAPPED_DEK_LEN: usize = AES_256_KEY_LEN + AES_GCM_TAG_LEN;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum VaultError {
    #[error("active KEK id '{0}' is missing from the key ring")]
    MissingActiveKek(String),
    #[error("unknown KEK id '{0}' in key ring")]
    UnknownKek(String),
    #[error("invalid hex KEK '{key_id}': expected 64 hex chars (32 bytes)")]
    InvalidHexKek { key_id: String },
    #[error("invalid PIN format: expected 4..=32 visible ASCII characters")]
    InvalidPinFormat,
    #[error("invalid PIN digit length {0}: expected 6..=10 digits")]
    InvalidPinLength(usize),
    #[error("invalid wrapped DEK length: expected {WRAPPED_DEK_LEN} bytes, got {0}")]
    InvalidWrappedDekLen(usize),
    #[error("invalid nonce length: expected {AES_GCM_NONCE_LEN} bytes, got {0}")]
    InvalidNonceLen(usize),
    #[error("CSPRNG failure: {0}")]
    Rng(String),
    #[error("AES-256-GCM encryption failed")]
    EncryptFailed,
    #[error("AES-256-GCM authentication or decryption failed (tampered ciphertext, nonce, or AAD)")]
    DecryptFailed,
    #[error("decrypted PIN is not valid UTF-8")]
    InvalidUtf8,
    #[error("HMAC key error")]
    HmacKey,
}

/// Persisted 2-layer AES-256-GCM encrypted door credential envelope.
/// Contains zero plaintext secrets and maps 1-to-1 to `public.lab_door_credentials`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EncryptedPinEnvelope {
    pub encrypted_dek: Vec<u8>,
    pub dek_nonce: [u8; AES_GCM_NONCE_LEN],
    pub encrypted_pin: Vec<u8>,
    pub pin_nonce: [u8; AES_GCM_NONCE_LEN],
    pub kek_id: String,
}

/// Key-ring-backed 2-layer AES-256-GCM envelope cipher.
#[derive(Clone)]
pub struct LabVaultCipher {
    active_kek_id: String,
    kek_ring: BTreeMap<String, Zeroizing<[u8; AES_256_KEY_LEN]>>,
}

impl std::fmt::Debug for LabVaultCipher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LabVaultCipher")
            .field("active_kek_id", &self.active_kek_id)
            .field("kek_ids", &self.kek_ring.keys().collect::<Vec<_>>())
            .finish()
    }
}

impl LabVaultCipher {
    /// Constructs a cipher from an explicit active KEK ID and raw 32-byte key ring.
    pub fn new(
        active_kek_id: impl Into<String>,
        kek_ring: BTreeMap<String, [u8; AES_256_KEY_LEN]>,
    ) -> Result<Self, VaultError> {
        let active_kek_id = active_kek_id.into();
        if !kek_ring.contains_key(&active_kek_id) {
            return Err(VaultError::MissingActiveKek(active_kek_id));
        }
        let zeroized_ring = kek_ring
            .into_iter()
            .map(|(k, v)| (k, Zeroizing::new(v)))
            .collect();
        Ok(Self {
            active_kek_id,
            kek_ring: zeroized_ring,
        })
    }

    /// Constructs a cipher from hex-encoded 32-byte keys (e.g. `LAB_VAULT_KEK_RING`).
    pub fn from_hex_ring<K, V>(
        active_kek_id: impl Into<String>,
        entries: impl IntoIterator<Item = (K, V)>,
    ) -> Result<Self, VaultError>
    where
        K: Into<String>,
        V: AsRef<str>,
    {
        let mut ring = BTreeMap::new();
        for (kid, hex_val) in entries {
            let key_id = kid.into();
            let raw =
                hex::decode(hex_val.as_ref().trim()).map_err(|_| VaultError::InvalidHexKek {
                    key_id: key_id.clone(),
                })?;
            let key: [u8; AES_256_KEY_LEN] =
                raw.try_into().map_err(|_| VaultError::InvalidHexKek {
                    key_id: key_id.clone(),
                })?;
            ring.insert(key_id, key);
        }
        Self::new(active_kek_id, ring)
    }

    #[must_use]
    pub fn active_kek_id(&self) -> &str {
        &self.active_kek_id
    }

    /// Builds canonical AAD binding `(layer, lab_id, cred_id, kek_id)` so ciphertext cannot
    /// be transplanted across labs, credentials, or KEK versions.
    #[must_use]
    pub fn build_aad(layer: &str, lab_id: Uuid, cred_id: Uuid, kek_id: &str) -> Vec<u8> {
        format!("{layer}|{lab_id}|{cred_id}|{kek_id}").into_bytes()
    }

    /// Encrypts `plaintext_pin` under a fresh CSPRNG 256-bit DEK and wraps the DEK under
    /// `self.active_kek_id`, binding both layers to `lab_id|cred_id|kek_id`.
    pub fn encrypt_pin(
        &self,
        lab_id: Uuid,
        cred_id: Uuid,
        plaintext_pin: &str,
    ) -> Result<EncryptedPinEnvelope, VaultError> {
        validate_pin_format(plaintext_pin)?;
        let kek = self
            .kek_ring
            .get(&self.active_kek_id)
            .ok_or_else(|| VaultError::MissingActiveKek(self.active_kek_id.clone()))?;

        // 1. Fresh CSPRNG 256-bit DEK + 96-bit nonces
        let mut dek = Zeroizing::new([0_u8; AES_256_KEY_LEN]);
        let mut pin_nonce = [0_u8; AES_GCM_NONCE_LEN];
        let mut dek_nonce = [0_u8; AES_GCM_NONCE_LEN];
        fill_random(&mut dek[..])?;
        fill_random(&mut pin_nonce)?;
        fill_random(&mut dek_nonce)?;

        // 2. Layer 1: Encrypt PIN with DEK (AAD binds lab_id|cred_id|kek_id)
        let pin_aad = Self::build_aad("pin", lab_id, cred_id, &self.active_kek_id);
        let dek_cipher =
            Aes256Gcm::new_from_slice(&dek[..]).map_err(|_| VaultError::EncryptFailed)?;
        let encrypted_pin = dek_cipher
            .encrypt(
                &Nonce::from(pin_nonce),
                Payload {
                    msg: plaintext_pin.as_bytes(),
                    aad: &pin_aad,
                },
            )
            .map_err(|_| VaultError::EncryptFailed)?;

        // 3. Layer 2: Wrap DEK with active KEK (AAD binds lab_id|cred_id|kek_id)
        let dek_aad = Self::build_aad("dek", lab_id, cred_id, &self.active_kek_id);
        let kek_cipher =
            Aes256Gcm::new_from_slice(&kek[..]).map_err(|_| VaultError::EncryptFailed)?;
        let encrypted_dek = kek_cipher
            .encrypt(
                &Nonce::from(dek_nonce),
                Payload {
                    msg: &dek[..],
                    aad: &dek_aad,
                },
            )
            .map_err(|_| VaultError::EncryptFailed)?;

        Ok(EncryptedPinEnvelope {
            encrypted_dek,
            dek_nonce,
            encrypted_pin,
            pin_nonce,
            kek_id: self.active_kek_id.clone(),
        })
    }

    /// Authenticates and decrypts an [`EncryptedPinEnvelope`], returning the PIN in a
    /// [`Zeroizing<String>`] buffer. Any tamper in ciphertext, nonce, `lab_id`, `cred_id`,
    /// or `kek_id` returns [`VaultError::DecryptFailed`].
    pub fn decrypt_pin(
        &self,
        lab_id: Uuid,
        cred_id: Uuid,
        envelope: &EncryptedPinEnvelope,
    ) -> Result<Zeroizing<String>, VaultError> {
        if envelope.encrypted_dek.len() != WRAPPED_DEK_LEN {
            return Err(VaultError::InvalidWrappedDekLen(
                envelope.encrypted_dek.len(),
            ));
        }
        let kek = self
            .kek_ring
            .get(&envelope.kek_id)
            .ok_or_else(|| VaultError::UnknownKek(envelope.kek_id.clone()))?;

        // 1. Layer 2 unwrap: decrypt DEK under envelope.kek_id
        let dek_aad = Self::build_aad("dek", lab_id, cred_id, &envelope.kek_id);
        let kek_cipher =
            Aes256Gcm::new_from_slice(&kek[..]).map_err(|_| VaultError::DecryptFailed)?;
        let dek_bytes = Zeroizing::new(
            kek_cipher
                .decrypt(
                    &Nonce::from(envelope.dek_nonce),
                    Payload {
                        msg: &envelope.encrypted_dek,
                        aad: &dek_aad,
                    },
                )
                .map_err(|_| VaultError::DecryptFailed)?,
        );
        if dek_bytes.len() != AES_256_KEY_LEN {
            return Err(VaultError::DecryptFailed);
        }

        // 2. Layer 1 decrypt: decrypt PIN under unwrapped DEK
        let pin_aad = Self::build_aad("pin", lab_id, cred_id, &envelope.kek_id);
        let dek_cipher =
            Aes256Gcm::new_from_slice(&dek_bytes[..]).map_err(|_| VaultError::DecryptFailed)?;
        let pin_bytes = Zeroizing::new(
            dek_cipher
                .decrypt(
                    &Nonce::from(envelope.pin_nonce),
                    Payload {
                        msg: &envelope.encrypted_pin,
                        aad: &pin_aad,
                    },
                )
                .map_err(|_| VaultError::DecryptFailed)?,
        );

        let pin_str = String::from_utf8(pin_bytes.to_vec()).map_err(|_| VaultError::InvalidUtf8)?;
        Ok(Zeroizing::new(pin_str))
    }

    /// Re-encrypts an existing credential envelope under `self.active_kek_id` with a fresh DEK
    /// and fresh nonces (zero-downtime KEK rotation keeping the same physical door PIN).
    pub fn rewrap_envelope(
        &self,
        lab_id: Uuid,
        cred_id: Uuid,
        old_envelope: &EncryptedPinEnvelope,
    ) -> Result<EncryptedPinEnvelope, VaultError> {
        let pin = self.decrypt_pin(lab_id, cred_id, old_envelope)?;
        self.encrypt_pin(lab_id, cred_id, &pin)
    }
}

/// Generates a CSPRNG numeric PIN of `digits` (6..=10) using unbiased rejection sampling,
/// rejecting trivial sequences (all identical digits, ascending/descending runs).
pub fn generate_numeric_pin(digits: usize) -> Result<Zeroizing<String>, VaultError> {
    if !(6..=10).contains(&digits) {
        return Err(VaultError::InvalidPinLength(digits));
    }
    let mut buf = [0_u8; 32];
    for _attempt in 0..64 {
        let mut pin = String::with_capacity(digits);
        while pin.len() < digits {
            fill_random(&mut buf)?;
            for &b in &buf {
                // Unbiased rejection sampling: 250 = 25 * 10
                if b < 250 {
                    pin.push(char::from(b'0' + (b % 10)));
                    if pin.len() == digits {
                        break;
                    }
                }
            }
        }
        if !is_trivial_pin(&pin) {
            return Ok(Zeroizing::new(pin));
        }
    }
    Err(VaultError::Rng(
        "failed to generate non-trivial PIN".to_owned(),
    ))
}

/// Generates a 16-character uppercase hex watermark nonce for audited PIN reveals.
pub fn generate_watermark_nonce() -> Result<String, VaultError> {
    let mut raw = [0_u8; 8];
    fill_random(&mut raw)?;
    Ok(hex::encode_upper(raw))
}

/// Computes keyed HMAC-SHA256(`lab_id || "|" || pin`) for deduplicating recently used PINs
/// within a lab without storing plaintext.
pub fn compute_pin_dedup_hmac(
    hmac_key: &[u8],
    lab_id: Uuid,
    plaintext_pin: &str,
) -> Result<[u8; 32], VaultError> {
    let mut mac = <HmacSha256 as Mac>::new_from_slice(hmac_key).map_err(|_| VaultError::HmacKey)?;
    mac.update(b"bkspace-pin-dedup-v1|");
    mac.update(lab_id.as_bytes());
    mac.update(b"|");
    mac.update(plaintext_pin.as_bytes());
    let mut out = [0_u8; 32];
    out.copy_from_slice(&mac.finalize().into_bytes());
    Ok(out)
}

fn fill_random(dest: &mut [u8]) -> Result<(), VaultError> {
    getrandom::fill(dest).map_err(|e| VaultError::Rng(e.to_string()))
}

fn validate_pin_format(pin: &str) -> Result<(), VaultError> {
    let bytes = pin.as_bytes();
    if !(4..=32).contains(&bytes.len()) || !bytes.iter().all(|b| b.is_ascii_graphic()) {
        return Err(VaultError::InvalidPinFormat);
    }
    Ok(())
}

fn is_trivial_pin(pin: &str) -> bool {
    let bytes = pin.as_bytes();
    if bytes.is_empty() {
        return true;
    }
    // All identical digits (e.g. 000000, 888888)
    if bytes.iter().all(|&b| b == bytes[0]) {
        return true;
    }
    // Strictly ascending mod 10 (e.g. 123456) or descending (654321)
    let asc = bytes
        .windows(2)
        .all(|w| (w[0] - b'0' + 1) % 10 == (w[1] - b'0'));
    let desc = bytes
        .windows(2)
        .all(|w| (w[1] - b'0' + 1) % 10 == (w[0] - b'0'));
    asc || desc
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_cipher_v1() -> LabVaultCipher {
        let mut ring = BTreeMap::new();
        ring.insert("kek-2026-q1".to_owned(), [0x11_u8; 32]);
        LabVaultCipher::new("kek-2026-q1", ring).expect("valid v1 cipher")
    }

    fn sample_cipher_v2() -> LabVaultCipher {
        let mut ring = BTreeMap::new();
        ring.insert("kek-2026-q1".to_owned(), [0x11_u8; 32]);
        ring.insert("kek-2026-q2".to_owned(), [0x22_u8; 32]);
        LabVaultCipher::new("kek-2026-q2", ring).expect("valid v2 cipher")
    }

    #[test]
    fn roundtrip_encrypt_and_decrypt_pin() {
        let cipher = sample_cipher_v1();
        let lab_id = Uuid::new_v4();
        let cred_id = Uuid::new_v4();

        let env = cipher
            .encrypt_pin(lab_id, cred_id, "482917")
            .expect("encrypt ok");
        assert_eq!(env.encrypted_dek.len(), WRAPPED_DEK_LEN);
        assert_eq!(env.dek_nonce.len(), AES_GCM_NONCE_LEN);
        assert_eq!(env.pin_nonce.len(), AES_GCM_NONCE_LEN);
        assert_eq!(env.kek_id, "kek-2026-q1");
        assert_ne!(env.encrypted_pin, b"482917");

        let decrypted = cipher
            .decrypt_pin(lab_id, cred_id, &env)
            .expect("decrypt ok");
        assert_eq!(&*decrypted, "482917");
    }

    #[test]
    fn aad_tamper_fails_on_wrong_lab_cred_or_kek() {
        let cipher = sample_cipher_v2();
        let lab_a = Uuid::new_v4();
        let lab_b = Uuid::new_v4();
        let cred_1 = Uuid::new_v4();
        let cred_2 = Uuid::new_v4();

        let env = cipher
            .encrypt_pin(lab_a, cred_1, "739204")
            .expect("encrypt ok");

        // Transplanted to another lab -> MUST fail GCM auth!
        assert_eq!(
            cipher.decrypt_pin(lab_b, cred_1, &env),
            Err(VaultError::DecryptFailed)
        );
        // Transplanted to another credential ID -> MUST fail!
        assert_eq!(
            cipher.decrypt_pin(lab_a, cred_2, &env),
            Err(VaultError::DecryptFailed)
        );
        // Tampered kek_id -> MUST fail!
        let mut wrong_kek = env.clone();
        wrong_kek.kek_id = "kek-2026-q1".to_owned();
        assert_eq!(
            cipher.decrypt_pin(lab_a, cred_1, &wrong_kek),
            Err(VaultError::DecryptFailed)
        );
    }

    #[test]
    fn ciphertext_and_nonce_bitflip_fail_authentication() {
        let cipher = sample_cipher_v1();
        let lab_id = Uuid::new_v4();
        let cred_id = Uuid::new_v4();
        let env = cipher
            .encrypt_pin(lab_id, cred_id, "905182")
            .expect("encrypt ok");

        let mut bad_pin_ct = env.clone();
        bad_pin_ct.encrypted_pin[0] ^= 0x01;
        assert_eq!(
            cipher.decrypt_pin(lab_id, cred_id, &bad_pin_ct),
            Err(VaultError::DecryptFailed)
        );

        let mut bad_dek_ct = env.clone();
        bad_dek_ct.encrypted_dek[5] ^= 0x80;
        assert_eq!(
            cipher.decrypt_pin(lab_id, cred_id, &bad_dek_ct),
            Err(VaultError::DecryptFailed)
        );

        let mut bad_pin_nonce = env.clone();
        bad_pin_nonce.pin_nonce[3] ^= 0x04;
        assert_eq!(
            cipher.decrypt_pin(lab_id, cred_id, &bad_pin_nonce),
            Err(VaultError::DecryptFailed)
        );
    }

    #[test]
    fn key_ring_rotation_decrypts_legacy_and_rewraps_to_active() {
        let v1 = sample_cipher_v1();
        let v2 = sample_cipher_v2();
        let lab_id = Uuid::new_v4();
        let cred_id = Uuid::new_v4();

        let old_env = v1
            .encrypt_pin(lab_id, cred_id, "614930")
            .expect("v1 encrypt");
        assert_eq!(old_env.kek_id, "kek-2026-q1");

        // v2 transparently reads v1 ciphertext
        let plain = v2
            .decrypt_pin(lab_id, cred_id, &old_env)
            .expect("v2 reads v1");
        assert_eq!(&*plain, "614930");

        // Rewrap upgrades envelope to kek-2026-q2 with fresh nonces & DEK
        let new_env = v2
            .rewrap_envelope(lab_id, cred_id, &old_env)
            .expect("rewrap ok");
        assert_eq!(new_env.kek_id, "kek-2026-q2");
        assert_ne!(new_env.encrypted_dek, old_env.encrypted_dek);
        assert_ne!(new_env.encrypted_pin, old_env.encrypted_pin);
        assert_eq!(
            &*v2.decrypt_pin(lab_id, cred_id, &new_env)
                .expect("v2 decrypt"),
            "614930"
        );
    }

    #[test]
    fn generates_non_trivial_pins_and_unique_dedup_hmac() {
        for _ in 0..20 {
            let pin = generate_numeric_pin(6).expect("pin generated");
            assert_eq!(pin.len(), 6);
            assert!(pin.bytes().all(|b| b.is_ascii_digit()));
            assert!(!is_trivial_pin(&pin));
        }
        let lab_a = Uuid::new_v4();
        let lab_b = Uuid::new_v4();
        let h1 = compute_pin_dedup_hmac(b"test-dedup-secret", lab_a, "482917").unwrap();
        let h2 = compute_pin_dedup_hmac(b"test-dedup-secret", lab_b, "482917").unwrap();
        assert_ne!(h1, h2);
    }
}
