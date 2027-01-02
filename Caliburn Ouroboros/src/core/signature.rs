//! Updates are signed. The key for signing is not on GitHub, so somebody who gets into the project there still can't send out an update.
use super::Out;
use base64::Engine;
use sha2::{Digest, Sha256};
use windows::Win32::Security::Cryptography::*;

/// The public half of the key.
const KEY: [u8; 64] = [
    0x10, 0x19, 0x19, 0xe4, 0xe2, 0xe8, 0x30, 0x34, 0x6d, 0x51, 0xc4, 0xb6, 0xc5, 0x16, 0xb6, 0xb9,
    0x75, 0x9d, 0xbb, 0x9f, 0xe4, 0x45, 0xf2, 0xe5, 0xf2, 0x01, 0x23, 0x54, 0x70, 0x8a, 0x32, 0x15,
    0xb1, 0x8e, 0x59, 0x76, 0xec, 0x1c, 0xf5, 0x39, 0x76, 0x99, 0x57, 0x52, 0xcd, 0xb7, 0xd4, 0xe2,
    0x30, 0x70, 0x27, 0xdc, 0x68, 0x2a, 0x3a, 0x8b, 0xe9, 0x0d, 0xb5, 0xb6, 0xe5, 0x4c, 0xcc, 0xf6,
];

/// What is signed: the name and the version belong to it, so an old update can't be offered as a new one, and no file as another.
fn message(name: &str, version: &str, digest: &str) -> String { format!("{name} {version}\n{digest}") }
const APP: &str = "Caliburn Account Manager";

/// Whether the text of a .sig file fits this version and the checksum of its file.
pub fn valid(version: &str, digest: &str, signature: &str) -> Out<bool> { valid_for(APP, version, digest, signature) }
/// The same for an add-on.
pub fn valid_for(name: &str, version: &str, digest: &str, signature: &str) -> Out<bool> {
    let Ok(signature) = base64::engine::general_purpose::STANDARD.decode(signature.trim()) else { return Ok(false) };
    if signature.len() != 64 { return Ok(false) }
    let hash = Sha256::digest(message(name, version, digest).as_bytes());

    // The header of the key: its kind ("ECS1") and the length of each half.
    let blob = [b"ECS1".as_slice(), &32u32.to_le_bytes(), &key()].concat();
    unsafe {
        let mut key = BCRYPT_KEY_HANDLE::default();
        BCryptImportKeyPair(BCRYPT_ECDSA_P256_ALG_HANDLE, None, BCRYPT_ECCPUBLIC_BLOB, &mut key, &blob, 0).ok()?;
        let fits = BCryptVerifySignature(key, None, &hash, &signature, BCRYPT_FLAGS(0)).is_ok();
        let _ = BCryptDestroyKey(key);
        Ok(fits)
    }
}

#[cfg(not(test))]
fn key() -> [u8; 64] { KEY }
#[cfg(test)]
fn key() -> [u8; 64] { super::tools::lock(&TEST_KEY).unwrap_or(KEY) }

/// Checks sign with a key of their own.
#[cfg(test)]
pub static TEST_KEY: std::sync::Mutex<Option<[u8; 64]>> = std::sync::Mutex::new(None);

/// Signs with a new key and makes it the one to check with.
#[cfg(test)]
pub fn sign_for_test(version: &str, digest: &str) -> String { sign_as(APP, version, digest) }
#[cfg(test)]
pub fn sign_as(name: &str, version: &str, digest: &str) -> String {
    let hash = Sha256::digest(message(name, version, digest).as_bytes());
    unsafe {
        let mut key = BCRYPT_KEY_HANDLE::default();
        BCryptGenerateKeyPair(BCRYPT_ECDSA_P256_ALG_HANDLE, &mut key, 256, 0).ok().unwrap();
        BCryptFinalizeKeyPair(key, 0).ok().unwrap();
        let (mut public, mut signature, mut size) = ([0u8; 72], [0u8; 64], 0);
        BCryptExportKey(key, None, BCRYPT_ECCPUBLIC_BLOB, Some(&mut public), &mut size, 0).ok().unwrap();
        BCryptSignHash(key, None, &hash, Some(&mut signature), &mut size, BCRYPT_FLAGS(0)).ok().unwrap();
        *super::tools::lock(&TEST_KEY) = Some(public[8..].try_into().unwrap());
        base64::engine::general_purpose::STANDARD.encode(signature)
    }
}
