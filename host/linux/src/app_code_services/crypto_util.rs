//! Shared P-256 DER, ECIES-X9.63-SHA256-AES128-GCM, unlock-policy envelope, and atomic key-file
//! helpers for Linux and Windows secrets/TPM backends (LLP 1279 step 5d).

use exact_service_secrets::native::{SecretError, UnlockPolicy};
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_128_GCM};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

const TPM_KEY_FILE_MAGIC: &[u8; 8] = b"EXACTK01";
const SECRET_ENVELOPE_MAGIC: &[u8; 8] = b"EXACTS01";
static ATOMIC_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

pub fn ecdsa_rs_to_der(r: &[u8], s: &[u8]) -> Vec<u8> {
    let encode_int = |mut val: &[u8]| {
        while val.len() > 1 && val[0] == 0 {
            val = &val[1..];
        }
        let pad = val.first().is_some_and(|&b| b & 0x80 != 0);
        let mut out = Vec::with_capacity(2 + val.len() + usize::from(pad));
        out.extend_from_slice(&[0x02, (val.len() + usize::from(pad)) as u8]);
        if pad {
            out.push(0x00);
        }
        out.extend_from_slice(val);
        out
    };
    let (r_der, s_der) = (encode_int(r), encode_int(s));
    let mut out = Vec::with_capacity(2 + r_der.len() + s_der.len());
    out.extend_from_slice(&[0x30, (r_der.len() + s_der.len()) as u8]);
    out.extend_from_slice(&r_der);
    out.extend_from_slice(&s_der);
    out
}

pub fn parse_uncompressed_p256(key: &[u8]) -> Result<(&[u8], &[u8]), SecretError> {
    if key.len() != 65 || key[0] != 0x04 {
        return Err(SecretError::new(
            "E_INVALID",
            "expected 65-byte uncompressed P-256 public key",
        ));
    }
    Ok((&key[1..33], &key[33..65]))
}

pub fn ecies_decrypt_with_ecdh(
    ciphertext: &[u8],
    agree: impl FnOnce(&[u8]) -> Result<Vec<u8>, SecretError>,
) -> Result<Vec<u8>, SecretError> {
    if ciphertext.len() < 65 + 16 {
        return Err(SecretError::new("E_INVALID", "ECIES ciphertext too short"));
    }
    let (eph_bytes, ct_and_tag) = ciphertext.split_at(65);
    let _ = parse_uncompressed_p256(eph_bytes)?;
    let shared = agree(eph_bytes)?;
    let mut key_and_iv = [0u8; 32];
    let digest = Sha256::new()
        .chain_update(&shared)
        .chain_update(1u32.to_be_bytes())
        .chain_update(eph_bytes)
        .finalize();
    key_and_iv.copy_from_slice(&digest);
    let key = LessSafeKey::new(
        UnboundKey::new(&AES_128_GCM, &key_and_iv[..16])
            .map_err(|_| SecretError::new("E_CRYPTO", "AES-128-GCM key setup failed"))?,
    );
    let nonce = Nonce::try_assume_unique_for_key(&key_and_iv[16..28])
        .map_err(|_| SecretError::new("E_CRYPTO", "AES-128-GCM nonce setup failed"))?;
    let mut buf = ct_and_tag.to_vec();
    key.open_in_place(nonce, Aad::empty(), &mut buf)
        .map(|p| p.to_vec())
        .map_err(|_| SecretError::new("E_CRYPTO", "ECIES decryption failed"))
}

pub fn stricter_unlock_policy(stored: UnlockPolicy, requested: UnlockPolicy) -> UnlockPolicy {
    let rank = |p: UnlockPolicy| match p {
        UnlockPolicy::None => 0u8,
        UnlockPolicy::UserPresence => 1,
        UnlockPolicy::DevicePasscode => 2,
        UnlockPolicy::BiometryAny => 3,
        UnlockPolicy::BiometryCurrentSet => 4,
    };
    if rank(stored) >= rank(requested) {
        stored
    } else {
        requested
    }
}

pub fn encode_secret_envelope(unlock: UnlockPolicy, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(SECRET_ENVELOPE_MAGIC.len() + 1 + payload.len());
    out.extend_from_slice(SECRET_ENVELOPE_MAGIC);
    out.push(unlock as u8);
    out.extend_from_slice(payload);
    out
}

pub fn decode_secret_envelope(raw: &[u8]) -> Result<(UnlockPolicy, Vec<u8>), SecretError> {
    let Some(rest) = raw.strip_prefix(SECRET_ENVELOPE_MAGIC) else {
        return Ok((UnlockPolicy::None, raw.to_vec()));
    };
    let (&code, payload) = rest
        .split_first()
        .ok_or_else(|| SecretError::new("E_IO", "stored secret envelope is truncated"))?;
    let policy = UnlockPolicy::from_code(code)
        .ok_or_else(|| SecretError::new("E_IO", format!("unknown stored unlock policy {code}")))?;
    Ok((policy, payload.to_vec()))
}

pub fn encode_tpm_key_file(unlock: UnlockPolicy, priv_blob: &[u8], pub_blob: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(17 + priv_blob.len() + pub_blob.len());
    out.extend_from_slice(TPM_KEY_FILE_MAGIC);
    out.push(unlock as u8);
    out.extend_from_slice(&(priv_blob.len() as u32).to_le_bytes());
    out.extend_from_slice(priv_blob);
    out.extend_from_slice(&(pub_blob.len() as u32).to_le_bytes());
    out.extend_from_slice(pub_blob);
    out
}

pub fn decode_tpm_key_file(bytes: &[u8]) -> Result<(UnlockPolicy, Vec<u8>, Vec<u8>), SecretError> {
    fn serr(code: &'static str, msg: impl Into<String>) -> SecretError {
        SecretError::new(code, msg)
    }

    let rest = bytes
        .strip_prefix(TPM_KEY_FILE_MAGIC)
        .ok_or_else(|| serr("E_IO", "invalid TPM key file magic"))?;
    if rest.len() < 5 {
        return Err(serr("E_IO", "truncated TPM key file"));
    }
    let policy = UnlockPolicy::from_code(rest[0])
        .ok_or_else(|| serr("E_IO", format!("unknown TPM key policy {}", rest[0])))?;
    let priv_len = u32::from_le_bytes(rest[1..5].try_into().unwrap()) as usize;
    let after = &rest[5..];
    if after.len() < priv_len + 4 {
        return Err(serr("E_IO", "truncated TPM private key blob"));
    }
    let (priv_blob, pub_hdr) = after.split_at(priv_len);
    let pub_len = u32::from_le_bytes(pub_hdr[..4].try_into().unwrap()) as usize;
    if pub_hdr.len() - 4 != pub_len {
        return Err(serr("E_IO", "truncated TPM public key blob"));
    }
    Ok((policy, priv_blob.to_vec(), pub_hdr[4..].to_vec()))
}

pub fn hashed_file_path(dir: &Path, parts: &[&[u8]], ext: &str) -> PathBuf {
    let mut h = Sha256::new();
    for p in parts {
        h.update(p);
        h.update(b"\0");
    }
    let hex: String = h.finalize()[..16]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    dir.join(format!("{hex}.{ext}"))
}

pub fn remove_file_if_exists(path: &Path, label: &str) -> Result<(), SecretError> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(SecretError::new("E_IO", format!("{label}: {e}"))),
    }
}

/// Commits `data` to `path` via write + fsync + atomic rename (`MoveFileExW` on Windows).
pub fn write_file_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "no parent dir"))?;
    fs::create_dir_all(parent)?;
    let stem = path.file_name().and_then(|s| s.to_str()).unwrap_or("exact");
    let seq = ATOMIC_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = parent.join(format!(".{stem}.tmp.{}.{seq}", std::process::id()));
    let write_res = (|| -> std::io::Result<()> {
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        f.write_all(data)?;
        f.sync_all()
    })();
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    let res = replace_file_atomic(&tmp, path);
    if res.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    res
}

#[cfg(not(windows))]
fn replace_file_atomic(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::rename(src, dst)
}

#[cfg(windows)]
fn replace_file_atomic(src: &Path, dst: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MoveFileExW(existing: *const u16, new_name: *const u16, flags: u32) -> i32;
    }
    let src_w: Vec<u16> = src.as_os_str().encode_wide().chain([0]).collect();
    let dst_w: Vec<u16> = dst.as_os_str().encode_wide().chain([0]).collect();
    if unsafe { MoveFileExW(src_w.as_ptr(), dst_w.as_ptr(), 0x1 | 0x8) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn b13_b14_single_tpm_key_file_and_secret_envelope_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("key.tpm2key");
        write_file_atomic(
            &path,
            &encode_tpm_key_file(UnlockPolicy::UserPresence, b"p1", b"u1"),
        )
        .unwrap();
        assert_eq!(
            decode_tpm_key_file(&fs::read(&path).unwrap()).unwrap(),
            (UnlockPolicy::UserPresence, b"p1".to_vec(), b"u1".to_vec())
        );
        write_file_atomic(
            &path,
            &encode_tpm_key_file(UnlockPolicy::BiometryCurrentSet, b"p22", b"u2"),
        )
        .unwrap();
        assert_eq!(
            decode_tpm_key_file(&fs::read(&path).unwrap()).unwrap(),
            (
                UnlockPolicy::BiometryCurrentSet,
                b"p22".to_vec(),
                b"u2".to_vec()
            )
        );
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);

        let raw = b"EXACTS01raw";
        assert_eq!(
            decode_secret_envelope(&encode_secret_envelope(UnlockPolicy::UserPresence, raw))
                .unwrap(),
            (UnlockPolicy::UserPresence, raw.to_vec())
        );
        for (a, b, want) in [
            (
                UnlockPolicy::UserPresence,
                UnlockPolicy::None,
                UnlockPolicy::UserPresence,
            ),
            (
                UnlockPolicy::None,
                UnlockPolicy::BiometryAny,
                UnlockPolicy::BiometryAny,
            ),
            (
                UnlockPolicy::UserPresence,
                UnlockPolicy::BiometryCurrentSet,
                UnlockPolicy::BiometryCurrentSet,
            ),
        ] {
            assert_eq!(stricter_unlock_policy(a, b), want);
        }
    }
}
