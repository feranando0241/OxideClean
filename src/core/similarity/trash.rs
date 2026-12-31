//! Moving files that have the same text as another to the Trash.
//!
//! Only files of a same-text group (see `SimilarPairs::same_text`) can go,
//! and each group keeps at least one: the text is never lost. Right before
//! each move, both the file and the one kept are read again from disk, and
//! the move happens only if they still have the same text.

use super::Document;
use crate::core::Progress;
use crate::core::models::FileInfo;
use crate::core::trash::{TrashOutcome, attempt_each, move_to_trash};
use std::path::{Path, PathBuf};

/// A file to move, with a file of its group that stays and has its text.
#[derive(Debug, Clone)]
pub struct SameTextMove {
    pub file: FileInfo,
    pub kept: FileInfo,
}

/// Why a file with the same text as another was left in place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SameTextSkip {
    /// The file that stays is missing or changed since the scan, so it may
    /// not hold this text any more.
    KeptChanged(PathBuf),
    /// This file is missing or changed since the scan.
    ChangedSinceScan,
    /// Read again, the two no longer have the same text.
    NoLongerSameText,
    /// The system refused to move it (e.g. permissions); its message.
    CouldNotMove(String),
}

/// What happened when moving files with the same text as another.
pub type SameTextTrashReport = TrashOutcome<SameTextSkip>;

/// Pairs each `chosen` file with the first file of its group that wasn't
/// chosen, which stays. Files outside every group are ignored. `Err` holds
/// the index of a group that would lose all of its files.
pub fn plan_same_text_moves(
    groups: &[Vec<FileInfo>],
    chosen: &[FileInfo],
) -> Result<Vec<SameTextMove>, usize> {
    let is_chosen = |file: &FileInfo| chosen.iter().any(|c| c.path == file.path);
    let mut moves = Vec::new();
    for (index, group) in groups.iter().enumerate() {
        let leaving: Vec<&FileInfo> = group.iter().filter(|f| is_chosen(f)).collect();
        if leaving.is_empty() {
            continue;
        }
        let kept = group.iter().find(|f| !is_chosen(f)).ok_or(index)?;
        moves.extend(leaving.into_iter().map(|file| SameTextMove {
            file: file.clone(),
            kept: kept.clone(),
        }));
    }
    Ok(moves)
}

/// Moves each file of `moves` to the Trash after checking it from disk (see
/// `remove_same_text`).
pub fn trash_same_text(moves: &[SameTextMove], on_progress: Progress) -> SameTextTrashReport {
    remove_same_text(moves, on_progress, &move_to_trash)
}

/// `trash_same_text` with the removal step passed in, so tests can run the
/// real checks without touching the user's Trash. A file is removed only if
/// it and the file kept are both unchanged since the scan (same size and
/// date) and, read again, still have the same text.
pub fn remove_same_text(
    moves: &[SameTextMove],
    on_progress: Progress,
    remove: &dyn Fn(&Path) -> Result<(), String>,
) -> SameTextTrashReport {
    attempt_each(
        moves,
        |m| m.file.path.as_path(),
        on_progress,
        |m| {
            let Some(kept) = m.kept.unchanged_on_disk() else {
                return Err(SameTextSkip::KeptChanged(m.kept.path.clone()));
            };
            let Some(file) = m.file.unchanged_on_disk() else {
                return Err(SameTextSkip::ChangedSinceScan);
            };
            let same = Document::read(&kept)
                .zip(Document::read(&file))
                .is_some_and(|(kept, file)| kept == file);
            if !same {
                return Err(SameTextSkip::NoLongerSameText);
            }
            // Again, since reading two long documents takes a while
            if m.kept.unchanged_on_disk().is_none() {
                return Err(SameTextSkip::KeptChanged(m.kept.path.clone()));
            }
            if m.file.unchanged_on_disk().is_none() {
                return Err(SameTextSkip::ChangedSinceScan);
            }
            remove(&file.path).map_err(SameTextSkip::CouldNotMove)?;
            Ok(file.size_bytes)
        },
    )
}

#[cfg(test)]
#[path = "../../tests/core_similarity_trash.rs"]
mod tests;
