use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::AppError;
use crate::platform;

pub const GLOBAL_CONFIG_VERSION: u32 = 1;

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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GlobalConfig {
    pub version: u32,
    pub active_profile_id: i64,
    pub window: WindowGeometry,
    pub sidebar_visible: bool,
    pub backup_retention: usize,
    pub auto_backup_on_migration: bool,
    pub disk_thumb_budget_mb: u64,
    pub meta_cache_enabled: bool,
    pub auto_offline_fallback: bool,
}

impl Default for GlobalConfig {
    fn default() -> Self {
        Self {
            version: GLOBAL_CONFIG_VERSION,
            active_profile_id: 1,
            window: WindowGeometry::default(),
            sidebar_visible: true,
            backup_retention: 5,
            auto_backup_on_migration: true,
            disk_thumb_budget_mb: 64,
            meta_cache_enabled: true,
            auto_offline_fallback: true,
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
            ..Default::default()
        };
        cfg = cfg.sanitized();
        assert_eq!(cfg.active_profile_id, 1);
        assert_eq!(cfg.window.width, 1240.0);
        assert_eq!(cfg.window.height, 760.0);
        assert!(cfg.window.x.is_none());
        assert_eq!(cfg.backup_retention, 30);
        assert_eq!(cfg.disk_thumb_budget_mb, 8);

        let tmp = std::env::temp_dir().join(format!("yt-rs-cfg-{}.json", std::process::id()));
        cfg.save(&tmp).unwrap();
        let loaded = GlobalConfig::load(&tmp);
        assert!(loaded.window.maximized);
        let _ = std::fs::remove_file(&tmp);
    }
}
