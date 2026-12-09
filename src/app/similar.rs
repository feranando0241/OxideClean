//! `--similar` and `--similar-pairs`: comparing documents by content, one
//! against the others or every one against every other.

use super::{AppError, all_moved, nothing_moved, require_terminal};
use crate::core::models::FileInfo;
use crate::core::paths::in_scan_form;
use crate::core::similarity::{find_similar_documents, read_documents, trash_same_text};
use crate::ui::input::resolve_user_path;
use crate::ui::progress::with_spinner;
use crate::ui::similar::{
    choose_same_text_moves, print_same_text_trash_report, print_similar_pairs,
    print_similarity_results,
};
use std::fs;
use std::path::Path;

/// Builds the `FileInfo` for the `--similar` base file. When the file lives
/// inside `root`, its path is expressed the same way the scanner builds paths
/// (root + relative part) so the comparison recognizes and skips it.
pub(super) fn locate_base_file(root: &Path, file: &str) -> Result<FileInfo, AppError> {
    let path = resolve_user_path(file);
    let metadata = match fs::metadata(&path) {
        Ok(metadata) => metadata,
        Err(source) => return Err(AppError::UnreadableFile { path, source }),
    };
    if !metadata.is_file() {
        return Err(AppError::NotAFile(path));
    }
    Ok(FileInfo::from_metadata(in_scan_form(root, path), &metadata))
}

/// Compares `target` with the other documents and prints the matches.
pub fn show_similar_documents(
    root: &Path,
    target: &FileInfo,
    files: &[FileInfo],
    threshold: f64,
) -> Result<(), AppError> {
    let found = with_spinner("Reading documents", "documents", |progress| {
        find_similar_documents(target, files, threshold, progress)
    })?;
    print_similarity_results(root, target, &found, threshold);
    Ok(())
}

/// Compares every document in `files` with every other and prints the pairs
/// at least `threshold` similar. With `choose`, then asks which files with
/// the same text as another to move to the Trash (never without asking:
/// each group must keep one, and only the user knows which).
pub fn show_similar_pairs(
    root: &Path,
    files: &[FileInfo],
    threshold: f64,
    choose: bool,
) -> Result<(), AppError> {
    let read = with_spinner("Reading documents", "documents", |progress| {
        read_documents(files, progress)
    });
    let found = with_spinner("Comparing documents", "documents", |progress| {
        read.similar_pairs(threshold, progress)
    });
    print_similar_pairs(root, &read, &found, threshold, !choose);

    if !choose || found.same_text.is_empty() {
        return Ok(());
    }
    require_terminal()?;
    let Some(moves) = choose_same_text_moves(root, &found.same_text) else {
        return nothing_moved();
    };
    let report = with_spinner("Checking files before moving them", "files", |progress| {
        trash_same_text(&moves, progress)
    });
    print_same_text_trash_report(root, &report);
    all_moved(report.skipped.len())
}
