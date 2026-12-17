use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use reqwest::Client;
use serde::{Deserialize, Serialize};

use crate::error::AppError;
use crate::platform;
use crate::platform::version::SemVer;

pub const MAX_MANIFEST_BYTES: usize = 256 * 1024;
pub const MAX_ARTIFACT_BYTES: u64 = 128 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateChannel {
    #[default]
    Stable,
    Prerelease,
}

impl UpdateChannel {
    pub const ALL: [Self; 2] = [Self::Stable, Self::Prerelease];

    pub fn label(self) -> &'static str {
        match self {
            Self::Stable => "Stable",
            Self::Prerelease => "Prerelease (Alpha/Beta/RC)",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateConfig {
    pub channel: UpdateChannel,
    pub auto_check: bool,
    pub manifest_url: Option<String>,
    pub trusted_pubkey_hex: Option<String>,
}

impl UpdateConfig {
    pub fn sanitized(mut self) -> Self {
        self.manifest_url = self.manifest_url.map(|s| s.trim().to_owned()).filter(|s| {
            !s.is_empty()
                && s.len() <= 512
                && !s.chars().any(char::is_control)
                && (s.starts_with("https://") || (cfg!(test) && s.starts_with("http://")))
        });
        self.trusted_pubkey_hex = self
            .trusted_pubkey_hex
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| decode_fixed_hex::<64>(s).is_some());
        self
    }

    pub fn is_configured(&self) -> bool {
        self.manifest_url.is_some() && self.trusted_pubkey_hex.is_some()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateManifest {
    pub version: String,
    pub channel: String,
    pub platform: String,
    pub arch: String,
    pub artifact_name: String,
    pub artifact_url: String,
    pub artifact_sha256: String,
    pub artifact_size: u64,
    #[serde(default)]
    pub release_notes: String,
    pub signature_hex: String,
}

impl UpdateManifest {
    /// Deterministic canonical payload signed by the offline release signing key.
    pub fn canonical_payload(&self) -> String {
        format!(
            "yt-rs-manifest-v1\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n",
            self.version.trim(),
            self.channel.trim().to_ascii_lowercase(),
            self.platform.trim().to_ascii_lowercase(),
            self.arch.trim().to_ascii_lowercase(),
            self.artifact_name.trim(),
            self.artifact_url.trim(),
            self.artifact_sha256.trim().to_ascii_lowercase(),
            self.artifact_size
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(not(test), allow(dead_code))]
pub enum UpdateCheckResult {
    NotConfigured(String),
    UpToDate {
        current: String,
        latest: String,
    },
    Available {
        version: String,
        channel: String,
        artifact_name: String,
        artifact_url: String,
        artifact_sha256: String,
        artifact_size: u64,
        release_notes: String,
    },
}

/// Validates a staged artifact filename strictly against path traversal and unsafe extensions.
pub fn is_safe_artifact_name(name: &str) -> bool {
    if name.is_empty()
        || name.len() > 128
        || name.contains('/')
        || name.contains('\\')
        || name.contains("..")
        || name.contains(':')
        || name.chars().any(char::is_control)
    {
        return false;
    }
    let lower = name.to_ascii_lowercase();
    (lower.ends_with(".zip") || lower.ends_with(".exe"))
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

/// Validates manifest authenticity (ECDSA P-256 signature), target compatibility, HTTPS URLs,
/// artifact constraints, and rollback/downgrade protection.
pub fn validate_manifest(
    manifest: &UpdateManifest,
    current_version: &str,
    channel: UpdateChannel,
    trusted_pubkey_hex: &str,
) -> Result<UpdateCheckResult, AppError> {
    let pubkey = decode_fixed_hex::<64>(trusted_pubkey_hex)
        .ok_or_else(|| AppError::Parse("invalid trusted update signing public key".into()))?;
    let sig = decode_fixed_hex::<64>(&manifest.signature_hex)
        .ok_or_else(|| AppError::Parse("invalid update manifest signature format".into()))?;

    let payload = manifest.canonical_payload();
    verify_ecdsa_p256_sha256(&pubkey, payload.as_bytes(), &sig).map_err(AppError::Auth)?;

    let current = SemVer::parse(current_version)
        .ok_or_else(|| AppError::Parse("invalid local application version".into()))?;
    let target = SemVer::parse(&manifest.version)
        .ok_or_else(|| AppError::Parse("invalid release manifest version".into()))?;

    if channel == UpdateChannel::Stable && target.is_prerelease() {
        return Ok(UpdateCheckResult::UpToDate {
            current: current.to_string(),
            latest: current.to_string(),
        });
    }

    if !manifest.platform.eq_ignore_ascii_case(std::env::consts::OS)
        || !manifest.arch.eq_ignore_ascii_case(std::env::consts::ARCH)
    {
        return Err(AppError::Unavailable(format!(
            "update manifest target {}/{} does not match {}/{}",
            manifest.platform,
            manifest.arch,
            std::env::consts::OS,
            std::env::consts::ARCH
        )));
    }

    if !is_safe_artifact_name(&manifest.artifact_name) {
        return Err(AppError::Parse("unsafe update artifact filename".into()));
    }

    let url_ok = manifest.artifact_url.starts_with("https://")
        || (cfg!(test) && manifest.artifact_url.starts_with("http://"));
    if !url_ok || manifest.artifact_url.chars().any(char::is_control) {
        return Err(AppError::Auth("update artifact URL must use HTTPS".into()));
    }

    if manifest.artifact_size == 0 || manifest.artifact_size > MAX_ARTIFACT_BYTES {
        return Err(AppError::Parse(
            "update artifact size is out of allowed bounds".into(),
        ));
    }

    if decode_fixed_hex::<32>(&manifest.artifact_sha256).is_none() {
        return Err(AppError::Parse(
            "update manifest has invalid SHA-256 digest".into(),
        ));
    }

    // Rollback/downgrade protection: never offer equal or older versions.
    if target <= current {
        return Ok(UpdateCheckResult::UpToDate {
            current: current.to_string(),
            latest: target.to_string(),
        });
    }

    Ok(UpdateCheckResult::Available {
        version: target.to_string(),
        channel: manifest.channel.clone(),
        artifact_name: manifest.artifact_name.clone(),
        artifact_url: manifest.artifact_url.clone(),
        artifact_sha256: manifest.artifact_sha256.to_ascii_lowercase(),
        artifact_size: manifest.artifact_size,
        release_notes: crate::error::sanitize_log_text(&manifest.release_notes, 1024),
    })
}

/// Fetches and cryptographically verifies an update manifest from the configured endpoint.
pub async fn check_for_updates(
    http: &Client,
    cfg: &UpdateConfig,
    current_version: &str,
) -> Result<UpdateCheckResult, AppError> {
    let clean = cfg.clone().sanitized();
    let (Some(url), Some(pubkey)) = (&clean.manifest_url, &clean.trusted_pubkey_hex) else {
        return Ok(UpdateCheckResult::NotConfigured(
            "No signed release endpoint is configured for this build.".into(),
        ));
    };

    let mut resp = http
        .get(url)
        .timeout(std::time::Duration::from_secs(15))
        .send()
        .await
        .map_err(|e| AppError::from_reqwest("update manifest", e))?;
    if !resp.status().is_success() {
        return Err(AppError::Network(format!(
            "update manifest HTTP {}",
            resp.status().as_u16()
        )));
    }
    if let Some(len) = resp.content_length()
        && len > MAX_MANIFEST_BYTES as u64
    {
        return Err(AppError::Parse("update manifest exceeds size limit".into()));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| AppError::from_reqwest("update manifest body", e))?
    {
        if bytes.len().saturating_add(chunk.len()) > MAX_MANIFEST_BYTES {
            return Err(AppError::Parse("update manifest exceeds size limit".into()));
        }
        bytes.extend_from_slice(&chunk);
    }

    let manifest: UpdateManifest = serde_json::from_slice(&bytes)
        .map_err(|e| AppError::Parse(format!("update manifest JSON: {e}")))?;
    validate_manifest(&manifest, current_version, clean.channel, pubkey)
}

/// Downloads an update artifact into a private staging directory with cancellation, progress
/// reporting, bounded size enforcement, and strict SHA-256 verification before atomic rename.
/// Never executes the downloaded artifact automatically.
#[allow(clippy::too_many_arguments)]
#[cfg_attr(not(all(windows, test)), allow(dead_code))]
pub async fn stage_verified_artifact(
    http: &Client,
    url: &str,
    expected_sha256_hex: &str,
    expected_size: u64,
    staging_dir: &Path,
    artifact_name: &str,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(u64, u64),
) -> Result<PathBuf, AppError> {
    if !is_safe_artifact_name(artifact_name) {
        return Err(AppError::Parse("unsafe staged artifact name".into()));
    }
    let url_ok = url.starts_with("https://") || (cfg!(test) && url.starts_with("http://"));
    if !url_ok {
        return Err(AppError::Auth(
            "refusing to download update over non-HTTPS".into(),
        ));
    }
    if expected_size == 0 || expected_size > MAX_ARTIFACT_BYTES {
        return Err(AppError::Parse("artifact size exceeds safety bound".into()));
    }
    let expected_hash = decode_fixed_hex::<32>(expected_sha256_hex)
        .ok_or_else(|| AppError::Parse("invalid expected SHA-256 digest".into()))?;

    platform::create_private_dir(staging_dir)
        .map_err(|e| AppError::Storage(format!("create update staging dir: {e}")))?;
    let part_path = staging_dir.join(format!(".{artifact_name}.part-{}", std::process::id()));
    let final_path = staging_dir.join(artifact_name);

    let mut resp = http
        .get(url)
        .timeout(std::time::Duration::from_secs(120))
        .send()
        .await
        .map_err(|e| AppError::from_reqwest("update download", e))?;
    if !resp.status().is_success() {
        return Err(AppError::Network(format!(
            "update download HTTP {}",
            resp.status().as_u16()
        )));
    }
    if let Some(len) = resp.content_length()
        && (len > MAX_ARTIFACT_BYTES || len != expected_size)
    {
        return Err(AppError::Parse(
            "update download size mismatch against signed manifest".into(),
        ));
    }

    let mut file: File = platform::create_private_file_excl(&part_path)
        .map_err(|e| AppError::Storage(format!("create staging temp file: {e}")))?;
    let mut hasher = Sha256::new();
    let mut received: u64 = 0;

    let dl_res: Result<(), AppError> = async {
        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| AppError::from_reqwest("update download stream", e))?
        {
            if cancel.load(Ordering::Acquire) {
                return Err(AppError::Cancelled);
            }
            received = received.saturating_add(chunk.len() as u64);
            if received > expected_size || received > MAX_ARTIFACT_BYTES {
                return Err(AppError::Parse(
                    "update download exceeded declared manifest size".into(),
                ));
            }
            hasher.update(&chunk);
            file.write_all(&chunk)
                .map_err(|e| AppError::Storage(format!("write staged artifact: {e}")))?;
            on_progress(received, expected_size);
        }
        if received != expected_size {
            return Err(AppError::Network(
                "update download truncated before expected size".into(),
            ));
        }
        file.sync_all()
            .map_err(|e| AppError::Storage(format!("sync staged artifact: {e}")))?;
        Ok(())
    }
    .await;

    drop(file);
    if let Err(e) = dl_res {
        let _ = fs::remove_file(&part_path);
        return Err(e);
    }

    let actual_hash = hasher.finalize();
    if !constant_time_eq(&actual_hash, &expected_hash) {
        let _ = fs::remove_file(&part_path);
        return Err(AppError::Auth(
            "update artifact SHA-256 verification failed".into(),
        ));
    }

    if final_path.exists() {
        let _ = fs::remove_file(&final_path);
    }
    fs::rename(&part_path, &final_path).map_err(|e| {
        let _ = fs::remove_file(&part_path);
        AppError::Storage(format!("finalize staged artifact: {e}"))
    })?;
    Ok(final_path)
}

#[cfg_attr(not(all(windows, test)), allow(dead_code))]
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn decode_fixed_hex<const N: usize>(hex: &str) -> Option<[u8; N]> {
    let s = hex.trim();
    if s.len() != N * 2 {
        return None;
    }
    let bytes = s.as_bytes();
    let mut out = [0u8; N];
    for (i, slot) in out.iter_mut().enumerate() {
        let hi = hex_nibble(bytes[i * 2])?;
        let lo = hex_nibble(bytes[i * 2 + 1])?;
        *slot = (hi << 4) | lo;
    }
    Some(out)
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg_attr(not(test), allow(dead_code))]
pub fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

/// Pure-Rust FIPS 180-4 SHA-256 implementation (zero external dependencies).
pub struct Sha256 {
    state: [u32; 8],
    buf: [u8; 64],
    buf_len: usize,
    total_bytes: u64,
}

impl Default for Sha256 {
    fn default() -> Self {
        Self::new()
    }
}

impl Sha256 {
    const INIT: [u32; 8] = [
        0x6a09_e667,
        0xbb67_ae85,
        0x3c6e_f372,
        0xa54f_f53a,
        0x510e_527f,
        0x9b05_688c,
        0x1f83_d9ab,
        0x5be0_cd19,
    ];

    #[rustfmt::skip]
    const K: [u32; 64] = [
        0x428a_2f98, 0x7137_4491, 0xb5c0_fbcf, 0xe9b5_dba5, 0x3956_c25b, 0x59f1_11f1, 0x923f_82a4,
        0xab1c_5ed5, 0xd807_aa98, 0x1283_5b01, 0x2431_85be, 0x550c_7dc3, 0x72be_5d74, 0x80de_b1fe,
        0x9bdc_06a7, 0xc19b_f174, 0xe49b_69c1, 0xefbe_4786, 0x0fc1_9dc6, 0x240c_a1cc, 0x2de9_2c6f,
        0x4a74_84aa, 0x5cb0_a9dc, 0x76f9_88da, 0x983e_5152, 0xa831_c66d, 0xb003_27c8, 0xbf59_7fc7,
        0xc6e0_0bf3, 0xd5a7_9147, 0x06ca_6351, 0x1429_2967, 0x27b7_0a85, 0x2e1b_2138, 0x4d2c_6dfc,
        0x5338_0d13, 0x650a_7354, 0x766a_0abb, 0x81c2_c92e, 0x9272_2c85, 0xa2bf_e8a1, 0xa81a_664b,
        0xc24b_8b70, 0xc76c_51a3, 0xd192_e819, 0xd699_0624, 0xf40e_3585, 0x106a_a070, 0x19a4_c116,
        0x1e37_6c08, 0x2748_774c, 0x34b0_bcb5, 0x391c_0cb3, 0x4ed8_aa4a, 0x5b9c_ca4f, 0x682e_6ff3,
        0x748f_82ee, 0x78a5_636f, 0x84c8_7814, 0x8cc7_0208, 0x90be_fffa, 0xa450_6ceb, 0xbef9_a3f7,
        0xc671_78f2,
    ];

    pub fn new() -> Self {
        Self {
            state: Self::INIT,
            buf: [0u8; 64],
            buf_len: 0,
            total_bytes: 0,
        }
    }

    pub fn update(&mut self, mut data: &[u8]) {
        self.total_bytes = self.total_bytes.saturating_add(data.len() as u64);
        if self.buf_len > 0 {
            let need = 64 - self.buf_len;
            let take = need.min(data.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 64 {
                let block = self.buf;
                self.compress(&block);
                self.buf_len = 0;
            }
        }
        while data.len() >= 64 {
            let mut block = [0u8; 64];
            block.copy_from_slice(&data[..64]);
            self.compress(&block);
            data = &data[64..];
        }
        if !data.is_empty() {
            self.buf[..data.len()].copy_from_slice(data);
            self.buf_len = data.len();
        }
    }

    pub fn finalize(mut self) -> [u8; 32] {
        let bit_len = self.total_bytes.wrapping_mul(8);
        self.buf[self.buf_len] = 0x80;
        self.buf_len += 1;
        if self.buf_len > 56 {
            self.buf[self.buf_len..64].fill(0);
            let block = self.buf;
            self.compress(&block);
            self.buf_len = 0;
        }
        self.buf[self.buf_len..56].fill(0);
        self.buf[56..64].copy_from_slice(&bit_len.to_be_bytes());
        let block = self.buf;
        self.compress(&block);

        let mut out = [0u8; 32];
        for (i, word) in self.state.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
        }
        out
    }

    fn compress(&mut self, block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for (slot, chunk) in w[..16].iter_mut().zip(block.as_chunks::<4>().0) {
            *slot = u32::from_be_bytes(*chunk);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.state;
        for (&k, &wi) in Self::K.iter().zip(w.iter()) {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(k)
                .wrapping_add(wi);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
        self.state[4] = self.state[4].wrapping_add(e);
        self.state[5] = self.state[5].wrapping_add(f);
        self.state[6] = self.state[6].wrapping_add(g);
        self.state[7] = self.state[7].wrapping_add(h);
    }
}

pub fn sha256_bytes(data: &[u8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(data);
    h.finalize()
}

#[cfg_attr(not(test), allow(dead_code))]
pub fn sha256_hex(data: &[u8]) -> String {
    encode_hex(&sha256_bytes(data))
}

/// Verifies an ECDSA P-256 signature (64-byte raw `R || S`) over `SHA-256(msg)` using the
/// 64-byte uncompressed public key `(X || Y)`.
/// Uses Windows CNG (`System32\bcrypt.dll`) on Windows; fails closed on platforms without CNG.
pub fn verify_ecdsa_p256_sha256(
    pubkey_xy: &[u8; 64],
    msg: &[u8],
    sig_rs: &[u8; 64],
) -> Result<(), String> {
    let hash = sha256_bytes(msg);
    #[cfg(windows)]
    {
        win_cng::verify_p256_hash(pubkey_xy, &hash, sig_rs)
    }
    #[cfg(not(windows))]
    {
        let _ = (pubkey_xy, hash, sig_rs);
        Err("Cryptographic manifest verification requires Windows CNG on this build.".into())
    }
}

#[cfg(windows)]
mod win_cng {
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};

    use crate::platform::{load_system32_library, to_wide};

    type Handle = *mut c_void;
    type NtStatus = i32;

    const BCRYPT_ECDSA_PUBLIC_P256_MAGIC: u32 = 0x3153_4345; // "ECS1"

    type OpenAlgFn =
        unsafe extern "system" fn(*mut Handle, *const u16, *const u16, u32) -> NtStatus;
    type CloseAlgFn = unsafe extern "system" fn(Handle, u32) -> NtStatus;
    type ImportKeyPairFn = unsafe extern "system" fn(
        Handle,
        Handle,
        *const u16,
        *mut Handle,
        *const u8,
        u32,
        u32,
    ) -> NtStatus;
    type DestroyKeyFn = unsafe extern "system" fn(Handle) -> NtStatus;
    type VerifySigFn = unsafe extern "system" fn(
        Handle,
        *const c_void,
        *const u8,
        u32,
        *const u8,
        u32,
        u32,
    ) -> NtStatus;

    struct AlgGuard {
        h: Handle,
        close: CloseAlgFn,
    }
    impl Drop for AlgGuard {
        fn drop(&mut self) {
            if !self.h.is_null() {
                // SAFETY: Valid CNG algorithm provider handle opened by `BCryptOpenAlgorithmProvider`.
                unsafe { (self.close)(self.h, 0) };
            }
        }
    }

    struct KeyGuard {
        h: Handle,
        destroy: DestroyKeyFn,
    }
    impl Drop for KeyGuard {
        fn drop(&mut self) {
            if !self.h.is_null() {
                // SAFETY: Valid CNG key handle created/imported on active provider.
                unsafe { (self.destroy)(self.h) };
            }
        }
    }

    pub fn verify_p256_hash(
        pubkey_xy: &[u8; 64],
        hash: &[u8; 32],
        sig_rs: &[u8; 64],
    ) -> Result<(), String> {
        let lib = load_system32_library("bcrypt.dll")?;
        // SAFETY: Standard Windows CNG functions exported by `System32\bcrypt.dll`.
        let (open_alg, close_alg, import_key, destroy_key, verify_sig) = unsafe {
            let f1 = *lib
                .get::<OpenAlgFn>(b"BCryptOpenAlgorithmProvider\0")
                .map_err(|e| format!("bcrypt OpenAlg: {e}"))?;
            let f2 = *lib
                .get::<CloseAlgFn>(b"BCryptCloseAlgorithmProvider\0")
                .map_err(|e| format!("bcrypt CloseAlg: {e}"))?;
            let f3 = *lib
                .get::<ImportKeyPairFn>(b"BCryptImportKeyPair\0")
                .map_err(|e| format!("bcrypt ImportKeyPair: {e}"))?;
            let f4 = *lib
                .get::<DestroyKeyFn>(b"BCryptDestroyKey\0")
                .map_err(|e| format!("bcrypt DestroyKey: {e}"))?;
            let f5 = *lib
                .get::<VerifySigFn>(b"BCryptVerifySignature\0")
                .map_err(|e| format!("bcrypt VerifySignature: {e}"))?;
            (f1, f2, f3, f4, f5)
        };

        let alg_id = to_wide("ECDSA_P256");
        let mut alg_h: Handle = null_mut();
        // SAFETY: Valid UTF-16 algorithm ID and output handle pointer.
        let st = unsafe { open_alg(&raw mut alg_h, alg_id.as_ptr(), null(), 0) };
        if st < 0 || alg_h.is_null() {
            return Err(format!(
                "CNG ECDSA_P256 unavailable (status 0x{:08x})",
                st as u32
            ));
        }
        let _alg = AlgGuard {
            h: alg_h,
            close: close_alg,
        };

        let mut blob = [0u8; 8 + 64];
        blob[0..4].copy_from_slice(&BCRYPT_ECDSA_PUBLIC_P256_MAGIC.to_le_bytes());
        blob[4..8].copy_from_slice(&32u32.to_le_bytes());
        blob[8..72].copy_from_slice(pubkey_xy);

        let blob_type = to_wide("ECCPUBLICBLOB");
        let mut key_h: Handle = null_mut();
        // SAFETY: `blob` is a valid 72-byte `BCRYPT_ECCKEY_BLOB` for ECDSA_P256.
        let st = unsafe {
            import_key(
                alg_h,
                null_mut(),
                blob_type.as_ptr(),
                &raw mut key_h,
                blob.as_ptr(),
                blob.len() as u32,
                0,
            )
        };
        if st < 0 || key_h.is_null() {
            return Err(format!(
                "invalid update signing public key (status 0x{:08x})",
                st as u32
            ));
        }
        let _key = KeyGuard {
            h: key_h,
            destroy: destroy_key,
        };

        // SAFETY: Valid imported ECDSA P-256 public key, 32-byte SHA-256 hash, 64-byte signature.
        let st = unsafe {
            verify_sig(
                key_h,
                null(),
                hash.as_ptr(),
                hash.len() as u32,
                sig_rs.as_ptr(),
                sig_rs.len() as u32,
                0,
            )
        };
        if st == 0 {
            Ok(())
        } else {
            Err("update manifest cryptographic signature verification failed".into())
        }
    }

    #[cfg(test)]
    pub fn test_generate_and_sign(msg: &[u8]) -> ([u8; 64], [u8; 64]) {
        type GenKeyFn = unsafe extern "system" fn(Handle, *mut Handle, u32, u32) -> NtStatus;
        type FinKeyFn = unsafe extern "system" fn(Handle, u32) -> NtStatus;
        type ExportKeyFn = unsafe extern "system" fn(
            Handle,
            Handle,
            *const u16,
            *mut u8,
            u32,
            *mut u32,
            u32,
        ) -> NtStatus;
        type SignHashFn = unsafe extern "system" fn(
            Handle,
            *const c_void,
            *const u8,
            u32,
            *mut u8,
            u32,
            *mut u32,
            u32,
        ) -> NtStatus;

        let lib = load_system32_library("bcrypt.dll").expect("bcrypt.dll");
        let (open_alg, close_alg, gen_key, fin_key, export_key, sign_hash, destroy_key) = unsafe {
            (
                *lib.get::<OpenAlgFn>(b"BCryptOpenAlgorithmProvider\0")
                    .unwrap(),
                *lib.get::<CloseAlgFn>(b"BCryptCloseAlgorithmProvider\0")
                    .unwrap(),
                *lib.get::<GenKeyFn>(b"BCryptGenerateKeyPair\0").unwrap(),
                *lib.get::<FinKeyFn>(b"BCryptFinalizeKeyPair\0").unwrap(),
                *lib.get::<ExportKeyFn>(b"BCryptExportKey\0").unwrap(),
                *lib.get::<SignHashFn>(b"BCryptSignHash\0").unwrap(),
                *lib.get::<DestroyKeyFn>(b"BCryptDestroyKey\0").unwrap(),
            )
        };

        let alg_id = to_wide("ECDSA_P256");
        let mut alg_h: Handle = null_mut();
        assert_eq!(
            unsafe { open_alg(&raw mut alg_h, alg_id.as_ptr(), null(), 0) },
            0
        );
        let _alg = AlgGuard {
            h: alg_h,
            close: close_alg,
        };

        let mut key_h: Handle = null_mut();
        assert_eq!(unsafe { gen_key(alg_h, &raw mut key_h, 256, 0) }, 0);
        let _key = KeyGuard {
            h: key_h,
            destroy: destroy_key,
        };
        assert_eq!(unsafe { fin_key(key_h, 0) }, 0);

        let blob_type = to_wide("ECCPUBLICBLOB");
        let mut blob = [0u8; 72];
        let mut blob_len = 0u32;
        assert_eq!(
            unsafe {
                export_key(
                    key_h,
                    null_mut(),
                    blob_type.as_ptr(),
                    blob.as_mut_ptr(),
                    blob.len() as u32,
                    &raw mut blob_len,
                    0,
                )
            },
            0
        );
        assert_eq!(blob_len, 72);
        let mut pubkey = [0u8; 64];
        pubkey.copy_from_slice(&blob[8..72]);

        let hash = super::sha256_bytes(msg);
        let mut sig = [0u8; 64];
        let mut sig_len = 0u32;
        assert_eq!(
            unsafe {
                sign_hash(
                    key_h,
                    null(),
                    hash.as_ptr(),
                    hash.len() as u32,
                    sig.as_mut_ptr(),
                    sig.len() as u32,
                    &raw mut sig_len,
                    0,
                )
            },
            0
        );
        assert_eq!(sig_len, 64);
        (pubkey, sig)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_matches_nist_fips_180_4_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn rejects_unsafe_artifact_names_and_unconfigured_updater() {
        assert!(is_safe_artifact_name("yt-rs-0.2.0-windows-x64.zip"));
        assert!(is_safe_artifact_name("yt-rs-setup-0.2.0.exe"));
        assert!(!is_safe_artifact_name("../evil.zip"));
        assert!(!is_safe_artifact_name("sub/file.zip"));
        assert!(!is_safe_artifact_name("C:\\evil.exe"));
        assert!(!is_safe_artifact_name("payload.ps1"));

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let http = crate::api::build_http_client();
        let res = rt
            .block_on(check_for_updates(&http, &UpdateConfig::default(), "0.1.0"))
            .unwrap();
        assert!(matches!(res, UpdateCheckResult::NotConfigured(_)));
    }

    #[cfg(windows)]
    #[test]
    fn verifies_signed_manifest_stages_artifact_and_rejects_tampering_or_downgrade() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();

        let artifact_bytes = b"PK\x03\x04simulated-yt-rs-portable-archive-payload".to_vec();
        let artifact_sha = sha256_hex(&artifact_bytes);

        let (addr, server_handle) = rt.block_on(async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let payload = artifact_bytes.clone();
            let h = tokio::spawn(async move {
                for _ in 0..3 {
                    if let Ok((mut sock, _)) = listener.accept().await {
                        let mut req = [0u8; 1024];
                        let _ = sock.read(&mut req).await;
                        let head = format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            payload.len()
                        );
                        let _ = sock.write_all(head.as_bytes()).await;
                        let _ = sock.write_all(&payload).await;
                    }
                }
            });
            (addr, h)
        });

        let mut manifest = UpdateManifest {
            version: "0.2.0".into(),
            channel: "stable".into(),
            platform: std::env::consts::OS.into(),
            arch: std::env::consts::ARCH.into(),
            artifact_name: "yt-rs-0.2.0-windows-x64.zip".into(),
            artifact_url: format!("http://{addr}/yt-rs-0.2.0-windows-x64.zip"),
            artifact_sha256: artifact_sha.clone(),
            artifact_size: artifact_bytes.len() as u64,
            release_notes: "Security and packaging update".into(),
            signature_hex: String::new(),
        };
        let (pubkey, sig) =
            win_cng::test_generate_and_sign(manifest.canonical_payload().as_bytes());
        let pubkey_hex = encode_hex(&pubkey);
        manifest.signature_hex = encode_hex(&sig);

        // Valid signed newer manifest succeeds.
        let valid =
            validate_manifest(&manifest, "0.1.0", UpdateChannel::Stable, &pubkey_hex).unwrap();
        assert!(matches!(valid, UpdateCheckResult::Available { .. }));

        // Rollback/downgrade protection: same or older version is never offered.
        let up_to_date =
            validate_manifest(&manifest, "0.2.0", UpdateChannel::Stable, &pubkey_hex).unwrap();
        assert!(matches!(up_to_date, UpdateCheckResult::UpToDate { .. }));

        // Tampered artifact hash fails cryptographic verification.
        let mut tampered = manifest.clone();
        tampered.artifact_sha256 = "0".repeat(64);
        assert!(validate_manifest(&tampered, "0.1.0", UpdateChannel::Stable, &pubkey_hex).is_err());

        // Stage verified artifact over loopback mock HTTP server.
        let staging = std::env::temp_dir().join(format!("yt-rs-upd-stage-{}", std::process::id()));
        let _ = fs::remove_dir_all(&staging);
        let http = crate::api::build_http_client();
        let cancel = AtomicBool::new(false);
        let mut last_seen = 0u64;
        let staged = rt
            .block_on(stage_verified_artifact(
                &http,
                &manifest.artifact_url,
                &artifact_sha,
                manifest.artifact_size,
                &staging,
                &manifest.artifact_name,
                &cancel,
                |done, _| last_seen = done,
            ))
            .unwrap();
        assert_eq!(last_seen, manifest.artifact_size);
        assert_eq!(fs::read(&staged).unwrap(), artifact_bytes);

        // Hash mismatch removes partial file cleanly and fails closed.
        let bad_hash = "f".repeat(64);
        let err = rt.block_on(stage_verified_artifact(
            &http,
            &manifest.artifact_url,
            &bad_hash,
            manifest.artifact_size,
            &staging,
            "yt-rs-bad.zip",
            &cancel,
            |_, _| {},
        ));
        assert!(err.is_err());
        assert!(!staging.join("yt-rs-bad.zip").exists());

        server_handle.abort();
        let _ = fs::remove_dir_all(&staging);
    }
}
