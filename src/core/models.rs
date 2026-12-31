//! The data types shared by every part of `core`: a scanned file and the
//! identity of the data it points to.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Represents the essential information about a file on disk.
#[derive(Debug, Clone)]
pub struct FileInfo {
    /// Full path to the file in the file system.
    pub path: PathBuf,
    /// Exact file size in bytes.
    pub size_bytes: u64,
    /// File extension in lowercase (e.g. "pdf", "png"), or `None` if there is none.
    pub extension: Option<String>,
    /// When the content last changed, if the system reports it.
    pub modified: Option<SystemTime>,
    /// When the file was last read, if the system reports it. Less reliable
    /// than `modified`: some volumes don't update it on every read, and
    /// reading a file (for example to hash it) can update it.
    pub accessed: Option<SystemTime>,
    /// When the file's metadata last changed (ctime), which includes when it
    /// arrived on this disk: copying or unpacking sets it, and unlike
    /// `modified` (or the birth time, on macOS) no tool can set it back.
    /// Off Unix, where std has no ctime, the creation time stands in.
    pub changed: Option<SystemTime>,
    /// Which file on disk was scanned, so another one put at the same path
    /// can be told apart. `None` off Unix.
    pub id: Option<FileId>,
}

impl FileInfo {
    /// Builds a `FileInfo` without timestamps, normalizing the extension to
    /// lowercase. Use `from_metadata` when the file's metadata is at hand.
    pub fn from_path(path: PathBuf, size_bytes: u64) -> FileInfo {
        let extension = path
            .extension()
            .and_then(|ext| ext.to_str())
            .map(|s| s.to_lowercase());
        FileInfo {
            path,
            size_bytes,
            extension,
            modified: None,
            accessed: None,
            changed: None,
            id: None,
        }
    }

    /// Builds a `FileInfo` with its size and timestamps from `metadata`.
    pub fn from_metadata(path: PathBuf, metadata: &fs::Metadata) -> FileInfo {
        FileInfo {
            modified: metadata.modified().ok(),
            accessed: metadata.accessed().ok(),
            changed: status_changed(metadata),
            id: file_id(metadata),
            ..FileInfo::from_path(path, metadata.len())
        }
    }

    /// The file as it is on disk right now, or `None` if it is no longer the
    /// one that was scanned: missing, not a regular file any more (symlinks
    /// aren't followed), with a different size or modification date, or
    /// another file altogether. That last one catches a link in place of one
    /// of its folders, which leads to a file that may look just the same.
    /// Whatever moves a file checks this right before the move.
    pub fn unchanged_on_disk(&self) -> Option<FileInfo> {
        let metadata = fs::symlink_metadata(&self.path).ok()?;
        let current = FileInfo::from_metadata(self.path.clone(), &metadata);
        let same = metadata.is_file()
            && current.size_bytes == self.size_bytes
            && current.modified == self.modified
            && current.id == self.id;
        same.then_some(current)
    }

    /// Returns the file name (e.g. "document.pdf") as a string slice.
    pub fn name(&self) -> &str {
        self.path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("unknown")
    }

    /// Returns the extension in lowercase, or a provided default if there is none.
    pub fn extension_or<'a>(&'a self, default: &'a str) -> &'a str {
        self.extension.as_deref().unwrap_or(default)
    }
}

/// The file's ctime, the last change of its content or metadata.
#[cfg(unix)]
fn status_changed(m: &fs::Metadata) -> Option<SystemTime> {
    use std::os::unix::fs::MetadataExt;
    let secs = u64::try_from(m.ctime()).ok()?;
    let nanos = u32::try_from(m.ctime_nsec()).ok()?;
    Some(SystemTime::UNIX_EPOCH + std::time::Duration::new(secs, nanos))
}

#[cfg(not(unix))]
fn status_changed(m: &fs::Metadata) -> Option<SystemTime> {
    m.created().ok()
}

#[cfg(unix)]
fn file_id(m: &fs::Metadata) -> Option<FileId> {
    Some(FileId::from_metadata(m))
}

#[cfg(not(unix))]
fn file_id(_m: &fs::Metadata) -> Option<FileId> {
    None
}

/// Where a file's data lives on disk (device + inode). Every path to the same
/// data (hardlinks) has the same `FileId`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FileId {
    pub dev: u64,
    pub ino: u64,
}

impl FileId {
    /// The identity of the file at `path`, or `None` if it can't be read or
    /// the platform has no stable identity.
    #[cfg(unix)]
    pub fn of(path: &Path) -> Option<FileId> {
        fs::metadata(path).ok().map(|m| FileId::from_metadata(&m))
    }

    // ponytail: no file identity off Unix (Windows file IDs need an unstable API),
    // so hardlinks aren't detected and the hash cache is off there.
    #[cfg(not(unix))]
    pub fn of(_path: &Path) -> Option<FileId> {
        None
    }

    /// The identity from metadata already read (avoids a second `stat`).
    #[cfg(unix)]
    pub fn from_metadata(m: &fs::Metadata) -> FileId {
        use std::os::unix::fs::MetadataExt;
        FileId {
            dev: m.dev(),
            ino: m.ino(),
        }
    }
}
