//! Result screens: everything the app prints after a scan or an action.
//! Features with a screen to choose from have their own file (`duplicates`,
//! `artifacts`, `screenshots`, `organize`).

use crate::core::files::{
    SameNameGroup, Usage, group_by_folder, total_size, usage_by_extension, usage_by_top_folder,
};
use crate::core::models::FileInfo;
use crate::core::old_files::{ARRIVAL_GRACE_DAYS, ForgottenFile, OldFiles};
use crate::core::similarity::{
    MAX_DOCUMENT_BYTES, RELATED, SimilarDocuments, SimilarityMatch, VERY_SIMILAR,
};
use crate::core::trash::TrashOutcome;
use crate::ui::style::{
    bar, bold, dim, folder_of, format_age, format_size, green, header, hint, plural, relative,
    rule, size_cell, truncate, yellow,
};
use std::path::{Path, PathBuf};

/// Max characters shown for a file name in table columns.
const NAME_W: usize = 34;
/// How many rows the scan summary shows per section.
const SUMMARY_ROWS: usize = 5;
/// How many forgotten files are listed one by one; the totals cover all.
const OLD_SHOWN: usize = 20;

// ─────────────────────────────────────────────────────────────
// SCAN OVERVIEW
// ─────────────────────────────────────────────────────────────

/// Short overview shown right after a scan: totals, heaviest folders and
/// heaviest file types. The full tree is available from the action menu.
pub fn print_summary(root: &Path, files: &[FileInfo]) {
    let total = total_size(files);
    let folder_count = group_by_folder(files).len();

    header(&format!("Scan complete: {}", root.display()));
    println!(
        "  {} in {} · {} in total",
        bold(&plural(files.len(), "file", "files")),
        plural(folder_count, "folder", "folders"),
        bold(&format_size(total))
    );

    let by_type: Vec<(String, Usage)> = usage_by_extension(files)
        .into_iter()
        .map(|(ext, usage)| (ext.unwrap_or_else(|| "no ext".to_string()), usage))
        .collect();

    print_ranking(
        "Where the space goes, by folder",
        &folder_rows(root, files),
        total,
    );
    print_ranking("Where the space goes, by file type", &by_type, total);
    println!();
}

/// Space per top-level folder of `root`, labeled for display.
fn folder_rows(root: &Path, files: &[FileInfo]) -> Vec<(String, Usage)> {
    usage_by_top_folder(root, files)
        .into_iter()
        .map(|(folder, usage)| {
            let label = folder.map_or("(directly in this folder)".to_string(), |f| {
                format!("./{}", f)
            });
            (label, usage)
        })
        .collect()
}

/// Prints the top rows (already sorted, most space first) with share-of-total bars.
fn print_ranking(title: &str, rows: &[(String, Usage)], total_size: u64) {
    println!("\n  {}", bold(title));
    for (name, usage) in rows.iter().take(SUMMARY_ROWS) {
        println!(
            "  {:<30} {:>10}  {}  {}",
            truncate(name, 30),
            format_size(usage.bytes),
            bar(usage.bytes as f64, total_size as f64, 12),
            dim(&plural(usage.files, "file", "files"))
        );
    }
    if rows.len() > SUMMARY_ROWS {
        println!(
            "  {}",
            dim(&format!("… and {} more", rows.len() - SUMMARY_ROWS))
        );
    }
}

// ─────────────────────────────────────────────────────────────
// FILE LISTINGS
// ─────────────────────────────────────────────────────────────

/// Displays the scan results organized as a visual tree.
pub fn print_tree(root: &Path, files: &[FileInfo]) {
    let grouped = group_by_folder(files);

    header(&format!(
        "All files in {}, folder by folder",
        root.display()
    ));

    for (folder, folder_files) in &grouped {
        print_tree_folder(root, folder, folder_files);
    }

    println!();
    rule();
    println!(
        "Total: {} in {} · {}\n",
        plural(files.len(), "file", "files"),
        plural(grouped.len(), "folder", "folders"),
        bold(&format_size(total_size(files)))
    );
}

/// One folder of the tree: its name and totals, then its files as branches.
fn print_tree_folder(root: &Path, folder: &Path, files: &[FileInfo]) {
    println!(
        "\n{}  {}",
        bold(&relative(folder, root)),
        dim(&format!(
            "{} · {}",
            plural(files.len(), "file", "files"),
            format_size(total_size(files))
        ))
    );

    for (index, file) in files.iter().enumerate() {
        let branch = if index == files.len() - 1 {
            "└─"
        } else {
            "├─"
        };
        println!(
            "  {} {:<NAME_W$} {:>10}  {}",
            dim(branch),
            truncate(file.name(), NAME_W),
            format_size(file.size_bytes),
            dim(file.extension_or("no ext"))
        );
    }
}

/// Displays the top largest files table.
pub fn print_top_largest(root: &Path, files: &[FileInfo]) {
    header(&format!("The {} biggest files", files.len()));
    println!(
        "{}",
        dim(&format!(
            "{:<4} {:<NAME_W$} {:>10}  {}",
            "#", "NAME", "SIZE", "FOLDER"
        ))
    );

    for (i, file) in files.iter().enumerate() {
        println!(
            "{:<4} {:<NAME_W$} {}  {}",
            i + 1,
            truncate(file.name(), NAME_W),
            size_cell(file.size_bytes),
            dim(&folder_of(file, root))
        );
    }
    println!();
}

/// Displays the list of files filtered by extension.
pub fn print_filtered_files(root: &Path, ext: &str, files: &[FileInfo]) {
    header(&format!(".{} files: {} found", ext, files.len()));
    println!(
        "{}",
        dim(&format!("{:<NAME_W$} {:>10}  {}", "NAME", "SIZE", "FOLDER"))
    );

    for file in files {
        println!(
            "{:<NAME_W$} {:>10}  {}",
            truncate(file.name(), NAME_W),
            format_size(file.size_bytes),
            dim(&folder_of(file, root))
        );
    }
    rule();
    println!(
        "Total space used by .{}: {}\n",
        ext,
        bold(&format_size(total_size(files)))
    );
}

/// Displays the interactive list of accessible directories.
pub fn print_accessible_directories(parent_dir: &Path, dirs: &[PathBuf]) {
    header(&format!("Folders in {}", parent_dir.display()));
    if dirs.is_empty() {
        hint("There are no folders inside this one.");
    } else {
        for (i, dir) in dirs.iter().enumerate() {
            let folder_name = dir.file_name().and_then(|n| n.to_str()).unwrap_or("folder");
            println!(" {} {}/", dim(&format!("[{:>2}]", i + 1)), folder_name);
        }
    }
    println!();
}

/// Displays groups of files that share the same name in different locations.
pub fn print_same_name_results(root: &Path, groups: &[SameNameGroup]) {
    if groups.is_empty() {
        println!("\nNo files with the same name were found in this folder.\n");
        return;
    }

    let total_files: usize = groups.iter().map(|g| g.files.len()).sum();

    header("Files with the same name");
    hint("Same name doesn't mean same content: these may be different versions.");

    for group in groups {
        println!(
            "\n{}  {}",
            bold(&group.shared_name),
            dim(&format!("in {} places", group.files.len()))
        );
        for file in &group.files {
            println!(
                "  {:>10}  {}",
                format_size(file.size_bytes),
                dim(&folder_of(file, root))
            );
        }
    }

    println!();
    rule();
    println!(
        "{} · {} in total",
        plural(groups.len(), "repeated name", "repeated names"),
        plural(total_files, "file", "files")
    );
    hint("Tip: \"Find identical copies\" (option 5) shows which ones really are the same.\n");
}

// ─────────────────────────────────────────────────────────────
// FORGOTTEN FILES
// ─────────────────────────────────────────────────────────────

/// Displays the forgotten files (see ADR-0004): the biggest ones, the total,
/// where that space is, and how many files couldn't be judged or were
/// protected for having just arrived.
pub fn print_old_files(root: &Path, found: &OldFiles, days: u64) {
    header(&format!("Files untouched for more than {} days", days));
    hint("Neither modified nor read in that time, as far as the file system records it.");

    if found.forgotten.is_empty() {
        let all_judged = found.just_arrived + found.no_date + found.future_date == 0;
        if all_judged {
            println!("\n  None found. Every file here was changed or read recently.");
        } else {
            println!("\n  None found.");
        }
    } else {
        print_forgotten_table(root, &found.forgotten);
        print_forgotten_totals(root, found);
    }
    print_files_left_out(found);
}

/// The biggest forgotten files, one per row.
fn print_forgotten_table(root: &Path, forgotten: &[ForgottenFile]) {
    println!(
        "\n{}",
        dim(&format!(
            "{:<4} {:<NAME_W$} {:>10}  {:>10}  {}",
            "#", "NAME", "SIZE", "UNTOUCHED", "FOLDER"
        ))
    );
    for (i, old) in forgotten.iter().take(OLD_SHOWN).enumerate() {
        println!(
            "{:<4} {:<NAME_W$} {}  {:>10}  {}",
            i + 1,
            truncate(old.file.name(), NAME_W),
            size_cell(old.file.size_bytes),
            format_age(old.untouched),
            dim(&folder_of(&old.file, root))
        );
    }
    if forgotten.len() > OLD_SHOWN {
        println!(
            "{}",
            dim(&format!(
                "… and {} more (all counted below)",
                forgotten.len() - OLD_SHOWN
            ))
        );
    }
}

/// How much every forgotten file adds up to, and which folders hold it.
fn print_forgotten_totals(root: &Path, found: &OldFiles) {
    println!();
    rule();
    println!(
        "{} untouched · {} in total",
        plural(found.total.files, "file", "files"),
        yellow(&bold(&format_size(found.total.bytes)))
    );
    let files: Vec<FileInfo> = found.forgotten.iter().map(|f| f.file.clone()).collect();
    print_ranking(
        "Where that space is, by folder",
        &folder_rows(root, &files),
        found.total.bytes,
    );
}

/// Never drop a file silently: says what was left out of the list and why.
fn print_files_left_out(found: &OldFiles) {
    println!();
    if found.just_arrived > 0 {
        hint(&format!(
            "{} not listed: they arrived on this disk (or their details changed) in the last {} days.",
            plural(found.just_arrived, "file", "files"),
            ARRIVAL_GRACE_DAYS
        ));
    }
    if found.no_date > 0 {
        hint(&format!(
            "{} not judged: the system reports no modification date.",
            plural(found.no_date, "file", "files")
        ));
    }
    if found.future_date > 0 {
        hint(&format!(
            "{} not judged: a date is in the future (check the clock).",
            plural(found.future_date, "file", "files")
        ));
    }
    hint("Copies made without keeping dates look new. Nothing was moved or changed.");
    println!();
}

// ─────────────────────────────────────────────────────────────
// SIMILAR DOCUMENTS
// ─────────────────────────────────────────────────────────────

/// Displays the results of the content similarity comparison.
pub fn print_similarity_results(
    root: &Path,
    target_name: &str,
    found: &SimilarDocuments,
    threshold: f64,
) {
    header(&format!("Documents similar to '{}'", target_name));
    hint(&format!("Showing matches of {:.0}% or more.", threshold));
    hint(&format!(
        "{:.0}%+ very similar · {:.0}-{:.0}% related · below {:.0}% loosely related",
        VERY_SIMILAR,
        RELATED,
        VERY_SIMILAR - 1.0,
        RELATED
    ));

    if found.matches.is_empty() {
        println!("\nNo document is at least {:.0}% similar.", threshold);
        hint("Try a lower percentage.");
    } else {
        println!();
        for m in &found.matches {
            print_similarity_match(root, m);
        }
    }
    print_documents_left_out(found);
    println!();
}

/// The documents that weren't compared, and why, so a missing match can be
/// explained.
fn print_documents_left_out(found: &SimilarDocuments) {
    if found.unreadable == 0 && found.too_big == 0 {
        return;
    }
    println!();
    if found.unreadable > 0 {
        hint(&format!(
            "{} no text to read (blank, damaged, or scanned PDFs), so {} compared.",
            plural(found.unreadable, "document had", "documents had"),
            if found.unreadable == 1 {
                "it wasn't"
            } else {
                "they weren't"
            }
        ));
    }
    if found.too_big > 0 {
        hint(&format!(
            "{} over {} {} skipped.",
            plural(found.too_big, "document", "documents"),
            format_size(MAX_DOCUMENT_BYTES),
            if found.too_big == 1 { "was" } else { "were" }
        ));
    }
}

/// One match: its score with a bar, then what it shares and where it is.
fn print_similarity_match(root: &Path, m: &SimilarityMatch) {
    let pct = format!("{:>5.1}%", m.similarity_percentage);
    let pct = match m.similarity_percentage {
        p if p >= VERY_SIMILAR => green(&bold(&pct)),
        p if p >= RELATED => yellow(&pct),
        _ => pct,
    };
    println!(
        "{}  {}  {}",
        pct,
        bar(m.similarity_percentage, 100.0, 20),
        truncate(m.candidate_file.name(), NAME_W)
    );
    // 100% needs the same words, the same phrases and the same length:
    // the same text, even if the files differ in format or layout.
    let shared = if m.similarity_percentage >= 99.95 {
        "same text".to_string()
    } else {
        format!(
            "{} and {} in common",
            plural(m.shared_keyword_count, "word", "words"),
            plural(m.shared_bigram_count, "phrase", "phrases")
        )
    };
    println!(
        "        {}",
        dim(&format!(
            "{} · {}",
            shared,
            folder_of(&m.candidate_file, root)
        ))
    );
}

// ─────────────────────────────────────────────────────────────
// MOVES TO THE TRASH
// ─────────────────────────────────────────────────────────────

/// Displays what happened when moving things to the Trash: how many `one` /
/// `many` went and the space they hold, then each one left in place with
/// the reason, as `why` words it.
pub fn print_trash_outcome<S>(
    root: &Path,
    outcome: &TrashOutcome<S>,
    one: &str,
    many: &str,
    why: impl Fn(&S) -> String,
) {
    println!(
        "\n{} moved to the Trash · {} will come back when you empty it",
        bold(&plural(outcome.moved, one, many)),
        bold(&format_size(outcome.moved_bytes))
    );
    if outcome.moved > 0 {
        hint("Changed your mind? You can restore them from the Trash.");
    }
    for (path, skip) in &outcome.skipped {
        println!("  {}: {}", relative(path, root), why(skip));
    }
    println!();
}

/// How a move the system refused is worded, with the system's own message.
pub fn system_refused(message: &str) -> String {
    format!("the system refused: {}", message)
}
