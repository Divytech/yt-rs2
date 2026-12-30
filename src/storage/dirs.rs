#[cfg(test)]
use std::path::Path;
use std::path::PathBuf;

use crate::error::AppError;
use crate::platform;

/// Separated platform directories preventing caches, logs, and temporary files from mixing with
/// persistent user databases and backups.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoragePaths {
    pub data_dir: PathBuf,
    pub config_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub thumbs_dir: PathBuf,
    pub logs_dir: PathBuf,
    pub temp_dir: PathBuf,
    pub backups_dir: PathBuf,
    pub exports_dir: PathBuf,
    /// Root of the managed offline media store; per-profile subdirectories
    /// hold downloaded tracks (download manager backend).
    pub downloads_dir: PathBuf,
    pub portable: bool,
    pub portable_status: platform::PortableStatus,
}

impl StoragePaths {
    pub fn resolve() -> Self {
        let portable_status = platform::portable_status();
        let portable = matches!(portable_status, platform::PortableStatus::Active(_));
        let data_dir = platform::data_dir();
        let config_dir = platform::config_dir();
        let cache_dir = platform::cache_dir();
        Self {
            thumbs_dir: cache_dir.join("thumbs"),
            logs_dir: data_dir.join("logs"),
            temp_dir: data_dir.join("tmp"),
            backups_dir: data_dir.join("backups"),
            downloads_dir: data_dir.join("downloads"),
            exports_dir: directories::UserDirs::new()
                .filter(|_| !portable)
                .and_then(|u| u.document_dir().map(|p| p.join("yt-rs")))
                .unwrap_or_else(|| data_dir.join("exports")),
            data_dir,
            config_dir,
            cache_dir,
            portable,
            portable_status,
        }
    }

    #[cfg(test)]
    pub fn for_root(root: &Path) -> Self {
        let data_dir = root.join("data");
        let config_dir = root.join("config");
        let cache_dir = root.join("cache");
        Self {
            thumbs_dir: cache_dir.join("thumbs"),
            logs_dir: data_dir.join("logs"),
            temp_dir: data_dir.join("tmp"),
            backups_dir: data_dir.join("backups"),
            downloads_dir: data_dir.join("downloads"),
            exports_dir: root.join("exports"),
            data_dir,
            config_dir,
            cache_dir,
            portable: true,
            portable_status: platform::PortableStatus::Active(root.to_path_buf()),
        }
    }

    pub fn ensure_dirs(&self) -> Result<(), AppError> {
        for dir in [
            &self.data_dir,
            &self.config_dir,
            &self.cache_dir,
            &self.thumbs_dir,
            &self.logs_dir,
            &self.temp_dir,
            &self.backups_dir,
            &self.downloads_dir,
        ] {
            platform::create_private_dir(dir)
                .map_err(|e| AppError::Storage(format!("create dir {}: {e}", dir.display())))?;
        }
        Ok(())
    }

    pub fn library_db_path(&self) -> PathBuf {
        self.data_dir.join("library.db")
    }

    pub fn cache_db_path(&self) -> PathBuf {
        self.cache_dir.join("cache.db")
    }

    pub fn global_config_path(&self) -> PathBuf {
        self.config_dir.join("global.json")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn isolates_data_config_cache_backup_and_temp_roots() {
        let tmp = std::env::temp_dir().join(format!("yt-rs-paths-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let paths = StoragePaths::for_root(&tmp);
        paths.ensure_dirs().unwrap();
        assert_ne!(paths.data_dir, paths.config_dir);
        assert_ne!(paths.data_dir, paths.cache_dir);
        assert_ne!(
            paths.library_db_path().parent(),
            paths.cache_db_path().parent()
        );
        assert!(paths.backups_dir.starts_with(&paths.data_dir));
        assert!(paths.thumbs_dir.starts_with(&paths.cache_dir));
        assert!(paths.downloads_dir.starts_with(&paths.data_dir));
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
