use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::AppError;
use crate::platform;
use crate::platform::updater::UpdateConfig;

pub const GLOBAL_CONFIG_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CloseBehavior {
    #[default]
    Exit,
    MinimizeToTray,
    Ask,
}

impl CloseBehavior {
    pub const ALL: [Self; 3] = [Self::Exit, Self::MinimizeToTray, Self::Ask];

    pub fn label(self) -> &'static str {
        match self {
            Self::Exit => "Exit completely",
            Self::MinimizeToTray => "Minimize to system tray",
            Self::Ask => "Ask every time",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PipGeometry {
    pub width: f32,
    pub height: f32,
    pub x: Option<f32>,
    pub y: Option<f32>,
}

impl Default for PipGeometry {
    fn default() -> Self {
        Self {
            width: 480.0,
            height: 270.0,
            x: None,
            y: None,
        }
    }
}

impl PipGeometry {
    pub fn sanitized(mut self) -> Self {
        if !self.width.is_finite() || self.width < 260.0 || self.width > 1920.0 {
            self.width = 480.0;
        }
        if !self.height.is_finite() || self.height < 160.0 || self.height > 1080.0 {
            self.height = 270.0;
        }
        if let (Some(x), Some(y)) = (self.x, self.y)
            && (!x.is_finite()
                || !y.is_finite()
                || !(-4000.0..=7680.0).contains(&x)
                || !(-2000.0..=4320.0).contains(&y))
        {
            self.x = None;
            self.y = None;
        }
        self
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DesktopConfig {
    pub smtc_enabled: bool,
    pub tray_enabled: bool,
    pub close_behavior: CloseBehavior,
    pub taskbar_progress: bool,
    pub keep_display_awake: bool,
    pub pause_on_screen_lock: bool,
    pub always_on_top: bool,
    pub pip_always_on_top: bool,
    pub pip_geometry: PipGeometry,
    pub scroll_wheel_volume: bool,
    pub single_instance: bool,
    pub global_hotkeys_enabled: bool,
    pub custom_shortcuts: BTreeMap<String, String>,
    pub preferred_audio_device: String,
    pub notifications_enabled: bool,
    pub notify_new_uploads: bool,
    pub notify_live_premieres: bool,
    pub notify_background_errors: bool,
    pub launch_at_startup: bool,
    pub start_minimized: bool,
    pub protocol_registered: bool,
    pub discord_rpc_enabled: bool,
    pub reduced_motion: bool,
}

impl Default for DesktopConfig {
    fn default() -> Self {
        Self {
            smtc_enabled: true,
            tray_enabled: true,
            close_behavior: CloseBehavior::Exit,
            taskbar_progress: true,
            keep_display_awake: true,
            pause_on_screen_lock: true,
            always_on_top: false,
            pip_always_on_top: true,
            pip_geometry: PipGeometry::default(),
            scroll_wheel_volume: true,
            single_instance: true,
            global_hotkeys_enabled: false,
            custom_shortcuts: BTreeMap::new(),
            preferred_audio_device: "auto".to_owned(),
            notifications_enabled: false,
            notify_new_uploads: true,
            notify_live_premieres: true,
            notify_background_errors: true,
            launch_at_startup: false,
            start_minimized: false,
            protocol_registered: false,
            discord_rpc_enabled: false,
            reduced_motion: false,
        }
    }
}

impl DesktopConfig {
    pub fn sanitized(mut self) -> Self {
        self.pip_geometry = self.pip_geometry.sanitized();
        if self.preferred_audio_device.trim().is_empty()
            || self.preferred_audio_device.len() > 256
            || self.preferred_audio_device.chars().any(char::is_control)
        {
            self.preferred_audio_device = "auto".to_owned();
        }
        self.custom_shortcuts.retain(|k, v| {
            !k.is_empty()
                && k.len() <= 40
                && !v.is_empty()
                && v.len() <= 40
                && !k.chars().any(char::is_control)
                && !v.chars().any(char::is_control)
        });
        if !self.tray_enabled && self.close_behavior == CloseBehavior::MinimizeToTray {
            self.close_behavior = CloseBehavior::Exit;
        }
        self
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WindowGeometry {
    pub width: f32,
    pub height: f32,
    pub x: Option<f32>,
    pub y: Option<f32>,
    pub maximized: bool,
}

impl Default for WindowGeometry {
    fn default() -> Self {
        Self {
            width: 1240.0,
            height: 760.0,
            x: None,
            y: None,
            maximized: false,
        }
    }
}

impl WindowGeometry {
    /// Clamps persisted coordinates against corrupted, off-screen, or post-DPI-change values.
    pub fn sanitized(mut self) -> Self {
        if !self.width.is_finite() || self.width < 480.0 || self.width > 7680.0 {
            self.width = 1240.0;
        }
        if !self.height.is_finite() || self.height < 360.0 || self.height > 4320.0 {
            self.height = 760.0;
        }
        if let (Some(x), Some(y)) = (self.x, self.y)
            && (!x.is_finite()
                || !y.is_finite()
                || !(-4000.0..=7680.0).contains(&x)
                || !(-2000.0..=4320.0).contains(&y))
        {
            self.x = None;
            self.y = None;
        }
        self
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Scheme {
    #[default]
    System,
    Light,
    Dark,
    Black,
}

/// Browsing identities: the explicitly selected non-private browsing
/// identity, persisted across restarts so the app restores exactly what the
/// user picked (`"account"` / `"local"`). `None` is the never-touched
/// legacy default (existing configurations have no field at all): the
/// identity is then derived — the connected Google account when a session
/// is stored, the active local profile otherwise — which preserves the
/// pre-identity behaviour byte-for-byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrowsingIdentityPref {
    Account,
    Local,
}

impl BrowsingIdentityPref {
    /// The lowercase tag stored in the config file (serde `rename_all`)
    #[cfg(test)]
    pub fn tag(self) -> &'static str {
        match self {
            Self::Account => "account",
            Self::Local => "local",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GlobalConfig {
    pub version: u32,
    pub active_profile_id: i64,
    pub window: WindowGeometry,
    pub sidebar_visible: bool,
    pub mini_video: bool,
    pub appearance: Scheme,
    pub backup_retention: usize,
    pub auto_backup_on_migration: bool,
    pub disk_thumb_budget_mb: u64,
    pub meta_cache_enabled: bool,
    pub auto_offline_fallback: bool,
    pub desktop: DesktopConfig,
    pub updates: UpdateConfig,
    /// Signed-out Home Feed Part A: manual content-region override for
    /// signed-out InnerTube discovery requests, as an ISO 3166-1 alpha-2 code
    /// (`"IN"`, `"gb"`, `"UK"` …). `None` (or an invalid value) means the
    /// automatic system-country detection decides, with the safe `US` fallback
    /// when detection fails. No settings UI writes this yet — it is an
    /// advanced, config-file-level override.
    pub content_region: Option<String>,
    /// Browsing identities: the explicitly selected non-private browsing
    /// identity (`None` = never explicitly chosen — the legacy derived
    /// behaviour: connected account when a session is stored, active local
    /// profile otherwise). Private sessions are never persisted here; they
    /// only temporarily override the active identity.
    pub browsing_identity: Option<BrowsingIdentityPref>,
}

impl Default for GlobalConfig {
    fn default() -> Self {
        Self {
            version: GLOBAL_CONFIG_VERSION,
            active_profile_id: 1,
            window: WindowGeometry::default(),
            sidebar_visible: true,
            mini_video: false,
            appearance: Scheme::default(),
            backup_retention: 5,
            auto_backup_on_migration: true,
            disk_thumb_budget_mb: 64,
            meta_cache_enabled: true,
            auto_offline_fallback: true,
            desktop: DesktopConfig::default(),
            updates: UpdateConfig::default(),
            content_region: None,
            browsing_identity: None,
        }
    }
}

impl GlobalConfig {
    pub fn sanitized(mut self) -> Self {
        if self.version == 0 || self.version > GLOBAL_CONFIG_VERSION {
            self.version = GLOBAL_CONFIG_VERSION;
        }
        if self.active_profile_id <= 0 {
            self.active_profile_id = 1;
        }
        self.window = self.window.sanitized();
        self.backup_retention = self.backup_retention.clamp(1, 30);
        self.disk_thumb_budget_mb = self.disk_thumb_budget_mb.clamp(8, 512);
        self.desktop = self.desktop.sanitized();
        self.updates = self.updates.sanitized();
        // Signed-out Home Feed Part A: keep only valid assigned ISO 3166-1
        // alpha-2 overrides (normalized to canonical uppercase, `UK` folded to
        // `GB`); anything else reverts to automatic detection.
        self.content_region = self
            .content_region
            .take()
            .and_then(|r| crate::api::normalize_region(&r));
        self
    }

    pub fn load(path: &Path) -> Self {
        let Ok(bytes) = std::fs::read(path) else {
            return Self::default();
        };
        if bytes.len() > 256 * 1024 {
            return Self::default();
        }
        serde_json::from_slice::<Self>(&bytes)
            .map(Self::sanitized)
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<(), AppError> {
        let clean = self.clone().sanitized();
        let bytes = serde_json::to_vec_pretty(&clean)
            .map_err(|e| AppError::Storage(format!("serialize config: {e}")))?;
        platform::write_atomic(path, &bytes)
            .map_err(|e| AppError::Storage(format!("write config: {e}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamps_corrupt_window_geometry_and_persists_atomically() {
        let mut cfg = GlobalConfig {
            active_profile_id: -5,
            window: WindowGeometry {
                width: 99999.0,
                height: f32::NAN,
                x: Some(-50000.0),
                y: Some(200.0),
                maximized: true,
            },
            backup_retention: 999,
            disk_thumb_budget_mb: 0,
            desktop: DesktopConfig {
                tray_enabled: false,
                close_behavior: CloseBehavior::MinimizeToTray,
                pip_geometry: PipGeometry {
                    width: 10.0,
                    height: 9999.0,
                    x: Some(f32::INFINITY),
                    y: Some(20.0),
                },
                ..Default::default()
            },
            ..Default::default()
        };
        cfg = cfg.sanitized();
        assert_eq!(cfg.active_profile_id, 1);
        assert_eq!(cfg.window.width, 1240.0);
        assert_eq!(cfg.window.height, 760.0);
        assert!(cfg.window.x.is_none());
        assert_eq!(cfg.backup_retention, 30);
        assert_eq!(cfg.disk_thumb_budget_mb, 8);
        assert_eq!(cfg.desktop.close_behavior, CloseBehavior::Exit);
        assert_eq!(cfg.desktop.pip_geometry.width, 480.0);
        assert!(cfg.desktop.pip_geometry.x.is_none());

        let tmp = std::env::temp_dir().join(format!("yt-rs-cfg-{}.json", std::process::id()));
        cfg.save(&tmp).unwrap();
        let loaded = GlobalConfig::load(&tmp);
        assert!(loaded.window.maximized);
        assert!(!loaded.desktop.notifications_enabled);
        assert!(!loaded.desktop.discord_rpc_enabled);
        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn browsing_identity_pref_is_backward_compatible_and_round_trips() {
        // Legacy configs have no `browsing_identity` field at all: serde
        // defaults keep them loading as `None` (the derived legacy
        // behaviour — never an explicit selection), with every existing
        // field untouched.
        let legacy = r#"{
            "version": 1,
            "active_profile_id": 2,
            "sidebar_visible": true,
            "backup_retention": 5,
            "disk_thumb_budget_mb": 64,
            "content_region": "IN"
        }"#;
        let loaded = serde_json::from_str::<GlobalConfig>(legacy)
            .map(GlobalConfig::sanitized)
            .unwrap();
        assert_eq!(loaded.browsing_identity, None);
        assert_eq!(loaded.active_profile_id, 2);
        assert_eq!(loaded.content_region.as_deref(), Some("IN"));

        // An explicitly selected identity round-trips through the config
        // file (the stored selection survives restarts).
        for (pref, tag) in [
            (BrowsingIdentityPref::Account, "account"),
            (BrowsingIdentityPref::Local, "local"),
        ] {
            assert_eq!(pref.tag(), tag);
            let cfg = GlobalConfig {
                browsing_identity: Some(pref),
                ..Default::default()
            };
            let tmp = std::env::temp_dir().join(format!(
                "yt-rs-identity-{}-{}.json",
                tag,
                std::process::id()
            ));
            cfg.save(&tmp).unwrap();
            let restored = GlobalConfig::load(&tmp);
            assert_eq!(restored.browsing_identity, Some(pref), "tag {tag}");
            let _ = std::fs::remove_file(&tmp);
        }

        // Unknown tags (a future or hand-edited value) fail closed: the whole
        // config falls back to the sanitized default rather than guessing an
        // identity — the pre-existing load contract for malformed configs.
        let bad = r#"{
            "version": 1,
            "browsing_identity": "telepathy"
        }"#;
        assert!(serde_json::from_str::<GlobalConfig>(bad).is_err());
    }

    #[test]
    fn content_region_is_validated_and_backward_compatible() {
        // Existing configs have no `content_region` field at all: serde default
        // keeps them loading as `None` (automatic detection), profile data and
        // every other field untouched.
        let legacy = r#"{
            "version": 1,
            "active_profile_id": 3,
            "sidebar_visible": true,
            "backup_retention": 5,
            "disk_thumb_budget_mb": 64
        }"#;
        let loaded = serde_json::from_str::<GlobalConfig>(legacy)
            .map(GlobalConfig::sanitized)
            .unwrap();
        assert_eq!(loaded.content_region, None);
        assert_eq!(loaded.active_profile_id, 3);

        // Valid overrides normalize to canonical uppercase codes; the UK alias
        // folds to GB; invalid values revert to automatic (None).
        for (raw, expected) in [
            ("in", Some("IN")),
            ("UK", Some("GB")),
            ("244", None),
            ("XX", None),
            ("USA", None),
        ] {
            let cfg = GlobalConfig {
                content_region: Some(raw.to_owned()),
                ..Default::default()
            };
            assert_eq!(
                cfg.sanitized().content_region.as_deref(),
                expected,
                "override {raw:?} must sanitize to {expected:?}"
            );
        }

        // Round-trips through the config file byte-for-byte.
        let cfg = GlobalConfig {
            content_region: Some("IN".to_owned()),
            ..Default::default()
        };
        let tmp = std::env::temp_dir().join(format!("yt-rs-region-{}.json", std::process::id()));
        cfg.save(&tmp).unwrap();
        assert_eq!(
            GlobalConfig::load(&tmp).content_region.as_deref(),
            Some("IN")
        );
        let _ = std::fs::remove_file(&tmp);
    }
}
