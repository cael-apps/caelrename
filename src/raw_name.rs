use serde::{Deserialize, Serialize};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

/// Lossless serializable representation of a single filename or path component.
///
/// On Unix, preserves arbitrary non-UTF-8 byte sequences via `RawBytes` so scanning,
/// planning, and undoing never panic or silently corrupt raw `OsStr` names.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "enc", content = "val", rename_all = "snake_case")]
pub enum RawOsString {
    Utf8(String),
    RawBytes(Vec<u8>),
    RawWide(Vec<u16>),
}

impl RawOsString {
    pub fn from_os_str(s: &OsStr) -> Self {
        if let Some(u) = s.to_str() {
            return Self::Utf8(u.to_string());
        }
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            Self::RawBytes(s.as_bytes().to_vec())
        }
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStrExt;
            Self::RawWide(s.encode_wide().collect())
        }
        #[cfg(not(any(unix, windows)))]
        {
            Self::Utf8(s.to_string_lossy().into_owned())
        }
    }

    pub fn from_utf8(s: impl Into<String>) -> Self {
        Self::Utf8(s.into())
    }

    #[cfg(unix)]
    pub fn from_raw_bytes(bytes: Vec<u8>) -> Self {
        match String::from_utf8(bytes) {
            Ok(s) => Self::Utf8(s),
            Err(e) => Self::RawBytes(e.into_bytes()),
        }
    }

    pub fn to_os_string(&self) -> OsString {
        match self {
            Self::Utf8(s) => OsString::from(s),
            Self::RawBytes(bytes) => {
                #[cfg(unix)]
                {
                    use std::os::unix::ffi::OsStringExt;
                    OsString::from_vec(bytes.clone())
                }
                #[cfg(not(unix))]
                {
                    OsString::from(String::from_utf8_lossy(bytes).into_owned())
                }
            }
            Self::RawWide(units) => {
                #[cfg(windows)]
                {
                    use std::os::windows::ffi::OsStringExt;
                    OsString::from_wide(units)
                }
                #[cfg(not(windows))]
                {
                    OsString::from(String::from_utf16_lossy(units))
                }
            }
        }
    }

    pub fn as_utf8(&self) -> Option<&str> {
        match self {
            Self::Utf8(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn is_valid_utf8(&self) -> bool {
        matches!(self, Self::Utf8(_))
    }

    pub fn to_lossy_string(&self) -> String {
        match self {
            Self::Utf8(s) => s.clone(),
            Self::RawBytes(bytes) => String::from_utf8_lossy(bytes).into_owned(),
            Self::RawWide(units) => String::from_utf16_lossy(units),
        }
    }

    /// Returns a collision-comparison key respecting case sensitivity.
    pub fn collision_key(&self, case_sensitive: bool) -> CollisionKey {
        match self {
            Self::Utf8(s) => {
                if case_sensitive {
                    CollisionKey::Utf8(s.clone())
                } else {
                    CollisionKey::Utf8(fold_case_unicode(s))
                }
            }
            Self::RawBytes(b) => {
                if case_sensitive {
                    CollisionKey::Bytes(b.clone())
                } else {
                    CollisionKey::Bytes(b.iter().map(u8::to_ascii_lowercase).collect())
                }
            }
            Self::RawWide(w) => {
                if case_sensitive {
                    CollisionKey::Wide(w.clone())
                } else {
                    CollisionKey::Utf8(fold_case_unicode(&String::from_utf16_lossy(w)))
                }
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum CollisionKey {
    Utf8(String),
    Bytes(Vec<u8>),
    Wide(Vec<u16>),
}

/// Simple Unicode case-folding suitable for cross-platform filename collision checks.
pub fn fold_case_unicode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        for lc in ch.to_lowercase() {
            out.push(lc);
        }
    }
    out
}

/// Lossless serializable relative or absolute path stored as components.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawPath {
    pub raw: RawOsString,
}

impl RawPath {
    pub fn from_path(path: &Path) -> Self {
        Self {
            raw: RawOsString::from_os_str(path.as_os_str()),
        }
    }

    pub fn to_path_buf(&self) -> PathBuf {
        PathBuf::from(self.raw.to_os_string())
    }

    pub fn to_lossy_string(&self) -> String {
        self.raw.to_lossy_string()
    }
}

/// Joins a relative directory path (possibly empty) and a single filename safely.
pub fn join_in_dir(root: &Path, rel_parent: &Path, name: &RawOsString) -> PathBuf {
    let mut out = PathBuf::from(root);
    if !rel_parent.as_os_str().is_empty() {
        out.push(rel_parent);
    }
    out.push(name.to_os_string());
    out
}

/// Lossless relative directory represented as a vector of normal path components.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct RawRelDir {
    pub parts: Vec<RawOsString>,
}

impl RawRelDir {
    pub fn from_rel_path(rel: &Path) -> Self {
        let mut parts = Vec::new();
        for comp in rel.components() {
            if let std::path::Component::Normal(seg) = comp {
                parts.push(RawOsString::from_os_str(seg));
            }
        }
        Self { parts }
    }

    pub fn to_path_buf(&self) -> PathBuf {
        let mut out = PathBuf::new();
        for p in &self.parts {
            out.push(p.to_os_string());
        }
        out
    }

    pub fn depth(&self) -> usize {
        self.parts.len()
    }

    pub fn parent_name(&self) -> Option<String> {
        self.parts.last().map(RawOsString::to_lossy_string)
    }

    pub fn to_lossy_display(&self) -> String {
        self.parts
            .iter()
            .map(RawOsString::to_lossy_string)
            .collect::<Vec<_>>()
            .join("/")
    }

    pub fn collision_key(&self, case_sensitive: bool) -> Vec<CollisionKey> {
        self.parts
            .iter()
            .map(|p| p.collision_key(case_sensitive))
            .collect()
    }
}
