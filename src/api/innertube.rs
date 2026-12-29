use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use reqwest::Client;
use serde_json::{Value, json};

use crate::auth::Session;
use crate::error::AppError;

use super::browse_parse::{
    parse_account_avatar, parse_account_handle, parse_cards, parse_comments, parse_watch,
};
use super::enrich::{DeArrowInfo, RydVotes};
use super::links::is_channel_id;
use super::media_parse::parse_json3_cues;
use super::models::{CaptionCue, Comment, GuestRelatedPage, VideoCard, is_video_id};

pub(crate) const YOUTUBE: &str = "https://www.youtube.com";
pub(crate) const CONSENT: &str = "SOCS=CAISAiAD";
pub(crate) const TIMEOUT: Duration = Duration::from_secs(15);
const MAX_INNERTUBE_JSON: usize = 16 * 1024 * 1024;
const MAX_CAPTION_JSON: usize = 8 * 1024 * 1024;
const MAX_ENRICH_CACHE: usize = 128;

const WEB_VERSION: &str = "2.20251120.01.00";
pub(crate) const WEB_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

#[derive(Default)]
struct EnrichCache {
    ryd: HashMap<String, Option<RydVotes>>,
    ryd_order: VecDeque<String>,
    dearrow: HashMap<String, Option<DeArrowInfo>>,
    dearrow_order: VecDeque<String>,
}

struct AccountState {
    epoch: u64,
    vault_epoch: u64,
    session: Option<Session>,
    visitor_data: Option<String>,
    enrich: EnrichCache,
}

/// Browsing identities: the request-credential scope every browsing
/// (`post_web`) request dispatches on. Separated from the *connected* Google
/// account (the stored session — which stays untouched by scope changes) so
/// a connected account never automatically authenticates anonymous
/// browsing.
///
/// - [`BrowsingScope::Account`] — credentialed browsing: the connected
///   session signs requests, the account's cached `visitorData` carries over
///   and `gl` stays the fixed `"US"` geolocation. Without a connected
///   session this degrades to the exact legacy signed-out shape (consent
///   cookie, shared visitor slot, configured content region) — the
///   pre-identity behaviour, preserved byte-for-byte.
/// - [`BrowsingScope::Local(i64)`] — anonymous browsing keyed to one local
///   device profile: only the mandatory consent cookie, a per-profile
///   `visitorData` slot (never the account's, never another profile's) and
///   the configured content region.
/// - [`BrowsingScope::Private`] — a private session: fully isolated
///   anonymous requests (consent cookie only, no visitor, no credentials,
///   never the account's or a profile's cache) — the `post_web_anonymous`
///   contract.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BrowsingScope {
    Account,
    Local(i64),
    Private,
}

impl Default for BrowsingScope {
    /// The pre-identity legacy behaviour: requests carry the connected
    /// account's credentials whenever a session exists.
    fn default() -> Self {
        Self::Account
    }
}

/// Browsing identities: the bounded per-profile anonymous `visitorData`
/// slots (local profiles keep isolated anonymous recommendation contexts;
/// never written or read by any other scope).
#[derive(Default)]
struct AnonymousVisitors {
    slots: HashMap<i64, String>,
    order: VecDeque<i64>,
}

impl AnonymousVisitors {
    const MAX: usize = 16;

    fn get(&self, profile_id: i64) -> Option<&str> {
        self.slots.get(&profile_id).map(String::as_str)
    }

    /// Records the profile's visitor under the requesting epoch (a stale
    /// answer never wins).
    fn put(&mut self, profile_id: i64, expected_epoch: u64, current_epoch: u64, vis: &str) {
        if expected_epoch != current_epoch || vis.is_empty() {
            return;
        }
        if !self.slots.contains_key(&profile_id) {
            if self.order.len() >= Self::MAX
                && let Some(evict) = self.order.pop_front()
            {
                self.slots.remove(&evict);
            }
            self.order.push_back(profile_id);
        }
        self.slots.insert(profile_id, vis.to_owned());
    }

    fn clear(&mut self) {
        self.slots.clear();
        self.order.clear();
    }
}

pub struct InnerTubeSession {
    pub http: Client,
    pub(crate) api_http: Client,
    pub(crate) player_http: Client,
    base_url: String,
    epoch: AtomicU64,
    state: Mutex<AccountState>,
    /// Browsing identities: the active browsing credential scope (see
    /// [`BrowsingScope`]). Changed only through
    /// [`InnerTubeSession::set_browsing_scope`], which bumps the epoch so
    /// every request still in flight for the previous scope is cancelled
    /// (its answer would arrive through the wrong identity).
    browsing_scope: Mutex<BrowsingScope>,
    /// Browsing identities: per-local-profile anonymous visitor slots
    /// (only ever touched by the `Local(profile_id)` scope).
    anon_visitors: Mutex<AnonymousVisitors>,
    /// Signed-out Home Feed Part A: the content region (`gl`) used by signed-out
    /// discovery requests. Signed-in requests keep the previous fixed `"US"`
    /// geolocation (see [`InnerTubeSession::post_web`]); the playback resolver
    /// has its own independent client context and is untouched.
    content_region: Mutex<String>,
    /// FP4.6B: cached player `signatureTimestamp` for signed-in WEB player calls
    /// (watch-history stats URLs); see `api::watch_stats`.
    pub(crate) signature_timestamp: tokio::sync::Mutex<super::watch_stats::SignatureTimestampCache>,
}

fn same_origin(a: &reqwest::Url, b: &reqwest::Url) -> bool {
    a.scheme() == b.scheme()
        && a.host_str() == b.host_str()
        && a.port_or_known_default() == b.port_or_known_default()
}

fn build_http_client_with(block_cross_origin: bool) -> Client {
    let redirect = reqwest::redirect::Policy::custom(move |attempt| {
        if attempt.previous().len() >= 5 {
            return attempt.error("too many redirects");
        }
        let target = attempt.url();
        if !cfg!(test) && target.scheme() != "https" {
            return attempt.error("blocked insecure non-HTTPS redirect");
        }
        if !target.username().is_empty() || target.password().is_some() {
            return attempt.error("blocked redirect containing URL credentials");
        }
        if block_cross_origin
            && let Some(origin) = attempt.previous().first()
            && !same_origin(origin, target)
        {
            return attempt.error("blocked cross-origin redirect on authenticated API client");
        }
        attempt.follow()
    });
    Client::builder()
        .connect_timeout(Duration::from_secs(8))
        .pool_idle_timeout(Duration::from_secs(45))
        .pool_max_idle_per_host(8)
        .tcp_keepalive(Duration::from_secs(30))
        .tcp_nodelay(true)
        .redirect(redirect)
        .build()
        .unwrap_or_else(|_| Client::new())
}

pub fn build_http_client() -> Client {
    build_http_client_with(false)
}

pub(crate) fn is_trusted_youtube_https_url(url: &str) -> bool {
    if url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return false;
    }
    let Ok(parsed) = reqwest::Url::parse(url) else {
        return false;
    };
    if parsed.scheme() != "https" || !parsed.username().is_empty() || parsed.password().is_some() {
        return false;
    }
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let lower = host.to_ascii_lowercase();
    lower == "youtube.com"
        || lower.ends_with(".youtube.com")
        || lower.ends_with(".googlevideo.com")
        || lower.ends_with(".googleapis.com")
        || lower.ends_with(".google.com")
}

pub(super) async fn read_bounded_json(
    resp: reqwest::Response,
    label: &str,
    max_bytes: usize,
) -> Result<Value, AppError> {
    let buf = read_bounded_bytes(resp, label, max_bytes).await?;
    serde_json::from_slice(&buf).map_err(|e| AppError::Parse(format!("{label} JSON: {e}")))
}

/// Reads a response body into a size-bounded buffer (shared by the JSON and text
/// readers so every network read keeps the same byte cap discipline).
pub(crate) async fn read_bounded_bytes(
    mut resp: reqwest::Response,
    label: &str,
    max_bytes: usize,
) -> Result<Vec<u8>, AppError> {
    if let Some(len) = resp.content_length()
        && len > max_bytes as u64
    {
        return Err(AppError::Parse(format!(
            "{label} response too large ({len} bytes)"
        )));
    }
    let mut buf = Vec::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| AppError::from_reqwest(label, e))?
    {
        if buf.len().saturating_add(chunk.len()) > max_bytes {
            return Err(AppError::Parse(format!(
                "{label} response exceeded {max_bytes} byte limit"
            )));
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(buf)
}

impl InnerTubeSession {
    pub fn new(account: Option<Session>) -> Self {
        Self::with_base_url(YOUTUBE.to_owned(), account)
    }

    pub(crate) fn with_base_url(base_url: String, account: Option<Session>) -> Self {
        let initial_epoch = 1;
        let client = build_http_client();
        let api_http = build_http_client_with(true);
        Self {
            http: client.clone(),
            api_http,
            player_http: client,
            base_url,
            epoch: AtomicU64::new(initial_epoch),
            state: Mutex::new(AccountState {
                epoch: initial_epoch,
                vault_epoch: Session::current_epoch(),
                session: account,
                visitor_data: None,
                enrich: EnrichCache::default(),
            }),
            browsing_scope: Mutex::new(BrowsingScope::default()),
            anon_visitors: Mutex::new(AnonymousVisitors::default()),
            content_region: Mutex::new(super::region::FALLBACK_REGION.to_owned()),
            signature_timestamp: tokio::sync::Mutex::default(),
        }
    }

    pub fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::Acquire)
    }

    /// Browsing identities: the active browsing credential scope
    /// (see [`BrowsingScope`]).
    pub fn browsing_scope(&self) -> BrowsingScope {
        self.browsing_scope
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Browsing identities: selects the browsing credential scope. A scope
    /// change never touches the connected account's stored session or its
    /// secure credential storage — it only redirects *browsing* requests and
    /// cancels everything still in flight for the previous scope (the epoch
    /// bump makes every late answer arrive as `AppError::Cancelled`), so a
    /// response can never be applied through the wrong identity. Returns
    /// the post-switch epoch (mirrored by the app's identity guards). A
    /// no-op when the scope is already current.
    pub fn set_browsing_scope(&self, scope: BrowsingScope) -> u64 {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let mut next_scope = self
            .browsing_scope
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if *next_scope == scope {
            return guard.epoch;
        }
        *next_scope = scope;
        guard.epoch = guard.epoch.wrapping_add(1);
        // A visitor captured under one scope never serves another scope.
        guard.visitor_data = None;
        self.anon_visitors
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        let next = guard.epoch;
        self.epoch.store(next, Ordering::Release);
        next
    }

    /// Browsing identities: the per-profile anonymous visitor a `Local`
    /// browsing request would carry (`None` before the profile's first
    /// response arrived).
    #[cfg(test)]
    pub fn anon_visitor_for_profile(&self, profile_id: i64) -> Option<String> {
        self.anon_visitors
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(profile_id)
            .map(str::to_owned)
    }

    /// Sets the content region applied to signed-out InnerTube discovery
    /// requests. Invalid values are rejected and keep the safe `US` fallback
    /// (validation is [`crate::api::region::normalize_region`], so only
    /// assigned ISO 3166-1 alpha-2 codes pass).
    pub fn set_content_region(&self, region: &str) {
        let normalized = super::region::normalize_region(region)
            .unwrap_or_else(|| super::region::FALLBACK_REGION.to_owned());
        *self
            .content_region
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = normalized;
    }

    /// The content region currently applied to signed-out discovery requests.
    pub fn content_region(&self) -> String {
        self.content_region
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// The API origin this session talks to (overridden by loopback mocks in tests).
    pub(crate) fn base_url(&self) -> &str {
        &self.base_url
    }

    /// Applies any `Set-Cookie` rotation carried by an authenticated response and
    /// persists the rotated session off-thread, guarded by the requesting epoch.
    pub(crate) fn persist_rotated_cookies(
        &self,
        req_epoch: u64,
        snapshot: &Session,
        resp: &reqwest::Response,
    ) {
        let lines: Vec<String> = resp
            .headers()
            .get_all("set-cookie")
            .iter()
            .filter_map(|v| v.to_str().ok().map(str::to_owned))
            .collect();
        if lines.is_empty() {
            return;
        }
        if let Some((updated, vault_epoch)) =
            self.rotate_cookies_if_current(req_epoch, snapshot.login_id, &lines)
        {
            drop(tokio::task::spawn_blocking(move || {
                let _ = updated.save_for_epoch(vault_epoch);
            }));
        }
    }

    #[cfg(test)]
    pub fn set_account(&self, account: Option<Session>) -> u64 {
        self.set_account_with_vault_epoch(account, Session::current_epoch())
    }

    pub fn set_account_with_vault_epoch(&self, account: Option<Session>, vault_epoch: u64) -> u64 {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.epoch = guard.epoch.wrapping_add(1);
        guard.vault_epoch = vault_epoch;
        guard.session = account;
        // Never carry signed-in visitorData across account changes or sign-out.
        guard.visitor_data = None;
        guard.enrich = EnrichCache::default();
        let next = guard.epoch;
        self.epoch.store(next, Ordering::Release);
        next
    }

    pub fn clear_enrichment_cache(&self) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.enrich = EnrichCache::default();
    }

    pub(super) fn cached_ryd(&self, video_id: &str) -> Option<Option<RydVotes>> {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .enrich
            .ryd
            .get(video_id)
            .cloned()
    }

    pub(super) fn store_ryd(&self, video_id: &str, val: Option<RydVotes>) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let c = &mut guard.enrich;
        if !c.ryd.contains_key(video_id) {
            if c.ryd_order.len() >= MAX_ENRICH_CACHE
                && let Some(evict) = c.ryd_order.pop_front()
            {
                c.ryd.remove(&evict);
            }
            c.ryd_order.push_back(video_id.to_owned());
        }
        c.ryd.insert(video_id.to_owned(), val);
    }

    pub(super) fn cached_dearrow(&self, video_id: &str) -> Option<Option<DeArrowInfo>> {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .enrich
            .dearrow
            .get(video_id)
            .cloned()
    }

    pub(super) fn store_dearrow(&self, video_id: &str, val: Option<DeArrowInfo>) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let c = &mut guard.enrich;
        if !c.dearrow.contains_key(video_id) {
            if c.dearrow_order.len() >= MAX_ENRICH_CACHE
                && let Some(evict) = c.dearrow_order.pop_front()
            {
                c.dearrow.remove(&evict);
            }
            c.dearrow_order.push_back(video_id.to_owned());
        }
        c.dearrow.insert(video_id.to_owned(), val);
    }

    pub fn account(&self) -> Option<Session> {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .session
            .clone()
    }

    /// Google account metadata update (Part C): records the display name and
    /// the genuine profile-picture URL on the signed-in session for the given
    /// epoch/login pair, returning the updated session and its vault epoch so
    /// the caller can persist it. A stale epoch, a different login or no
    /// signed-in session rejects the update (late answers never win).
    pub fn update_account_metadata(
        &self,
        expected_epoch: u64,
        expected_login_id: u64,
        name: String,
        avatar: Option<String>,
    ) -> Option<(Session, u64)> {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if guard.epoch != expected_epoch {
            return None;
        }
        let vault_ep = guard.vault_epoch;
        let sess = guard.session.as_mut()?;
        if sess.login_id != expected_login_id {
            return None;
        }
        sess.account_name = Some(name);
        // The avatar only ever updates on a genuine answer — a response
        // without artwork keeps the last known URL (never a fabricated one).
        if avatar.is_some() {
            sess.account_avatar = avatar;
        }
        Some((sess.clone(), vault_ep))
    }

    pub(crate) fn remember_visitor_for_epoch(&self, expected_epoch: u64, resp: &Value) -> String {
        // Browsing identities: the visitor belongs to the browsing scope the
        // response arrived under — the account slot (Account scope), the
        // profile's own isolated slot (Local scope), or nowhere at all
        // (Private scope: extract-only, never cached).
        match self.browsing_scope() {
            BrowsingScope::Account => {
                let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(vis) = resp["responseContext"]["visitorData"]
                    .as_str()
                    .filter(|v| !v.is_empty())
                {
                    if guard.epoch == expected_epoch {
                        guard.visitor_data = Some(vis.to_owned());
                    }
                    return vis.to_owned();
                }
                if guard.epoch == expected_epoch {
                    guard.visitor_data.clone().unwrap_or_default()
                } else {
                    String::new()
                }
            }
            BrowsingScope::Local(profile_id) => {
                let mut slots = self.anon_visitors.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(vis) = resp["responseContext"]["visitorData"]
                    .as_str()
                    .filter(|v| !v.is_empty())
                {
                    slots.put(profile_id, expected_epoch, self.epoch(), vis);
                    vis.to_owned()
                } else {
                    slots.get(profile_id).map(str::to_owned).unwrap_or_default()
                }
            }
            BrowsingScope::Private => resp["responseContext"]["visitorData"]
                .as_str()
                .filter(|v| !v.is_empty())
                .map(str::to_owned)
                .unwrap_or_default(),
        }
    }

    pub(crate) fn remember_visitor(&self, resp: &Value) -> String {
        self.remember_visitor_for_epoch(self.epoch(), resp)
    }

    pub(crate) fn snapshot_request_auth(&self) -> (u64, Option<Session>, Option<String>) {
        let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        (
            guard.epoch,
            guard.session.clone(),
            guard.visitor_data.clone(),
        )
    }

    fn rotate_cookies_if_current(
        &self,
        req_epoch: u64,
        req_login_id: u64,
        lines: &[String],
    ) -> Option<(Session, u64)> {
        let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if guard.epoch != req_epoch {
            return None;
        }
        let vault_epoch = guard.vault_epoch;
        let sess = guard.session.as_mut()?;
        if sess.login_id != req_login_id {
            return None;
        }
        if sess.apply_set_cookies(refs) {
            Some((sess.clone(), vault_epoch))
        } else {
            None
        }
    }

    /// Browsing identities: the browsing request path, dispatched on the
    /// active [`BrowsingScope`].
    ///
    /// - [`BrowsingScope::Account`] — the legacy credentialed-or-signed-out
    ///   path (a connected session signs the request and `gl` stays the fixed
    ///   `"US"` geolocation; without a session the consent cookie and the
    ///   shared visitor slot apply), byte-for-byte the pre-identity
    ///   behaviour.
    /// - [`BrowsingScope::Local(i64)`] — anonymous requests with the
    ///   profile's own isolated `visitorData` slot and the configured
    ///   content region; the connected account's credentials, rotated
    ///   cookies and visitor are never attached.
    /// - [`BrowsingScope::Private`] — the fully isolated anonymous path (see
    ///   [`InnerTubeSession::post_web_anonymous`]).
    pub async fn post_web(&self, endpoint: &str, body: Value) -> Result<Value, AppError> {
        match self.browsing_scope() {
            BrowsingScope::Account => self.post_web_credentialed(endpoint, body).await,
            BrowsingScope::Local(profile_id) => {
                let visitor = self
                    .anon_visitors
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .get(profile_id)
                    .map(str::to_owned);
                self.post_web_anonymous_with_visitor(endpoint, body, visitor, profile_id)
                    .await
            }
            BrowsingScope::Private => {
                self.post_web_anonymous_with_visitor(endpoint, body, None, -1)
                    .await
            }
        }
    }

    /// Account-scoped InnerTube POST (the connected account's own library,
    /// mutations, subscription status, watch-stats player calls): always
    /// runs through the credentialed path regardless of the active browsing
    /// scope, and fails honestly with `AppError::Auth` when no account
    /// session is connected. It never feeds any browsing visitor cache while
    /// an anonymous (local/private) scope is active.
    pub(crate) async fn post_web_account(
        &self,
        endpoint: &str,
        body: Value,
    ) -> Result<Value, AppError> {
        if self.account().is_none() {
            return Err(AppError::Auth(
                "Sign in with a Google account first.".into(),
            ));
        }
        self.post_web_credentialed(endpoint, body).await
    }

    /// The legacy `post_web` body: authenticated when a session is connected
    /// (signed, cookie rotation persisted, `gl="US"`), signed-out otherwise
    /// (consent cookie, shared visitor slot, configured content region).
    /// Visitor bookkeeping only runs for the account browsing scope, so an
    /// account-scoped answer can never feed a local profile's (or a private
    /// session's) anonymous visitor slot.
    async fn post_web_credentialed(
        &self,
        endpoint: &str,
        mut body: Value,
    ) -> Result<Value, AppError> {
        let (req_epoch, signed_in, cached_vis) = self.snapshot_request_auth();
        // Signed-out Home Feed Part A: signed-out discovery requests carry the
        // configured content region (auto-detected system country or validated
        // manual override); signed-in requests keep the exact previous fixed
        // `"US"` geolocation so authenticated recommendation behaviour is
        // unchanged.
        let gl = if signed_in.is_some() {
            "US".to_owned()
        } else {
            self.content_region()
        };
        let mut client_ctx = json!({
            "clientName": "WEB",
            "clientVersion": WEB_VERSION,
            "hl": "en",
            "gl": gl,
        });
        if let Some(vis) = cached_vis {
            client_ctx["visitorData"] = Value::String(vis);
        }
        body["context"] = json!({"client": client_ctx});

        let mut req = self
            .api_http
            .post(format!(
                "{}/youtubei/v1/{endpoint}?prettyPrint=false",
                self.base_url
            ))
            .header("User-Agent", WEB_UA)
            .header("Origin", &self.base_url)
            .header("Referer", format!("{}/", self.base_url))
            .header("X-YouTube-Client-Name", "1")
            .header("X-YouTube-Client-Version", WEB_VERSION)
            .timeout(TIMEOUT);

        req = match &signed_in {
            Some(sess) => sess.sign(req, YOUTUBE).map_err(AppError::Auth)?,
            None => req.header("Cookie", CONSENT),
        };

        let resp = req
            .json(&body)
            .send()
            .await
            .map_err(|e| AppError::from_reqwest(endpoint, e))?
            .error_for_status()
            .map_err(|e| AppError::from_reqwest(endpoint, e))?;

        if let Some(snap) = &signed_in {
            self.persist_rotated_cookies(req_epoch, snap, &resp);
        }

        let json = read_bounded_json(resp, endpoint, MAX_INNERTUBE_JSON).await?;
        if self.epoch() != req_epoch {
            return Err(AppError::Cancelled);
        }
        if self.browsing_scope() == BrowsingScope::Account {
            self.remember_visitor_for_epoch(req_epoch, &json);
        }
        Ok(json)
    }

    /// Isolated anonymous InnerTube POST for private sessions (Shorts feed):
    /// never attaches the signed-in session's credentials, its rotated
    /// cookies, or the account's cached `visitorData` — only the mandatory
    /// consent cookie. The request carries the configured content region
    /// (`gl`, the same preference signed-out discovery uses) and the answer
    /// never feeds the account's visitor cache. Cancellation and the bounded
    /// read are identical to [`InnerTubeSession::post_web`].
    pub(crate) async fn post_web_anonymous(
        &self,
        endpoint: &str,
        body: Value,
    ) -> Result<Value, AppError> {
        self.post_web_anonymous_with_visitor(endpoint, body, None, -1)
            .await
    }

    /// Browsing identities: the shared anonymous request path. A
    /// `Local(profile_id)` browsing scope carries that profile's isolated
    /// visitor slot and remembers the response's genuine `visitorData` back
    /// into the same slot (epoch-guarded); a private scope (profile id `-1`,
    /// no visitor) stays fully stateless. Credentials, rotated cookies and
    /// the account's visitor are never attached in either shape.
    async fn post_web_anonymous_with_visitor(
        &self,
        endpoint: &str,
        mut body: Value,
        visitor: Option<String>,
        remember_profile: i64,
    ) -> Result<Value, AppError> {
        let req_epoch = self.epoch();
        let gl = self.content_region();
        let mut client_ctx = json!({
            "clientName": "WEB",
            "clientVersion": WEB_VERSION,
            "hl": "en",
            "gl": gl,
        });
        if let Some(vis) = visitor {
            client_ctx["visitorData"] = Value::String(vis);
        }
        body["context"] = json!({"client": client_ctx});

        let resp = self
            .api_http
            .post(format!(
                "{}/youtubei/v1/{endpoint}?prettyPrint=false",
                self.base_url
            ))
            .header("User-Agent", WEB_UA)
            .header("Origin", &self.base_url)
            .header("Referer", format!("{}/", self.base_url))
            .header("X-YouTube-Client-Name", "1")
            .header("X-YouTube-Client-Version", WEB_VERSION)
            .header("Cookie", CONSENT)
            .timeout(TIMEOUT)
            .json(&body)
            .send()
            .await
            .map_err(|e| AppError::from_reqwest(endpoint, e))?
            .error_for_status()
            .map_err(|e| AppError::from_reqwest(endpoint, e))?;

        let json = read_bounded_json(resp, endpoint, MAX_INNERTUBE_JSON).await?;
        if self.epoch() != req_epoch {
            return Err(AppError::Cancelled);
        }
        if remember_profile > 0 {
            let vis = json["responseContext"]["visitorData"]
                .as_str()
                .filter(|v| !v.is_empty())
                .unwrap_or_default();
            if !vis.is_empty() {
                self.anon_visitors
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .put(remember_profile, req_epoch, self.epoch(), vis);
            }
        }
        Ok(json)
    }

    /// Google account metadata (the account-menu response): the active
    /// account's display handle/name plus its genuine profile-picture URL
    /// (Part C — `None` when the response carries no usable artwork; nothing
    /// is ever fabricated). Same `account/account_menu` request the account
    /// name has always used — no new authentication flow.
    pub async fn fetch_account_name(
        &self,
    ) -> Result<Option<(u64, String, Option<String>)>, AppError> {
        let Some(sess) = self.account() else {
            return Ok(None);
        };
        let login_id = sess.login_id;
        let json = self
            .post_web_account("account/account_menu", json!({}))
            .await?;
        let handle = parse_account_handle(&json);
        let avatar = parse_account_avatar(&json);
        Ok(handle.map(|h| (login_id, h, avatar)))
    }

    /// FP4.6C: retrieves the authenticated Google-account subscription state for
    /// `channel_id` via the same credentialed channel `browse` request the channel
    /// page already uses. `Ok(Some(true))` = subscribed, `Ok(Some(false))` = not
    /// subscribed, `Ok(None)` = could not be established (answered signed-out or no
    /// state in the header — the caller must treat it as Unknown, never guess).
    /// `Err(Auth)` when no account session is signed in.
    pub async fn fetch_channel_subscription(
        &self,
        channel_id: &str,
    ) -> Result<Option<bool>, AppError> {
        if self.account().is_none() {
            return Err(AppError::Auth(
                "Sign in with a Google account first for subscription status.".into(),
            ));
        }
        if !is_channel_id(channel_id) {
            return Err(AppError::Parse(
                "invalid channel ID for subscription status".into(),
            ));
        }
        let response = self
            .post_web_account("browse", json!({"browseId": channel_id}))
            .await?;
        Ok(crate::api::channel_subscription(&response, channel_id))
    }

    pub async fn fetch_channel_feed(
        &self,
        channel_id: &str,
    ) -> Result<(Vec<VideoCard>, Option<String>), AppError> {
        let trimmed = channel_id.trim();
        let valid = !trimmed.is_empty()
            && trimmed.len() <= 64
            && (trimmed.starts_with("UC") || trimmed.starts_with('@'))
            && trimmed
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'@' | b'.'));
        if !valid {
            return Err(AppError::Parse("invalid channel id".into()));
        }
        let body = json!({
            "browseId": trimmed,
            "params": "EgZ2aWRlb3PyBgQKAjoA",
        });
        let resp = self.post_web("browse", body).await?;
        let avatar = extract_channel_avatar(&resp);
        let cards = parse_cards(&resp, 48);
        if !cards.is_empty() {
            return Ok((cards, avatar));
        }
        let fallback = self
            .post_web("browse", json!({"browseId": trimmed}))
            .await?;
        let fallback_avatar = avatar.or_else(|| extract_channel_avatar(&fallback));
        Ok((parse_cards(&fallback, 48), fallback_avatar))
    }

    #[allow(dead_code)]
    pub async fn fetch_channel_videos(&self, channel_id: &str) -> Result<Vec<VideoCard>, AppError> {
        self.fetch_channel_feed(channel_id).await.map(|(v, _)| v)
    }

    pub async fn fetch_suggestions(&self, query: &str) -> Result<Vec<String>, AppError> {
        let mut url = reqwest::Url::parse("https://suggestqueries.google.com/complete/search")
            .map_err(|e| AppError::Parse(e.to_string()))?;
        url.query_pairs_mut()
            .append_pair("client", "firefox")
            .append_pair("ds", "yt")
            .append_pair("q", query);
        let response = self
            .http
            .get(url)
            .timeout(Duration::from_secs(4))
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|e| AppError::from_reqwest("search suggestions", e))?;
        let value = read_bounded_json(response, "search suggestions", 32 * 1024).await?;
        Ok(value[1]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter(|text| {
                !text.is_empty() && text.len() <= 256 && !text.chars().any(char::is_control)
            })
            .take(6)
            .map(str::to_owned)
            .collect())
    }

    pub async fn fetch_comments(
        &self,
        continuation: &str,
    ) -> Result<(Vec<Comment>, Option<String>), AppError> {
        let json = self
            .post_web("next", json!({"continuation": continuation}))
            .await?;
        Ok(parse_comments(&json))
    }

    /// Signed-out Home Feed Part B1: fetches one video's genuine related
    /// recommendations as typed mixed-content entries (videos, Shorts,
    /// Shorts shelves, playlists, mixes, live — genuine upstream metadata and
    /// shelf boundaries) using ONLY the watch-page `next` metadata endpoint.
    /// The playback stream resolver (`player` + signature solving) is never
    /// invoked; the seed `videoId` is the only local data sent.
    ///
    /// Signed-out Home Feed Part B2: this now also returns the watch page's
    /// own genuine related continuation token (when it advertised one) so
    /// the guest feed can page the same related list with upstream-provided
    /// tokens only.
    pub async fn fetch_related_page(&self, video_id: &str) -> Result<GuestRelatedPage, AppError> {
        if !is_video_id(video_id) {
            return Err(AppError::Parse("invalid seed video id".into()));
        }
        let json = self.post_web("next", json!({"videoId": video_id})).await?;
        let details = parse_watch(&json);
        Ok(GuestRelatedPage {
            entries: details.related_entries,
            continuation: details.related_token,
        })
    }

    /// Signed-out Home Feed Part B2: fetches the next page of a related list
    /// with a genuine upstream continuation token (the same watch-page `next`
    /// continuation path the Watch page's related list uses). No token is ever
    /// fabricated here — the token must be the one the watch page or a prior
    /// continuation response carried.
    pub async fn fetch_related_continuation(
        &self,
        token: &str,
    ) -> Result<GuestRelatedPage, AppError> {
        if token.is_empty() || token.len() > 4096 {
            return Err(AppError::Parse("invalid related continuation token".into()));
        }
        let page = self.discover_related(token).await?;
        Ok(GuestRelatedPage {
            entries: page.entries,
            continuation: page.continuation,
        })
    }

    /// Signed-out Home Feed Part B1: fetches related pages for a bounded set
    /// of seeds (most relevant seed first). Returns one page per seed, aligned
    /// with the input order — an empty page means that seed contributed
    /// nothing (a failed or empty watch page). The whole batch is `Err` only
    /// when every seed request failed, so partial upstream trouble degrades
    /// gracefully instead of emptying the feed.
    pub async fn fetch_related_entries_batch(
        &self,
        seeds: &[String],
    ) -> Result<Vec<GuestRelatedPage>, AppError> {
        // Hard API-side cap keeps the guest request budget bounded even if a
        // future caller passes a larger seed list.
        const MAX_GUEST_RELATED_SEEDS: usize = 4;
        let mut out = Vec::new();
        let mut ok = 0usize;
        let mut last_err: Option<AppError> = None;
        for seed in seeds.iter().take(MAX_GUEST_RELATED_SEEDS) {
            match self.fetch_related_page(seed).await {
                Ok(page) => {
                    ok += 1;
                    out.push(page);
                }
                Err(AppError::Cancelled) => return Err(AppError::Cancelled),
                Err(e) => {
                    last_err = Some(e);
                    out.push(GuestRelatedPage::default());
                }
            }
        }
        if ok == 0 {
            Err(last_err.unwrap_or_else(|| AppError::Unavailable("no related answers".into())))
        } else {
            Ok(out)
        }
    }

    #[cfg(test)]
    pub async fn fetch_captions(&self, base_url: &str) -> Result<Vec<CaptionCue>, AppError> {
        self.fetch_captions_translated(base_url, None).await
    }

    pub async fn fetch_captions_translated(
        &self,
        base_url: &str,
        tlang: Option<&str>,
    ) -> Result<Vec<CaptionCue>, AppError> {
        if !is_trusted_youtube_https_url(base_url) {
            return Err(AppError::Playback(
                "caption URL rejected (untrusted origin)".into(),
            ));
        }
        let mut url = reqwest::Url::parse(base_url)
            .map_err(|e| AppError::Playback(format!("invalid caption URL: {e}")))?;
        if !base_url.contains("fmt=") {
            url.query_pairs_mut().append_pair("fmt", "json3");
        }
        if let Some(lang) = tlang.map(str::trim).filter(|l| {
            (2..=16).contains(&l.len()) && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        }) {
            url.query_pairs_mut().append_pair("tlang", lang);
        }
        let resp = self
            .http
            .get(url)
            .header("User-Agent", WEB_UA)
            .timeout(TIMEOUT)
            .send()
            .await
            .map_err(|e| AppError::from_reqwest("caption", e))?
            .error_for_status()
            .map_err(|e| AppError::from_reqwest("caption", e))?;
        let json = read_bounded_json(resp, "caption", MAX_CAPTION_JSON).await?;
        Ok(parse_json3_cues(&json))
    }
}

fn extract_channel_avatar(resp: &Value) -> Option<String> {
    resp.pointer("/metadata/channelMetadataRenderer/avatar/thumbnails/0/url")
        .or_else(|| resp.pointer("/header/c4TabbedHeaderRenderer/avatar/thumbnails/0/url"))
        .or_else(|| {
            resp.pointer(
                "/header/pageHeaderRenderer/content/pageHeaderViewModel/image/decoratedAvatarViewModel/avatar/avatarViewModel/image/sources/0/url",
            )
        })
        .and_then(Value::as_str)
        .and_then(super::links::sanitize_image_url)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;
    use crate::api::FeedEntry;

    /// Browsing identities: with a connected account, every anonymous
    /// browsing scope (`Local(profile)`, `Private`) keeps requests free of
    /// the account's credentials while the account scope stays fully
    /// credentialed — and per-profile visitor slots never leak across
    /// identities (verified against a loopback mock that captures the raw
    /// request bytes).
    #[test]
    fn browsing_scope_local_requests_stay_anonymous_and_isolated() {
        use std::sync::Mutex as SyncMutex;

        fn find_subsequence(haystack: &[u8], needle: &[u8]) -> Option<usize> {
            haystack.windows(needle.len()).position(|w| w == needle)
        }

        let rt = tokio::runtime::Runtime::new().unwrap();
        struct Captured {
            raw: String,
            body: String,
        }
        let captured: std::sync::Arc<SyncMutex<Vec<Captured>>> = std::sync::Arc::default();
        let visitor_for: std::sync::Arc<SyncMutex<&'static str>> =
            std::sync::Arc::new(SyncMutex::new("V7"));

        let (base_url, task) = rt.block_on(async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let captured = std::sync::Arc::clone(&captured);
            let visitor_for = std::sync::Arc::clone(&visitor_for);
            let task = tokio::spawn(async move {
                for _ in 0..8 {
                    let Ok((mut sock, _)) = listener.accept().await else {
                        break;
                    };
                    let captured = std::sync::Arc::clone(&captured);
                    let visitor_for = std::sync::Arc::clone(&visitor_for);
                    tokio::spawn(async move {
                        // Read the full request (headers + Content-Length body).
                        let mut buf = Vec::new();
                        let mut tmp = [0u8; 4096];
                        let mut header_end = None;
                        loop {
                            let n = sock.read(&mut tmp).await.unwrap_or(0);
                            if n == 0 {
                                break;
                            }
                            buf.extend_from_slice(&tmp[..n]);
                            if header_end.is_none()
                                && let Some(pos) = find_subsequence(&buf, b"\r\n\r\n")
                            {
                                header_end = Some(pos);
                            }
                            if let Some(he) = header_end {
                                let headers = String::from_utf8_lossy(&buf[..he]).to_string();
                                let len = headers
                                    .lines()
                                    .find_map(|l| l.strip_prefix("content-length:"))
                                    .and_then(|v| v.trim().parse::<usize>().ok())
                                    .unwrap_or(0);
                                if buf.len() >= he + 4 + len {
                                    break;
                                }
                            }
                        }
                        let he = header_end.unwrap_or(buf.len());
                        let raw = String::from_utf8_lossy(&buf[..he]).to_ascii_lowercase();
                        let body = String::from_utf8_lossy(&buf[he + 4..]).to_string();
                        captured.lock().unwrap().push(Captured { raw, body });
                        let vis = *visitor_for.lock().unwrap();
                        let reply = format!(
                            "{{\"responseContext\":{{\"visitorData\":\"{vis}\"}}}}"
                        );
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            reply.len()
                        );
                        let _ = sock.write_all(resp.as_bytes()).await;
                        let _ = sock.write_all(reply.as_bytes()).await;
                    });
                }
            });
            (format!("http://{addr}"), task)
        });

        let sess = Session::new("SAPISID=s1; SIDCC=orig".into(), Some("@alice".into()));
        let api = Arc::new(InnerTubeSession::with_base_url(base_url, Some(sess)));

        // 1. Local(profile 7): anonymous — no Authorization, only the consent
        //    cookie, no visitor on the very first request.
        let e1 = api.set_browsing_scope(BrowsingScope::Local(7));
        rt.block_on(api.post_web("browse", json!({"browseId": "X"})))
            .unwrap();
        assert_eq!(api.epoch(), e1);
        let reqs = captured.lock().unwrap();
        assert_eq!(reqs.len(), 1);
        assert!(
            !reqs[0].raw.contains("authorization:"),
            "local browsing must never carry account credentials"
        );
        assert!(
            reqs[0].raw.contains("cookie: socs=caisaiad"),
            "local browsing carries only the consent cookie"
        );
        assert!(
            !reqs[0].body.contains("visitorData"),
            "no visitor exists before the first response"
        );
        drop(reqs);

        // 2. Same profile again: the response's genuine visitor is
        //    remembered for that profile and carried on its next request.
        rt.block_on(api.post_web("browse", json!({"browseId": "X"})))
            .unwrap();
        assert_eq!(
            api.anon_visitor_for_profile(7).as_deref(),
            Some("V7"),
            "the response's visitor is remembered in profile 7's own slot"
        );
        assert_eq!(
            api.anon_visitor_for_profile(8),
            None,
            "another profile's slot stays untouched"
        );
        let reqs = captured.lock().unwrap();
        assert_eq!(reqs.len(), 2);
        assert!(
            reqs[1].body.contains("V7"),
            "the profile's own visitor is reused for its requests"
        );
        assert!(!reqs[1].raw.contains("authorization:"));
        drop(reqs);

        // 3. A different local profile: its own isolated slot — never
        //    profile 7's visitor, never credentials. The first request
        //    carries no visitor (the slot starts empty); the response's
        //    V8 is remembered and the profile's next request carries it.
        api.set_browsing_scope(BrowsingScope::Local(8));
        *visitor_for.lock().unwrap() = "V8";
        rt.block_on(api.post_web("browse", json!({"browseId": "X"})))
            .unwrap();
        let reqs = captured.lock().unwrap();
        assert_eq!(reqs.len(), 3);
        assert!(
            !reqs[2].body.contains("V7"),
            "another profile's visitor never leaks across identities"
        );
        drop(reqs);
        rt.block_on(api.post_web("browse", json!({"browseId": "X"})))
            .unwrap();
        let reqs = captured.lock().unwrap();
        assert_eq!(reqs.len(), 4);
        assert!(
            reqs[3].body.contains("V8"),
            "the new profile learns its own visitor"
        );
        assert!(!reqs[3].raw.contains("authorization:"));
        drop(reqs);

        // 4. Private session: fully stateless anonymous requests — even a
        //    visitor the response carries is never reused by a later one.
        api.set_browsing_scope(BrowsingScope::Private);
        *visitor_for.lock().unwrap() = "VPRIVATE";
        rt.block_on(api.post_web("browse", json!({"browseId": "X"})))
            .unwrap();
        rt.block_on(api.post_web("browse", json!({"browseId": "X"})))
            .unwrap();
        let reqs = captured.lock().unwrap();
        assert_eq!(reqs.len(), 6);
        assert!(!reqs[4].raw.contains("authorization:"));
        assert!(
            !reqs[4].body.contains("visitorData"),
            "private sessions never carry a stored visitor"
        );
        assert!(
            !reqs[5].body.contains("VPRIVATE"),
            "a private response's visitor is never persisted or reused"
        );
        drop(reqs);

        // 5. Account scope: the connected session's credentials return
        //    (Authorization header + account cookies), and the visitor cache
        //    the anonymous scopes held was wiped on every scope change.
        *visitor_for.lock().unwrap() = "VACC";
        api.set_browsing_scope(BrowsingScope::Account);
        rt.block_on(api.post_web("browse", json!({"browseId": "X"})))
            .unwrap();
        let reqs = captured.lock().unwrap();
        assert_eq!(reqs.len(), 7);
        assert!(
            reqs[6].raw.contains("authorization:"),
            "account browsing is authenticated"
        );
        assert!(
            reqs[6].raw.contains("sapisid"),
            "account browsing carries the session cookies"
        );
        assert!(
            !reqs[6].body.contains("V7")
                && !reqs[6].body.contains("V8")
                && !reqs[6].body.contains("VPRIVATE"),
            "a scope change wipes the previous identities' visitors"
        );
        drop(reqs);
        task.abort();
    }

    #[test]
    fn stale_set_cookie_after_sign_out_cannot_resurrect_account_or_visitor() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let (base_url, task) = rt.block_on(async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let task = tokio::spawn(async move {
                if let Ok((mut sock, _)) = listener.accept().await {
                    let mut buf = [0u8; 4096];
                    let _ = sock.read(&mut buf).await;
                    tokio::time::sleep(Duration::from_millis(80)).await;
                    let body = br#"{"responseContext":{"visitorData":"STALE_VISITOR"}}"#;
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nSet-Cookie: SIDCC=hijacked_cookie; Path=/; Domain=.youtube.com\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                    let _ = sock.write_all(body).await;
                }
            });
            (format!("http://{addr}"), task)
        });

        let sess = Session::new("SAPISID=s1; SIDCC=orig".into(), Some("@alice".into()));
        let api = Arc::new(InnerTubeSession::with_base_url(base_url, Some(sess)));
        let api_bg = Arc::clone(&api);

        let res = rt.block_on(async {
            let h = tokio::spawn(async move { api_bg.post_web("browse", json!({})).await });
            tokio::time::sleep(Duration::from_millis(20)).await;
            // Sign out while request is in flight.
            api.set_account(None);
            h.await.unwrap()
        });

        assert_eq!(res, Err(AppError::Cancelled));
        assert!(api.account().is_none());
        assert_eq!(api.remember_visitor(&json!({})), "");
        task.abort();
    }

    #[test]
    fn concurrent_set_cookie_rotations_preserve_both_cookies() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let (base_url, task) = rt.block_on(async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let task = tokio::spawn(async move {
                for n in 0..2 {
                    let Ok((mut sock, _)) = listener.accept().await else {
                        break;
                    };
                    tokio::spawn(async move {
                        let mut buf = [0u8; 4096];
                        let _ = sock.read(&mut buf).await;
                        let cookie_hdr = if n == 0 {
                            "Set-Cookie: SIDCC=new_sidcc; Path=/; Domain=.youtube.com"
                        } else {
                            "Set-Cookie: PREF=new_pref; Path=/; Domain=.youtube.com"
                        };
                        let body = br#"{"responseContext":{"visitorData":"VIS_OK"}}"#;
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n{cookie_hdr}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        let _ = sock.write_all(resp.as_bytes()).await;
                        let _ = sock.write_all(body).await;
                    });
                }
            });
            (format!("http://{addr}"), task)
        });

        let sess = Session::new("SAPISID=s1; SIDCC=old; PREF=oldp".into(), None);
        // Set explicit stale vault_epoch 0 so test never writes host credential store.
        let api = Arc::new(InnerTubeSession::with_base_url(base_url, Some(sess)));
        let _ = api.set_account_with_vault_epoch(api.account(), 0);
        let a1 = Arc::clone(&api);
        let a2 = Arc::clone(&api);
        let (r1, r2) = rt.block_on(async {
            tokio::join!(
                a1.post_web("browse", json!({})),
                a2.post_web("next", json!({}))
            )
        });
        assert!(r1.is_ok());
        assert!(r2.is_ok());
        let final_sess = api.account().unwrap();
        assert_eq!(final_sess.get_cookie("SIDCC"), Some("new_sidcc"));
        assert_eq!(final_sess.get_cookie("PREF"), Some("new_pref"));
        task.abort();
    }

    #[test]
    fn untrusted_caption_origin_is_rejected() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let api = InnerTubeSession::new(None);
        let err = rt
            .block_on(api.fetch_captions("http://127.0.0.1:8080/timedtext"))
            .unwrap_err();
        assert!(matches!(err, AppError::Playback(_)));
        assert!(!is_trusted_youtube_https_url(
            "https://evil.example@www.youtube.com/api/timedtext"
        ));
        assert!(!is_trusted_youtube_https_url(
            "https://notyoutube.com/api/timedtext"
        ));
    }

    #[test]
    fn post_web_blocks_cross_origin_redirect_without_leaking_auth() {
        use std::sync::atomic::AtomicUsize;

        let rt = tokio::runtime::Runtime::new().unwrap();
        let target_hits = Arc::new(AtomicUsize::new(0));
        let target_hits_srv = Arc::clone(&target_hits);

        let (trap_url, trap_srv) = rt.block_on(async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let task = tokio::spawn(async move {
                while let Ok((mut sock, _)) = listener.accept().await {
                    let mut buf = [0u8; 4096];
                    let _ = sock.read(&mut buf).await;
                    target_hits_srv.fetch_add(1, Ordering::Relaxed);
                    let _ = sock
                        .write_all(
                            b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}",
                        )
                        .await;
                }
            });
            (format!("http://{addr}/steal"), task)
        });

        let trap_for_redir = trap_url.clone();
        let (base_url, redir_srv) = rt.block_on(async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let task = tokio::spawn(async move {
                if let Ok((mut sock, _)) = listener.accept().await {
                    let mut buf = [0u8; 4096];
                    let _ = sock.read(&mut buf).await;
                    let resp = format!(
                        "HTTP/1.1 307 Temporary Redirect\r\nLocation: {trap_for_redir}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                }
            });
            (format!("http://{addr}"), task)
        });

        let sess = Session::new("SAPISID=secret_sapisid".into(), Some("@alice".into()));
        let api = InnerTubeSession::with_base_url(base_url, Some(sess));
        let err = rt.block_on(api.post_web("browse", json!({}))).unwrap_err();
        assert!(matches!(err, AppError::Network(_)));
        assert_eq!(target_hits.load(Ordering::Relaxed), 0);
        trap_srv.abort();
        redir_srv.abort();
    }

    #[test]
    fn extract_channel_avatar_supports_metadata_legacy_and_page_header_shapes() {
        let meta = json!({
            "metadata": {
                "channelMetadataRenderer": {
                    "avatar": { "thumbnails": [{ "url": "https://yt3.googleusercontent.com/meta.jpg" }] }
                }
            }
        });
        assert_eq!(
            extract_channel_avatar(&meta).as_deref(),
            Some("https://yt3.googleusercontent.com/meta.jpg")
        );

        let legacy = json!({
            "header": {
                "c4TabbedHeaderRenderer": {
                    "avatar": { "thumbnails": [{ "url": "//yt3.googleusercontent.com/legacy.jpg" }] }
                }
            }
        });
        assert_eq!(
            extract_channel_avatar(&legacy).as_deref(),
            Some("https://yt3.googleusercontent.com/legacy.jpg")
        );

        let page_vm = json!({
            "header": {
                "pageHeaderRenderer": {
                    "content": {
                        "pageHeaderViewModel": {
                            "image": {
                                "decoratedAvatarViewModel": {
                                    "avatar": {
                                        "avatarViewModel": {
                                            "image": { "sources": [{ "url": "https://yt3.googleusercontent.com/vm.jpg" }] }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        });
        assert_eq!(
            extract_channel_avatar(&page_vm).as_deref(),
            Some("https://yt3.googleusercontent.com/vm.jpg")
        );

        assert_eq!(extract_channel_avatar(&json!({})), None);
    }

    /// FP4.6C: one-shot loopback origin answering every request with the given
    /// JSON body (used for `fetch_channel_subscription` round-trips).
    async fn serve_body(body: &'static str) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let mut buf = [0u8; 4096];
                let _ = sock.read(&mut buf).await;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        });
        format!("http://{addr}")
    }

    const CID: &str = "UCSMOQeBJ2RAnuFungnQOxLg";
    const SUB_BODY: &str = r#"{"responseContext":{"serviceTrackingParams":[{"params":[{"key":"logged_in","value":"1"}]}]},"header":{"c4TabbedHeaderRenderer":{"title":"Blender","subscribeButton":{"subscribeButtonRenderer":{"subscribed":true,"channelId":"UCSMOQeBJ2RAnuFungnQOxLg","enabled":true}}}}}"#;
    const LOGGED_OUT_BODY: &str = r#"{"responseContext":{"serviceTrackingParams":[{"params":[{"key":"logged_in","value":"0"}]}]},"header":{"c4TabbedHeaderRenderer":{"subscribeButton":{"subscribeButtonRenderer":{"subscribed":false,"channelId":"UCSMOQeBJ2RAnuFungnQOxLg"}}}}}"#;

    #[test]
    fn fetch_channel_subscription_requires_account() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let api = InnerTubeSession::new(None);
        let err = rt
            .block_on(api.fetch_channel_subscription(CID))
            .unwrap_err();
        assert!(matches!(err, AppError::Auth(_)), "got {err:?}");
    }

    #[test]
    fn fetch_channel_subscription_rejects_invalid_channel_id() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let sess = Session::new("SAPISID=s1; SIDCC=orig".into(), None);
        let api = InnerTubeSession::with_base_url("http://127.0.0.1:1".into(), Some(sess));
        let _ = api.set_account_with_vault_epoch(api.account(), 0);
        let err = rt
            .block_on(api.fetch_channel_subscription("@handle"))
            .unwrap_err();
        assert!(matches!(err, AppError::Parse(_)), "got {err:?}");
    }

    #[test]
    fn fetch_channel_subscription_round_trips_verified_state() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let base = rt.block_on(serve_body(SUB_BODY));
        let sess = Session::new("SAPISID=s1; SIDCC=orig".into(), None);
        let api = InnerTubeSession::with_base_url(base, Some(sess));
        let _ = api.set_account_with_vault_epoch(api.account(), 0);
        assert_eq!(
            rt.block_on(api.fetch_channel_subscription(CID)),
            Ok(Some(true))
        );
    }

    #[test]
    fn fetch_channel_subscription_is_unknown_when_answered_signed_out() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let base = rt.block_on(serve_body(LOGGED_OUT_BODY));
        let sess = Session::new("SAPISID=s1; SIDCC=orig".into(), None);
        let api = InnerTubeSession::with_base_url(base, Some(sess));
        let _ = api.set_account_with_vault_epoch(api.account(), 0);
        // Signed-out answers still ship a subscribe button renderer (verified live);
        // it must never be mistaken for the account's state.
        assert_eq!(
            rt.block_on(api.fetch_channel_subscription(CID)),
            Ok(None),
            "a signed-out answer must map to Unknown, not a fabricated state"
        );
    }

    /// Signed-out Home Feed Part A: loopback server that captures the full raw
    /// InnerTube request (headers + JSON body) and answers `{}`.
    async fn serve_capture(captured: Arc<std::sync::Mutex<Vec<u8>>>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            if let Ok((mut sock, _)) = listener.accept().await {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                // Read until the headers and the Content-Length body are present.
                loop {
                    let header_end = buf.windows(4).position(|w| w == b"\r\n\r\n").map(|p| p + 4);
                    let complete = header_end.and_then(|h| {
                        let headers = String::from_utf8_lossy(&buf[..h]).to_ascii_uppercase();
                        headers
                            .lines()
                            .find_map(|l| {
                                let (k, v) = l.split_once(": ")?;
                                (k == "CONTENT-LENGTH").then(|| v.trim().parse::<usize>().ok())
                            })
                            .flatten()
                            .map(|cl| buf.len() >= h + cl)
                    });
                    if complete == Some(true) {
                        break;
                    }
                    let n = match sock.read(&mut chunk).await {
                        Ok(0) | Err(_) => break,
                        Ok(n) => n,
                    };
                    buf.extend_from_slice(&chunk[..n]);
                }
                *captured.lock().unwrap() = buf.clone();
                let resp = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}";
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        });
        format!("http://{addr}")
    }

    fn captured_gl(raw: &[u8]) -> String {
        let body = raw
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .map(|p| &raw[p + 4..])
            .expect("captured request has a body");
        serde_json::from_slice::<Value>(body)
            .expect("captured request body is JSON")
            .pointer("/context/client/gl")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    }

    #[test]
    fn signed_out_post_web_carries_configured_content_region() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let captured: Arc<std::sync::Mutex<Vec<u8>>> = Arc::default();
        let base = rt.block_on(serve_capture(Arc::clone(&captured)));
        let api = InnerTubeSession::with_base_url(base, None);
        assert_eq!(api.content_region(), "US");
        api.set_content_region("in"); // validated + case-normalized
        assert_eq!(api.content_region(), "IN");
        rt.block_on(api.post_web("browse", json!({"browseId": "FEwhat_to_watch"})))
            .unwrap();
        assert_eq!(
            captured_gl(&captured.lock().unwrap()),
            "IN",
            "signed-out discovery requests must use the configured region"
        );
    }

    #[test]
    fn signed_in_post_web_keeps_fixed_us_region_and_invalid_region_falls_back() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let captured: Arc<std::sync::Mutex<Vec<u8>>> = Arc::default();
        let base = rt.block_on(serve_capture(Arc::clone(&captured)));
        let sess = Session::new("SAPISID=s1; SIDCC=orig".into(), None);
        let api = InnerTubeSession::with_base_url(base, Some(sess));
        let _ = api.set_account_with_vault_epoch(api.account(), 0);
        api.set_content_region("IN");
        rt.block_on(api.post_web("browse", json!({}))).unwrap();
        assert_eq!(
            captured_gl(&captured.lock().unwrap()),
            "US",
            "signed-in requests keep the previous fixed gl=US behaviour"
        );

        // An invalid stored region never reaches the wire; it falls back to US.
        let captured2: Arc<std::sync::Mutex<Vec<u8>>> = Arc::default();
        let base2 = rt.block_on(serve_capture(Arc::clone(&captured2)));
        let api2 = InnerTubeSession::with_base_url(base2, None);
        api2.set_content_region("XX"); // unassigned -> safe fallback
        assert_eq!(api2.content_region(), "US");
        rt.block_on(api2.post_web("search", json!({"query": "rust"})))
            .unwrap();
        assert_eq!(captured_gl(&captured2.lock().unwrap()), "US");
    }

    /// Dedicated Shorts feed (private sessions): the anonymous request path
    /// never carries the signed-in session's authorization headers, ignores
    /// the cached visitor data, and keeps the configured content region —
    /// isolated anonymous requests only.
    #[test]
    fn post_web_anonymous_never_leaks_signed_in_credentials_and_keeps_region() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let captured: Arc<std::sync::Mutex<Vec<u8>>> = Arc::default();
        let base = rt.block_on(serve_capture(Arc::clone(&captured)));
        let sess = Session::new("SAPISID=s1; SIDCC=orig".into(), None);
        let api = InnerTubeSession::with_base_url(base, Some(sess));
        let _ = api.set_account_with_vault_epoch(api.account(), 0);
        api.set_content_region("IN");
        // Pre-arm the visitor cache the way a prior authenticated call would.
        api.remember_visitor(&json!({"responseContext": {"visitorData": "CgsTESTVISITOR"}}));
        rt.block_on(api.post_web_anonymous(
            "reel/reel_watch_sequence",
            json!({"sequenceParams": "KgIYBVAZaAA="}),
        ))
        .unwrap();
        let raw = captured.lock().unwrap().clone();
        let text = String::from_utf8_lossy(&raw).to_ascii_uppercase();
        let headers = &text[..text.find("\r\n\r\n").unwrap_or(text.len())];
        assert!(
            !headers.contains("AUTHORIZATION"),
            "anonymous requests must not carry the account's authorization header"
        );
        assert!(
            !headers.contains("SAPISID"),
            "anonymous requests must not carry the account's cookies"
        );
        assert_eq!(
            captured_gl(&raw),
            "IN",
            "anonymous requests still respect the configured content region"
        );
        // The anonymous context never attaches the cached visitor data.
        let body = &raw[raw
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .map(|p| p + 4)
            .expect("captured request has a body")..];
        let parsed: Value = serde_json::from_slice(body).expect("anonymous body is JSON");
        assert!(
            parsed.pointer("/context/client/visitorData").is_none(),
            "the anonymous path never reuses the account's visitor data"
        );
    }

    /// Signed-out Home Feed Part B1: loopback watch-page server. Every request
    /// path is recorded; a `next` request for the seed `seed0000bad` is
    /// answered with HTTP 500 (a failed seed), every other seed gets a
    /// genuine watch page whose related column carries one lockup video and
    /// one Shorts shelf.
    async fn serve_guest_related(paths: Arc<std::sync::Mutex<Vec<String>>>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 8192];
                let mut path = String::new();
                let mut body: Vec<u8> = Vec::new();
                loop {
                    let header_end = buf.windows(4).position(|w| w == b"\r\n\r\n").map(|p| p + 4);
                    let complete = header_end.and_then(|h| {
                        let head = String::from_utf8_lossy(&buf[..h]).to_string();
                        if path.is_empty() {
                            path = head
                                .lines()
                                .next()
                                .and_then(|l| l.split_whitespace().nth(1))
                                .unwrap_or_default()
                                .to_owned();
                        }
                        head.lines()
                            .find_map(|l| {
                                let (k, v) = l.split_once(": ")?;
                                (k.eq_ignore_ascii_case("Content-Length"))
                                    .then(|| v.trim().parse::<usize>().ok())
                            })
                            .flatten()
                            .map(|cl| buf.len() >= h + cl)
                    });
                    if complete == Some(true) {
                        body = header_end.map(|h| buf[h..].to_vec()).unwrap_or_default();
                        break;
                    }
                    let n = match sock.read(&mut chunk).await {
                        Ok(0) | Err(_) => break,
                        Ok(n) => n,
                    };
                    buf.extend_from_slice(&chunk[..n]);
                }
                paths.lock().unwrap().push(path.clone());
                let req_video = serde_json::from_slice::<Value>(&body)
                    .ok()
                    .and_then(|v| v["videoId"].as_str().map(str::to_owned));
                let resp = if req_video.as_deref() == Some("seed0000bad") {
                    "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned()
                } else {
                    let related = json!({
                        "contents": {"twoColumnWatchNextResults": {"secondaryResults": {"secondaryResults": {
                            "contents": [
                                {"lockupViewModel": {
                                    "contentId": "rel00000001",
                                    "contentType": "LOCKUP_CONTENT_TYPE_VIDEO",
                                    "metadata": {"lockupMetadataViewModel": {
                                        "title": {"content": "Related One"}
                                    }},
                                    "contentImage": {"thumbnailViewModel": {"image": {"sources": [
                                        {"url": "https://i.ytimg.com/vi/hq.jpg", "width": 360}
                                    ]}}}
                                }},
                                {"reelShelfRenderer": {"title": {"simpleText": "Shorts"}, "items": [
                                    {"shortsLockupViewModel": {
                                        "onTap": {"innertubeCommand": {"reelWatchEndpoint": {"videoId": "short000001"}}},
                                        "overlayMetadata": {
                                            "primaryText": {"content": "A short"},
                                            "secondaryText": {"content": "1M views"}
                                        },
                                        "thumbnail": {"sources": [
                                            {"url": "https://i.ytimg.com/vi/vertical.jpg", "width": 360}
                                        ]}
                                    }}
                                ]}}
                            ]
                        }}}}
                    });
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{related}",
                        related.to_string().len()
                    )
                };
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        });
        format!("http://{addr}")
    }

    #[test]
    fn fetch_related_entries_batch_uses_next_metadata_only_and_degrades_gracefully() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let paths: Arc<std::sync::Mutex<Vec<String>>> = Arc::default();
        let base = rt.block_on(serve_guest_related(Arc::clone(&paths)));
        let api = InnerTubeSession::with_base_url(base, None);

        // Two healthy seeds: one page per seed, aligned with the seed order,
        // each carrying the genuine typed entries (video + Shorts shelf) and
        // no continuation (the loopback watch page advertises none).
        let out =
            rt.block_on(api.fetch_related_entries_batch(&[
                "seed0000001".to_owned(),
                "seed0000002".to_owned(),
            ]))
            .expect("batch with healthy seeds");
        assert_eq!(out.len(), 2, "one answer per seed, aligned with input");
        for (idx, page) in out.iter().enumerate() {
            assert_eq!(page.entries.len(), 2, "seed {idx} kept its two entries");
            assert!(matches!(page.entries[0], FeedEntry::Video(_)));
            assert!(matches!(page.entries[1], FeedEntry::ShortsShelf(_)));
            assert!(
                page.continuation.is_none(),
                "no upstream continuation on this watch page"
            );
        }

        // A failed seed degrades gracefully: the healthy seed still answers,
        // the failed one contributes an empty list — the batch stays Ok.
        let out =
            rt.block_on(api.fetch_related_entries_batch(&[
                "seed0000bad".to_owned(),
                "seed0000001".to_owned(),
            ]))
            .expect("partial failure stays Ok");
        assert_eq!(out.len(), 2);
        assert!(
            out[0].entries.is_empty(),
            "the failed seed contributed nothing"
        );
        assert_eq!(out[1].entries.len(), 2);

        // Every request hit the watch-page `next` metadata endpoint — the
        // playback stream resolver (`player`) is never invoked.
        let seen = paths.lock().unwrap().clone();
        assert!(!seen.is_empty());
        assert!(
            seen.iter().all(|p| p.contains("/youtubei/v1/next")),
            "only next requests were made: {seen:?}"
        );

        // Every seed failed: the whole batch is an honest error.
        let err =
            rt.block_on(api.fetch_related_entries_batch(&[
                "seed0000bad".to_owned(),
                "seed0000bad".to_owned(),
            ]))
            .unwrap_err();
        assert!(
            matches!(err, AppError::Network(_) | AppError::Unavailable(_)),
            "got {err:?}"
        );

        // Invalid seed ids never reach the network.
        let paths_before = paths.lock().unwrap().len();
        let err = rt
            .block_on(api.fetch_related_entries_batch(&["not-a-video-id".to_owned()]))
            .unwrap_err();
        assert!(matches!(err, AppError::Parse(_)), "got {err:?}");
        assert_eq!(
            paths.lock().unwrap().len(),
            paths_before,
            "no request was made for an invalid seed id"
        );
    }
}
