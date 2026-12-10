//! Core logic: scanning, duplicate detection, file queries and document
//! similarity.
//!
//! Rule: nothing in `core` prints, reads the keyboard or imports `ui` or
//! `app` (CI checks this). Functions return data (or a typed error) and the
//! caller decides how to show it. That keeps this layer testable and lets the
//! terminal UI change without touching the logic that can delete files.
//!
//! - `models`      FileInfo and FileId, shared by everything below
//! - `old_files`   forgotten files: untouched for months (see ADR-0004)
//! - `artifacts`   build folders in forgotten projects (see ADR-0005)
//! - `organize/`   moving loose files into folders, and undoing it (ADR-0007)
//! - `artifact_trash` moving build folders to the Trash, re-verified from disk
//! - `paths`       matching folders typed by the user against scanned paths
//! - `scanner`     directory walk and ignore rules
//! - `files`       simple queries: biggest, by type, same name, space used
//! - `duplicates/` finding identical files, hashing, the hash cache and
//!   moving extra copies to the Trash
//! - `screenshots` screenshots left behind after pasting them (ADR-0008)
//! - `similarity`  comparing documents by content
//! - `docx`        the text of a Word document, for `similarity`
//! - `trash`       what every move to the Trash shares: one attempt per item
//!   and a report of what stayed and why

pub mod artifact_trash;
pub mod artifacts;
pub mod docx;
pub mod duplicates;
pub mod files;
pub mod models;
pub mod old_files;
pub mod organize;
pub mod paths;
pub mod scanner;
pub mod screenshots;
pub mod similarity;
pub mod trash;

#[cfg(test)]
#[path = "../tests/core_test_support.rs"]
mod test_support;

/// Progress callback for long operations, called as `(done, total)`.
/// `total` is 0 when it isn't known yet (e.g. while scanning). This is how
/// `core` reports progress without printing: the UI decides how to show it.
/// `Sync` because parallel work reports from several threads.
pub type Progress<'a> = &'a (dyn Fn(usize, usize) + Sync);
