//! SHA-256 through the Windows BCrypt API.

use std::fs;
use std::io::Read;
use std::path::Path;
use std::ptr;
use windows_sys::Win32::Security::Cryptography::{
    BCryptCloseAlgorithmProvider, BCryptCreateHash, BCryptDestroyHash, BCryptFinishHash,
    BCryptHashData, BCryptOpenAlgorithmProvider, BCRYPT_ALG_HANDLE, BCRYPT_HASH_HANDLE,
};

/// Lowercase hex SHA-256 of `data`.
pub fn sha256_hex(data: &[u8]) -> Result<String, String> {
    sha256_stream(data)
}

/// Lowercase hex SHA-256 of a file, read in small pieces.
pub fn sha256_file(path: &Path) -> Result<String, String> {
    sha256_stream(fs::File::open(path).map_err(|e| format!("Could not open file: {e}"))?)
}

fn sha256_stream(mut source: impl Read) -> Result<String, String> {
    let alg_name = super::wide("SHA256");
    let mut alg: BCRYPT_ALG_HANDLE = ptr::null_mut();
    if unsafe { BCryptOpenAlgorithmProvider(&mut alg, alg_name.as_ptr(), ptr::null(), 0) } != 0 {
        return Err("Could not open SHA-256 provider".to_string());
    }
    let mut hash: BCRYPT_HASH_HANDLE = ptr::null_mut();
    let mut digest = [0u8; 32];
    let created =
        unsafe { BCryptCreateHash(alg, &mut hash, ptr::null_mut(), 0, ptr::null(), 0, 0) } == 0;
    let result = if created {
        let mut feed = || -> Result<(), String> {
            let mut buf = vec![0u8; 64 * 1024];
            loop {
                let n = source.read(&mut buf).map_err(|e| format!("Read error during SHA-256: {e}"))?;
                if n == 0 {
                    break;
                }
                if unsafe { BCryptHashData(hash, buf.as_ptr(), n as u32, 0) } != 0 {
                    return Err("SHA-256 update failed".to_string());
                }
            }
            if unsafe { BCryptFinishHash(hash, digest.as_mut_ptr(), digest.len() as u32, 0) } != 0 {
                return Err("SHA-256 calculation failed".to_string());
            }
            Ok(())
        };
        let fed = feed();
        unsafe { BCryptDestroyHash(hash) };
        fed
    } else {
        Err("Could not create SHA-256 hash".to_string())
    };
    unsafe { BCryptCloseAlgorithmProvider(alg, 0) };
    result?;
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}

/// Accepts a 64-digit hex checksum, with or without a `sha256:` prefix, and lowercases it.
pub(crate) fn normalize_sha256(raw: &str) -> Option<String> {
    let hex = raw.trim().strip_prefix("sha256:").unwrap_or(raw.trim());
    if hex.len() == 64 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        Some(hex.to_ascii_lowercase())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bcrypt_sha256_matches_standard_vector() {
        let h = sha256_hex(b"abc").expect("BCrypt SHA-256 should succeed");
        assert_eq!(
            h,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
