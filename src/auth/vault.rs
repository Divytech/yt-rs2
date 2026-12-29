use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering, compiler_fence};

use crate::platform;

const SERVICE: &str = "yt-rs";
#[cfg(not(test))]
pub(super) const SESSION_ENTRY: &str = "google-session";
#[cfg(test)]
pub(super) const SESSION_ENTRY: &str = "google-session-test";
// Bounded read/cleanup ceiling prevents unbounded chunk loops on corrupted keyring stores.
const MAX_VAULT_CHUNKS: usize = 32;

static VAULT_LOCK: Mutex<()> = Mutex::new(());
static CURRENT_AUTH_EPOCH: AtomicU64 = AtomicU64::new(0);

pub(super) fn bump_auth_epoch() -> u64 {
    CURRENT_AUTH_EPOCH.fetch_add(1, Ordering::AcqRel) + 1
}

pub(super) fn current_auth_epoch() -> u64 {
    CURRENT_AUTH_EPOCH.load(Ordering::Acquire)
}

pub(crate) fn scrub_bytes(bytes: &mut [u8]) {
    for b in bytes {
        // SAFETY: Valid mutable reference element; volatile write prevents dead-store elimination.
        unsafe { std::ptr::write_volatile(b, 0) };
    }
    compiler_fence(Ordering::SeqCst);
}

pub(super) fn chunk_secret(bytes: &[u8]) -> Vec<&[u8]> {
    let chunk_size = platform::keyring_chunk_size();
    let mut parts: Vec<&[u8]> = bytes.chunks(chunk_size).collect();
    if (chunk_size < usize::MAX && bytes.len().is_multiple_of(chunk_size)) || bytes.is_empty() {
        parts.push(&[]);
    }
    parts
}

fn keyring_entry(key: &str, part: usize) -> Result<keyring::Entry, String> {
    let user = if part == 0 {
        key.to_owned()
    } else {
        format!("{key} #{}", part + 1)
    };
    keyring::Entry::new(SERVICE, &user).map_err(|e| format!("keyring init: {e}"))
}

pub(super) fn vault_get(key: &str) -> Result<Option<Vec<u8>>, String> {
    let _guard = VAULT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let chunk_size = platform::keyring_chunk_size();
    let mut out = Vec::new();
    for part in 0..MAX_VAULT_CHUNKS {
        match keyring_entry(key, part)?.get_secret() {
            Ok(mut bytes) => {
                let full = bytes.len() == chunk_size;
                out.extend_from_slice(&bytes);
                scrub_bytes(&mut bytes);
                if !full {
                    break;
                }
            }
            Err(keyring::Error::NoEntry) if part == 0 => return Ok(None),
            Err(keyring::Error::NoEntry) => break,
            Err(e) => {
                scrub_bytes(&mut out);
                return Err(format!("keyring read: {e}"));
            }
        }
    }
    Ok(Some(out))
}

pub(super) fn save_for_epoch(epoch: u64, key: &str, secret: &mut [u8]) -> Result<(), String> {
    let _guard = VAULT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if CURRENT_AUTH_EPOCH.load(Ordering::Acquire) != epoch {
        return Ok(());
    }
    let parts = chunk_secret(secret);
    if parts.len() > MAX_VAULT_CHUNKS {
        return Err("session secret exceeds vault storage bound".to_owned());
    }
    for (i, part) in parts.iter().enumerate() {
        keyring_entry(key, i)?
            .set_secret(part)
            .map_err(|e| format!("keyring save: {e}"))?;
    }
    vault_delete_from(key, parts.len())
}

pub(super) fn remove_up_to_epoch(epoch: u64, key: &str) -> Result<(), String> {
    let _guard = VAULT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if CURRENT_AUTH_EPOCH.load(Ordering::Acquire) > epoch {
        return Ok(());
    }
    vault_delete_from(key, 0)
}

fn vault_delete_from(key: &str, first: usize) -> Result<(), String> {
    let mut consecutive_missing = 0usize;
    for part in first..MAX_VAULT_CHUNKS {
        match keyring_entry(key, part)?.delete_credential() {
            Ok(()) => consecutive_missing = 0,
            Err(keyring::Error::NoEntry) => {
                consecutive_missing += 1;
                if consecutive_missing >= 2 {
                    break;
                }
            }
            Err(e) => return Err(format!("keyring delete: {e}")),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrub_bytes_zeroes_plaintext_secret_buffer() {
        let mut buf = b"SAPISID=sensitive_cookie_value".to_vec();
        scrub_bytes(&mut buf);
        assert!(buf.iter().all(|&b| b == 0));
    }

    #[test]
    fn stale_epoch_is_rejected_before_writing_vault() {
        let ep1 = bump_auth_epoch();
        let ep2 = bump_auth_epoch();
        assert!(ep2 > ep1);
        let mut secret = b"{\"cookie\":\"SAPISID=stale\"}".to_vec();
        // Because `ep1 != current_auth_epoch()`, `save_for_epoch` must short-circuit without error
        // and without touching OS Credential Manager.
        save_for_epoch(ep1, "yt-rs-test-unused", &mut secret).unwrap();
        // Rapid Sign-Out -> Sign-In: stale sign-out cleanup for `ep1` also refuses to delete `ep2`.
        remove_up_to_epoch(ep1, "yt-rs-test-unused").unwrap();
    }
}
