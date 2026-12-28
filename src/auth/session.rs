use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};

use super::vault::{
    SESSION_ENTRY, bump_auth_epoch, current_auth_epoch, remove_up_to_epoch, save_for_epoch,
    scrub_bytes, vault_get,
};

static NEXT_LOGIN_ID: AtomicU64 = AtomicU64::new(1);

fn next_login_id() -> u64 {
    NEXT_LOGIN_ID.fetch_add(1, Ordering::Relaxed)
}

#[derive(Clone, Eq, Serialize, Deserialize)]
pub struct Session {
    pub cookie: String,
    #[serde(default)]
    pub account_name: Option<String>,
    /// Google account profile picture (Part C): the active account's genuine
    /// avatar URL (`account/account_menu` artwork) — a public Google image
    /// URL, not a credential. `#[serde(default)]` keeps older saved sessions
    /// loadable.
    #[serde(default)]
    pub account_avatar: Option<String>,
    #[serde(skip, default = "next_login_id")]
    pub login_id: u64,
}

impl PartialEq for Session {
    fn eq(&self, other: &Self) -> bool {
        self.cookie == other.cookie
            && self.account_name == other.account_name
            && self.account_avatar == other.account_avatar
    }
}

impl fmt::Debug for Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Session")
            .field("cookie", &"[REDACTED]")
            .field("account_name", &self.account_name)
            .field("account_avatar", &self.account_avatar)
            .field("login_id", &self.login_id)
            .field("has_auth_cookie", &self.has_auth_cookie())
            .finish()
    }
}

impl Session {
    pub fn new(cookie: String, account_name: Option<String>) -> Self {
        Self {
            cookie,
            account_name,
            account_avatar: None,
            login_id: next_login_id(),
        }
    }

    pub fn get_cookie(&self, name: &str) -> Option<&str> {
        self.cookie
            .split(';')
            .find_map(|kv| kv.trim().strip_prefix(name)?.strip_prefix('='))
    }

    pub fn has_auth_cookie(&self) -> bool {
        ["SAPISID", "__Secure-1PAPISID"]
            .iter()
            .any(|name| self.get_cookie(name).is_some_and(|v| !v.trim().is_empty()))
    }

    pub fn authorization(&self, origin: &str) -> Result<String, String> {
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| format!("clock error: {e}"))?
            .as_secs();
        self.authorization_at(origin, ts)
    }

    pub fn authorization_at(&self, origin: &str, ts_secs: u64) -> Result<String, String> {
        let parts: Vec<String> = [
            ("SAPISIDHASH", "SAPISID"),
            ("SAPISID1PHASH", "__Secure-1PAPISID"),
            ("SAPISID3PHASH", "__Secure-3PAPISID"),
        ]
        .iter()
        .filter_map(|(scheme, name)| {
            let sid = self.get_cookie(name)?;
            let digest = Sha1::digest(format!("{ts_secs} {sid} {origin}").as_bytes());
            Some(format!("{scheme} {ts_secs}_{digest:x}"))
        })
        .collect();
        if parts.is_empty() {
            return Err("signed-in session lacks SAPISID cookie".to_owned());
        }
        Ok(parts.join(" "))
    }

    pub fn sign(
        &self,
        req: reqwest::RequestBuilder,
        origin: &str,
    ) -> Result<reqwest::RequestBuilder, String> {
        Ok(req
            .header("Cookie", &self.cookie)
            .header("Authorization", self.authorization(origin)?)
            .header("X-Goog-AuthUser", "0"))
    }

    pub fn apply_set_cookies<'a>(
        &mut self,
        set_cookies: impl IntoIterator<Item = &'a str>,
    ) -> bool {
        let mut jar: Vec<(String, String)> = self
            .cookie
            .split(';')
            .filter_map(|kv| {
                kv.trim()
                    .split_once('=')
                    .map(|(k, v)| (k.to_owned(), v.to_owned()))
            })
            .collect();
        let mut changed = false;
        for line in set_cookies {
            let mut parts = line.split(';');
            let Some(raw_kv) = parts.next() else {
                continue;
            };
            if raw_kv.chars().any(char::is_control) {
                continue;
            }
            let Some((name, value)) = raw_kv.trim().split_once('=') else {
                continue;
            };
            let name = name.trim();
            let value = value.trim();
            if name.is_empty()
                || name.chars().any(char::is_whitespace)
                || value.chars().any(char::is_control)
            {
                continue;
            }
            let attr = |key: &str| {
                parts.clone().find_map(|a| {
                    a.trim()
                        .split_once('=')
                        .filter(|(k, _)| k.eq_ignore_ascii_case(key))
                        .map(|(_, v)| v.trim())
                })
            };
            let domain_ok = match attr("domain") {
                None => true,
                Some(d) => {
                    let clean = d.trim_start_matches('.').to_ascii_lowercase();
                    clean == "youtube.com" || clean.ends_with(".youtube.com")
                }
            };
            if !domain_ok {
                continue;
            }
            // ponytail: treats Max-Age<=0, empty/deleted value, or pre-2020 Expires year as removal without an HTTP-date crate.
            let expires_past = attr("expires").is_some_and(|exp| {
                exp.split_whitespace()
                    .find_map(|tok| {
                        tok.parse::<u32>()
                            .ok()
                            .filter(|&y| (1900..=9999).contains(&y))
                    })
                    .is_some_and(|year| year < 2020)
            });
            let gone = value.is_empty()
                || value.eq_ignore_ascii_case("deleted")
                || attr("max-age").is_some_and(|a| a.parse::<i64>().is_ok_and(|n| n <= 0))
                || expires_past;
            if gone {
                let prev = jar.len();
                jar.retain(|(k, _)| k != name);
                if jar.len() != prev {
                    changed = true;
                }
                continue;
            }
            match jar.iter_mut().find(|(k, _)| k == name) {
                Some((_, v)) if v == value => {}
                Some((_, v)) => {
                    *v = value.to_owned();
                    changed = true;
                }
                None => {
                    jar.push((name.to_owned(), value.to_owned()));
                    changed = true;
                }
            }
        }
        if changed {
            self.cookie = jar
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect::<Vec<_>>()
                .join("; ");
        }
        changed
    }

    pub fn netscape_cookies_text(&self) -> String {
        let mut out = String::from("# Netscape HTTP Cookie File\n");
        for kv in self.cookie.split(';') {
            let Some((name, val)) = kv.trim().split_once('=') else {
                continue;
            };
            let name = name.trim();
            let val = val.trim();
            if name.is_empty()
                || name.chars().any(char::is_control)
                || val.chars().any(char::is_control)
            {
                continue;
            }
            out.push_str(&format!(
                ".youtube.com\tTRUE\t/\tTRUE\t2147483647\t{name}\t{val}\n"
            ));
        }
        out
    }

    pub fn load() -> Option<Self> {
        let mut bytes = vault_get(SESSION_ENTRY).ok()??;
        let parsed = serde_json::from_slice::<Self>(&bytes)
            .ok()
            .filter(|s| s.has_auth_cookie());
        scrub_bytes(&mut bytes);
        parsed
    }

    pub fn save_for_epoch(&self, epoch: u64) -> Result<(), String> {
        let mut bytes = serde_json::to_vec(self).map_err(|e| format!("session serialize: {e}"))?;
        let res = save_for_epoch(epoch, SESSION_ENTRY, &mut bytes);
        scrub_bytes(&mut bytes);
        res
    }

    pub fn current_epoch() -> u64 {
        current_auth_epoch()
    }

    pub fn bump_epoch() -> u64 {
        bump_auth_epoch()
    }

    pub fn remove_for_epoch(epoch: u64) -> Result<(), String> {
        remove_up_to_epoch(epoch, SESSION_ENTRY)
    }
}

#[cfg(test)]
mod tests {
    use super::super::vault::chunk_secret;
    use super::*;
    use crate::platform;

    #[test]
    fn redacts_cookie_from_debug_output() {
        let sess = Session::new(
            "SAPISID=super_secret_token_value; SID=other_secret".into(),
            Some("@alice".into()),
        );
        let dbg = format!("{sess:?}");
        assert!(dbg.contains("[REDACTED]"));
        assert!(!dbg.contains("super_secret_token_value"));
        assert!(!dbg.contains("other_secret"));
    }

    #[test]
    fn netscape_export_rejects_control_char_injection() {
        let sess = Session::new(
            "SAPISID=good_tok; EVIL=val\n.evil.com\tFALSE\t/\tFALSE\t0\tX\t1".into(),
            None,
        );
        let txt = sess.netscape_cookies_text();
        assert!(txt.contains("SAPISID\tgood_tok"));
        assert!(!txt.contains(".evil.com"));
        assert!(!txt.contains("EVIL"));
    }

    #[test]
    fn computes_sapisidhash_deterministically_and_checks_cookie() {
        let empty = Session::new("CONSENT=YES+".into(), None);
        assert!(!empty.has_auth_cookie());
        assert!(
            empty
                .authorization_at("https://www.youtube.com", 1_700_000_000)
                .is_err()
        );

        let sess = Session::new(
            "VISITOR_INFO1_LIVE=abc; SAPISID=s1; __Secure-1PAPISID=s2; __Secure-3PAPISID=s3".into(),
            Some("@test".into()),
        );
        assert!(sess.has_auth_cookie());
        let auth = sess
            .authorization_at("https://www.youtube.com", 1_700_000_000)
            .unwrap();
        assert!(auth.contains("SAPISIDHASH 1700000000_"));
        assert!(auth.contains("SAPISID1PHASH 1700000000_"));
        assert!(auth.contains("SAPISID3PHASH 1700000000_"));
        assert!(
            sess.netscape_cookies_text()
                .contains(".youtube.com\tTRUE\t/\tTRUE\t2147483647\tSAPISID\ts1")
        );
    }

    #[test]
    fn rotates_youtube_cookies_and_chunks_windows_secrets() {
        let mut sess = Session::new("SAPISID=abc; SIDCC=old; PREF=oldp; DELME=bye".into(), None);
        assert!(sess.apply_set_cookies([
            "SIDCC=newtok; Path=/; Domain=.youtube.com",
            "LOGIN_INFO=host_only_ok; Path=/",
            "SUB=ok; Domain=www.youtube.com",
            "PREF=; Max-Age=0; Domain=.youtube.com",
            "DELME=expired; Expires=Thu, 01 Jan 1970 00:00:00 GMT; Domain=.youtube.com",
            "IGNORED=x; Domain=.google.com",
            "EVIL_SUFFIX=x; Domain=notyoutube.com",
            "BAD=x\n; Path=/; Domain=.youtube.com",
        ]));
        assert_eq!(sess.get_cookie("SIDCC"), Some("newtok"));
        assert_eq!(sess.get_cookie("LOGIN_INFO"), Some("host_only_ok"));
        assert_eq!(sess.get_cookie("SUB"), Some("ok"));
        assert_eq!(sess.get_cookie("PREF"), None);
        assert_eq!(sess.get_cookie("DELME"), None);
        assert_eq!(sess.get_cookie("IGNORED"), None);
        assert_eq!(sess.get_cookie("EVIL_SUFFIX"), None);
        assert_eq!(sess.get_cookie("BAD"), None);

        let chunk = platform::keyring_chunk_size();
        if chunk < usize::MAX {
            let exact = vec![b'x'; chunk];
            let chunks = chunk_secret(&exact);
            assert_eq!(chunks.len(), 2);
            assert_eq!(chunks[0].len(), chunk);
            assert!(chunks[1].is_empty());
        } else {
            let sample = vec![b'x'; 2560];
            assert_eq!(chunk_secret(&sample).len(), 1);
        }
    }
}
