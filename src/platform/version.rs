use std::cmp::Ordering;
use std::fmt;

use crate::storage::schema::LIBRARY_SCHEMA_VERSION;

pub const APP_NAME: &str = env!("CARGO_PKG_NAME");
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const APP_AUMID: &str = "yt-rs.Desktop";
pub const BUILD_COMMIT: &str = env!("YT_BUILD_COMMIT");
pub const BUILD_PROFILE: &str = env!("YT_BUILD_PROFILE");
pub const BUILD_TARGET: &str = env!("YT_BUILD_TARGET");
pub const RELEASE_CHANNEL: &str = env!("YT_RELEASE_CHANNEL");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuildInfo {
    pub name: &'static str,
    pub version: &'static str,
    pub commit: &'static str,
    pub profile: &'static str,
    pub target: &'static str,
    pub channel: &'static str,
    pub aumid: &'static str,
    pub schema_version: i32,
}

impl BuildInfo {
    pub const fn current() -> Self {
        Self {
            name: APP_NAME,
            version: APP_VERSION,
            commit: BUILD_COMMIT,
            profile: BUILD_PROFILE,
            target: BUILD_TARGET,
            channel: RELEASE_CHANNEL,
            aumid: APP_AUMID,
            schema_version: LIBRARY_SCHEMA_VERSION,
        }
    }

    pub fn version_line(self) -> String {
        format!(
            "{} {} ({}, commit {}, {}, {})",
            self.name, self.version, self.channel, self.commit, self.profile, self.target
        )
    }

    pub fn about_summary(self) -> String {
        format!(
            "{} v{} [{}] • commit {} • {} • {} • DB schema v{}",
            self.name,
            self.version,
            self.channel,
            self.commit,
            self.profile,
            self.target,
            self.schema_version
        )
    }
}

/// Strict semantic version supporting `major.minor.patch[-prerelease]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub prerelease: Option<String>,
}

impl SemVer {
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim().strip_prefix('v').unwrap_or(raw.trim());
        if trimmed.is_empty() || trimmed.len() > 64 || trimmed.chars().any(char::is_control) {
            return None;
        }
        let core_and_pre = trimmed.split('+').next()?;
        let (core, pre) = match core_and_pre.split_once('-') {
            Some((c, p)) => {
                if p.is_empty()
                    || !p
                        .chars()
                        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-'))
                {
                    return None;
                }
                (c, Some(p.to_owned()))
            }
            None => (core_and_pre, None),
        };
        let mut parts = core.split('.');
        let major = parts.next()?.parse::<u64>().ok()?;
        let minor = parts.next()?.parse::<u64>().ok()?;
        let patch = parts.next()?.parse::<u64>().ok()?;
        if parts.next().is_some() {
            return None;
        }
        Some(Self {
            major,
            minor,
            patch,
            prerelease: pre,
        })
    }

    pub fn is_prerelease(&self) -> bool {
        self.prerelease.is_some()
    }
}

impl fmt::Display for SemVer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.prerelease {
            Some(pre) => write!(f, "{}.{}.{}-{pre}", self.major, self.minor, self.patch),
            None => write!(f, "{}.{}.{}", self.major, self.minor, self.patch),
        }
    }
}

impl Ord for SemVer {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (&self.prerelease, &other.prerelease) {
                (None, None) => Ordering::Equal,
                (None, Some(_)) => Ordering::Greater,
                (Some(_), None) => Ordering::Less,
                (Some(a), Some(b)) => compare_prerelease(a, b),
            })
    }
}

impl PartialOrd for SemVer {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn compare_prerelease(a: &str, b: &str) -> Ordering {
    let mut ia = a.split('.');
    let mut ib = b.split('.');
    loop {
        match (ia.next(), ib.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(sa), Some(sb)) => {
                let ord = match (sa.parse::<u64>(), sb.parse::<u64>()) {
                    (Ok(na), Ok(nb)) => na.cmp(&nb),
                    (Ok(_), Err(_)) => Ordering::Less,
                    (Err(_), Ok(_)) => Ordering::Greater,
                    (Err(_), Err(_)) => sa.cmp(sb),
                };
                if ord != Ordering::Equal {
                    return ord;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_orders_semantic_versions() {
        let v010_a1 = SemVer::parse("0.1.0-alpha.1").unwrap();
        let v010_a2 = SemVer::parse("0.1.0-alpha.2").unwrap();
        let v010_b1 = SemVer::parse("v0.1.0-beta.1").unwrap();
        let v010_rc1 = SemVer::parse("0.1.0-rc.1").unwrap();
        let v010 = SemVer::parse("0.1.0").unwrap();
        let v011 = SemVer::parse("0.1.1+build.42").unwrap();

        assert!(v010_a1 < v010_a2);
        assert!(v010_a2 < v010_b1);
        assert!(v010_b1 < v010_rc1);
        assert!(v010_rc1 < v010);
        assert!(v010 < v011);
        assert!(v010_a1.is_prerelease());
        assert!(!v010.is_prerelease());
        assert_eq!(SemVer::parse("not-a-version"), None);
        assert_eq!(SemVer::parse("1.2"), None);
        assert_eq!(SemVer::parse("1.2.3.4"), None);
    }

    #[test]
    fn build_info_uses_cargo_pkg_version() {
        let info = BuildInfo::current();
        assert_eq!(info.name, "yt-rs");
        assert_eq!(info.version, env!("CARGO_PKG_VERSION"));
        assert!(SemVer::parse(info.version).is_some());
        assert!(info.version_line().contains(info.version));
    }
}
