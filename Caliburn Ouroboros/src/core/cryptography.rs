//! How AccountData.json is protected: by Windows for this user, or by a password.
//! Files of other managers can be read too. They are saved in the own format from then on.
use super::tools::random_bytes;
use super::{Fail, Out};
use argon2::{Algorithm, Argon2, Params, Version};
use crypto_secretbox::aead::{Aead, KeyInit};
use crypto_secretbox::{Key, Nonce, XSalsa20Poly1305};
use sha2::{Digest, Sha512};
use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData};

const HEADER: &[u8; 64] = b"Caliburn Account Manager | GiselleGewelle | AstolfoRiderOfBlack.";
const ENTROPY: &[u8] = b"CALIBURN ACCOUNT MANAGER | :) | GISELLE GEWELLE | ASTOLFO RIDER OF BLACK";
/// How the header of other managers starts. It is as long as the own one.
const OTHER_HEADER: &[u8] = b"Roblox Account Manager created by ";
/// What other managers give Windows. Only for reading.
fn other_entropy() -> Vec<u8> { [b"ROBLOX ACCOUNT MANAGER | :) | BROUGHT TO YOU BUY ".as_slice(), &[105, 99, 51, 119, 48, 108, 102]].concat() }
const SALT: usize = 16;
const NONCE: usize = 24;

pub fn has_password(data: &[u8]) -> bool { data.len() > HEADER.len() && (data.starts_with(HEADER) || data.starts_with(OTHER_HEADER)) }

pub fn hash(password: &str) -> Vec<u8> { Sha512::digest(password.as_bytes()).to_vec() }

/// What libsodium calls Argon2i with moderate strength: 6 rounds over 128 MB.
fn cipher(hash: &[u8], salt: &[u8]) -> Out<XSalsa20Poly1305> {
    let failed = |error: argon2::Error| Fail::Error(error.to_string());
    let mut key = Key::default();
    let strength = Params::new(128 * 1024, 6, 1, Some(key.len())).map_err(failed)?;
    Argon2::new(Algorithm::Argon2i, Version::V0x13, strength).hash_password_into(hash, salt, &mut key).map_err(failed)?;
    Ok(XSalsa20Poly1305::new(&key))
}

pub fn lock(text: &str, hash: &[u8]) -> Out<Vec<u8>> {
    Ok([HEADER.as_slice(), &seal(text.as_bytes(), hash)?].concat())
}

/// Locks any data, without a header.
pub fn seal(data: &[u8], hash: &[u8]) -> Out<Vec<u8>> {
    let (salt, nonce) = (random_bytes::<SALT>(), random_bytes::<NONCE>());
    let body = cipher(hash, &salt)?.encrypt(Nonce::from_slice(&nonce), data).map_err(|_| Fail::Error("The data could not be locked".into()))?;
    Ok([salt.as_slice(), &nonce, &body].concat())
}

/// Nothing when the password is wrong or the file is damaged.
pub fn unlock(data: &[u8], hash: &[u8]) -> Out<Option<String>> {
    let Some(data) = data.get(HEADER.len()..) else { return Ok(None) };
    Ok(unseal(data, hash)?.map(|text| String::from_utf8_lossy(&text).into_owned()))
}

pub fn unseal(data: &[u8], hash: &[u8]) -> Out<Option<Vec<u8>>> {
    let Some((salt, rest)) = data.split_at_checked(SALT) else { return Ok(None) };
    let Some((nonce, body)) = rest.split_at_checked(NONCE) else { return Ok(None) };
    Ok(cipher(hash, salt)?.decrypt(Nonce::from_slice(nonce), body).ok())
}

pub fn protect(text: &str) -> Out<Vec<u8>> { windows(text.as_bytes(), Some(ENTROPY), true) }

/// The way other managers do it.
#[cfg(test)]
pub fn protect_like_others(text: &str) -> Out<Vec<u8>> { windows(text.as_bytes(), Some(&other_entropy()), true) }

/// Text saved by Windows protection, or a plain file.
pub fn read(data: &[u8]) -> Out<String> {
    match windows(data, Some(ENTROPY), false).or_else(|_| windows(data, Some(&other_entropy()), false)) {
        Ok(text) => Ok(String::from_utf8_lossy(&text).into_owned()),
        Err(error) => {
            let text = String::from_utf8_lossy(data);
            let text = text.trim_start_matches(['\u{FEFF}', ' ', '\r', '\n', '\t']);
            if text.starts_with('[') { Ok(text.into()) } else { Err(error) }
        }
    }
}

/// Keeps a secret unreadable while it stays in memory.
pub fn hide(secret: &[u8]) -> Out<Vec<u8>> { windows(secret, None, true) }
pub fn show(secret: &[u8]) -> Out<Vec<u8>> { windows(secret, None, false) }

fn windows(data: &[u8], entropy: Option<&[u8]>, protect: bool) -> Out<Vec<u8>> {
    let blob = |bytes: &[u8]| CRYPT_INTEGER_BLOB { cbData: bytes.len() as u32, pbData: bytes.as_ptr().cast_mut() };
    let (from, entropy, mut to) = (blob(data), entropy.map(blob), CRYPT_INTEGER_BLOB::default());
    let entropy = entropy.as_ref().map(|entropy| entropy as *const _);

    unsafe {
        if protect { CryptProtectData(&from, None, entropy, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut to)? } else { CryptUnprotectData(&from, None, entropy, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut to)? }
        let result = if to.pbData.is_null() { vec![] } else { std::slice::from_raw_parts(to.pbData, to.cbData as usize).to_vec() };
        LocalFree(Some(HLOCAL(to.pbData as _)));
        Ok(result)
    }
}
