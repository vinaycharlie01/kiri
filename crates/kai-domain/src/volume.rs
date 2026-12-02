//! Named volumes: storage that outlives containers.
//!
//! The rules here: a volume's name is safe to put in an API path; a volume
//! that a container uses is never removed, running or not (the container
//! would lose its data on next start); an *orphaned* volume (used by no
//! container) is what pruning may reclaim.

use std::fmt;

use crate::container::ContainerId;

/// A volume's name. Docker's pattern: `[a-zA-Z0-9][a-zA-Z0-9_.-]+`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct VolumeName(String);

/// Why a string is not a valid [`VolumeName`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvalidVolumeName(pub String);

impl fmt::Display for InvalidVolumeName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:?} is not a volume name: use 2 to 255 letters, digits, '_', '.' or '-', starting with a letter or digit",
            self.0
        )
    }
}

impl std::error::Error for InvalidVolumeName {}

impl VolumeName {
    pub const MAX_LEN: usize = 255;

    pub fn new(value: impl Into<String>) -> Result<Self, InvalidVolumeName> {
        let value = value.into();
        let mut bytes = value.bytes();
        let first_ok = bytes.next().is_some_and(|b| b.is_ascii_alphanumeric());
        let rest_ok = bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'));
        if first_ok && rest_ok && value.len() >= 2 && value.len() <= Self::MAX_LEN {
            Ok(Self(value))
        } else {
            Err(InvalidVolumeName(value))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// An anonymous volume: the 64-hex name the engine gives `-v /data`.
    pub fn is_anonymous(&self) -> bool {
        self.0.len() == 64 && self.0.bytes().all(|b| b.is_ascii_hexdigit())
    }

    /// What people see: anonymous volumes by their first 12 characters.
    pub fn short(&self) -> &str {
        if self.is_anonymous() {
            &self.0[..12]
        } else {
            &self.0
        }
    }
}

impl fmt::Display for VolumeName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A container that mounts a volume.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VolumeUser {
    pub id: ContainerId,
    pub name: String,
    pub running: bool,
}

/// A volume entity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Volume {
    pub name: VolumeName,
    pub driver: String,
    pub mountpoint: String,
    /// RFC 3339, as the engine reports it.
    pub created_at: String,
    /// Disk used, when the engine has measured it.
    pub size_bytes: Option<u64>,
    /// Containers (running or stopped) that mount it.
    pub users: Vec<VolumeUser>,
}

impl Volume {
    /// Used by no container: what pruning reclaims.
    pub fn is_orphaned(&self) -> bool {
        self.users.is_empty()
    }

    /// `12.0 MB`, or `—` before the engine has measured it.
    pub fn formatted_size(&self) -> String {
        self.size_bytes
            .map_or_else(|| "—".to_owned(), crate::bytes::format_size)
    }
}

/// Input of CreateVolume. Without a name, the engine picks one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VolumeCreateRequest {
    pub name: Option<VolumeName>,
    /// `local` when `None`: the only driver Kiri has.
    pub driver: Option<String>,
}

/// What a prune removed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VolumePruneReport {
    pub removed: Vec<String>,
    pub reclaimed_bytes: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_follow_dockers_rules() {
        for ok in ["db", "pg-data", "app_cache.v2", &"a".repeat(255)] {
            assert!(VolumeName::new(ok).is_ok(), "{ok}");
        }
        for bad in [
            "",
            "a",
            "-x",
            ".x",
            "a/b",
            "../etc",
            "a b",
            "a?x",
            "é1",
            &"a".repeat(256),
        ] {
            assert!(VolumeName::new(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn anonymous_volumes_are_shown_short() {
        let anon = VolumeName::new("ab".repeat(32)).unwrap();
        assert!(anon.is_anonymous());
        assert_eq!(anon.short(), "abababababab");
        let named = VolumeName::new("pg-data").unwrap();
        assert!(!named.is_anonymous());
        assert_eq!(named.short(), "pg-data");
    }

    #[test]
    fn an_unused_volume_is_orphaned_and_sizes_may_be_unknown() {
        let v = Volume {
            name: VolumeName::new("cache").unwrap(),
            driver: "local".into(),
            mountpoint: "/var/lib/kiri/volumes/cache".into(),
            created_at: String::new(),
            size_bytes: None,
            users: vec![],
        };
        assert!(v.is_orphaned());
        assert_eq!(v.formatted_size(), "—");
        let used = Volume {
            size_bytes: Some(5 * 1024 * 1024),
            users: vec![VolumeUser {
                id: ContainerId::new("db").unwrap(),
                name: "db".into(),
                running: false,
            }],
            ..v
        };
        assert!(
            !used.is_orphaned(),
            "a stopped container still owns its data"
        );
        assert_eq!(used.formatted_size(), "5.0 MB");
    }
}
