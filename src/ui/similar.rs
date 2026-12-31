//! The similar documents screens: one document against the others, and
//! every pair of similar documents in the folder.

use crate::core::files::newest;
use crate::core::models::FileInfo;
use crate::core::similarity::{
    Inside, MAX_DOCUMENT_BYTES, RELATED, ReadDocuments, SameTextMove, SameTextSkip,
    SameTextTrashReport, SimilarDocuments, SimilarPair, SimilarPairs, SimilarityMatch,
    VERY_SIMILAR, plan_same_text_moves,
};
use crate::ui::input::{pick, read_line_from_user};
use crate::ui::report::{print_trash_outcome, system_refused};
use crate::ui::style::{
    bar, bold, dim, error, folder_of, format_age, format_size, green, header, hint, name_of,
    plural, prompt, relative, truncate, yellow,
};
use std::path::Path;
use std::time::SystemTime;

/// Max characters shown for a file name.
const NAME_W: usize = 34;
/// How many pairs are listed one by one; the total counts them all.
const PAIRS_SHOWN: usize = 50;

/// Displays the results of the content similarity comparison.
pub fn print_similarity_results(
    root: &Path,
    target: &FileInfo,
    found: &SimilarDocuments,
    threshold: f64,
) {
    header(&format!("Documents similar to '{}'", name_of(target)));
    hint(&format!("Showing matches of {:.0}% or more.", threshold));
    print_legend();

    if found.matches.is_empty() {
        println!("\nNo document is at least {:.0}% similar.", threshold);
        hint("Try a lower percentage.");
    } else {
        println!();
        for m in &found.matches {
            print_similarity_match(root, target, m);
        }
    }
    print_documents_left_out(found.unreadable, found.too_big);
    println!();
}

/// What each range of scores means.
fn print_legend() {
    hint(&format!(
        "{:.0}%+ very similar · {:.0}-{:.0}% related · below {:.0}% loosely related",
        VERY_SIMILAR,
        RELATED,
        VERY_SIMILAR - 1.0,
        RELATED
    ));
}

/// A score, colored by its range.
fn score_cell(similarity: f64) -> String {
    let pct = format!("{:>5.1}%", similarity);
    match similarity {
        p if p >= VERY_SIMILAR => green(&bold(&pct)),
        p if p >= RELATED => yellow(&pct),
        _ => pct,
    }
}

/// What two documents share, in words.
fn shared_text(similarity: f64, words: usize, phrases: usize) -> String {
    // 100% needs the same words, the same phrases and the same length:
    // the same text, even if the files differ in format or layout.
    if similarity >= 99.95 {
        "same text".to_string()
    } else {
        format!(
            "{} and {} in common",
            plural(words, "word", "words"),
            plural(phrases, "phrase", "phrases")
        )
    }
}

/// The documents that weren't compared, and why, so a missing match can be
/// explained.
fn print_documents_left_out(unreadable: usize, too_big: usize) {
    if unreadable == 0 && too_big == 0 {
        return;
    }
    println!();
    if unreadable > 0 {
        hint(&format!(
            "{} no text to read (blank, damaged, or scanned PDFs), so {} compared.",
            plural(unreadable, "document had", "documents had"),
            if unreadable == 1 {
                "it wasn't"
            } else {
                "they weren't"
            }
        ));
    }
    if too_big > 0 {
        hint(&format!(
            "{} over {} {} skipped.",
            plural(too_big, "document", "documents"),
            format_size(MAX_DOCUMENT_BYTES),
            if too_big == 1 { "was" } else { "were" }
        ));
    }
}

/// One match: its score with a bar, then what it shares and where it is.
/// Marked "newer" when it was modified after `target`, the document they
/// are compared with.
fn print_similarity_match(root: &Path, target: &FileInfo, m: &SimilarityMatch) {
    // "first" is the base document, "second" this match
    let version = match m.inside {
        Inside::FirstInSecond => format!("  {}", yellow("longer version of yours")),
        Inside::SecondInFirst => format!("  {}", yellow("shorter version of yours")),
        Inside::Neither => String::new(),
    };
    println!(
        "{}  {}  {}{}",
        score_cell(m.similarity_percentage),
        bar(m.similarity_percentage, 100.0, 20),
        truncate(&name_of(&m.candidate_file), NAME_W),
        version
    );
    let shared = shared_text(
        m.similarity_percentage,
        m.shared_keyword_count,
        m.shared_bigram_count,
    );
    let newer = match (m.candidate_file.modified, target.modified) {
        (Some(candidate), Some(target)) if candidate > target => format!("  {}", green("newer")),
        _ => String::new(),
    };
    println!(
        "        {}{}",
        dim(&format!(
            "{} · {} · {}",
            shared,
            folder_of(&m.candidate_file, root),
            modified_ago(&m.candidate_file)
        )),
        newer
    );
}

/// Displays every pair of similar documents in the folder: first the
/// groups of files with the same text, then the pairs of different ones.
pub fn print_similar_pairs(
    root: &Path,
    read: &ReadDocuments,
    found: &SimilarPairs,
    threshold: f64,
    listing_only: bool,
) {
    header("Similar documents in this folder");
    hint(&format!(
        "Every document compared with every other · pairs of {:.0}% or more.",
        threshold
    ));
    print_legend();

    if !found.same_text.is_empty() {
        println!("\n{}", bold("Same text in several files"));
        hint("Copies, or the same document saved in another format. Compared once below.");
        for group in &found.same_text {
            println!();
            let files: Vec<&FileInfo> = group.iter().collect();
            print_files(root, &files, &[]);
        }
    }

    if found.pairs.is_empty() {
        let other = if found.same_text.is_empty() {
            ""
        } else {
            "other "
        };
        println!(
            "\nNo {}two documents are at least {:.0}% similar.",
            other, threshold
        );
        hint("Try a lower percentage.");
    } else {
        if !found.same_text.is_empty() {
            println!("\n{}", bold("Similar documents"));
        }
        println!();
        for pair in found.pairs.iter().take(PAIRS_SHOWN) {
            print_pair(root, pair);
        }
        if found.pairs.len() > PAIRS_SHOWN {
            hint(&format!(
                "…and {} more. Raise the percentage to see only the closest ones.",
                plural(found.pairs.len() - PAIRS_SHOWN, "pair", "pairs")
            ));
        }
    }

    let mut summary = Vec::new();
    if !found.same_text.is_empty() {
        summary.push(plural(
            found.same_text.len(),
            "group with the same text",
            "groups with the same text",
        ));
    }
    summary.push(plural(found.pairs.len(), "similar pair", "similar pairs"));
    println!(
        "\n{} among {} compared",
        bold(&summary.join(" · ")),
        plural(read.count(), "document", "documents")
    );
    print_documents_left_out(read.unreadable, read.too_big);
    if listing_only && !found.same_text.is_empty() {
        hint("Nothing was moved or changed. Add --trash to choose copies to move to the Trash.");
    }
    println!();
}

/// Asks which files with the same text as another to move to the Trash,
/// numbering every file of `groups`. Returns the moves, each with the file
/// of its group that stays, or `None` to leave everything as it is. Refuses
/// a choice that would take every file of a group.
pub fn choose_same_text_moves(root: &Path, groups: &[Vec<FileInfo>]) -> Option<Vec<SameTextMove>> {
    let files: Vec<FileInfo> = groups.iter().flatten().cloned().collect();
    println!("\n{}", bold("Move copies to the Trash?"));
    hint("Each group keeps at least one file, so its text is never lost.");
    let mut number = 0;
    for (index, group) in groups.iter().enumerate() {
        println!("\n  Group {}", index + 1);
        for file in group {
            number += 1;
            println!(
                "  {:>3}  {}{}",
                number,
                relative(&file.path, root),
                dim(&format!(
                    " · {} · {}",
                    format_size(file.size_bytes),
                    modified_ago(file)
                ))
            );
        }
    }
    loop {
        println!("\n{}", bold("What would you like to do?"));
        println!("  • Type numbers  to move those files (e.g. 2,4)");
        println!("  • Press Enter   to leave everything as it is");
        hint("  They can be restored from the Trash. Space comes back when you empty it.");
        prompt();

        let answer = read_line_from_user();
        if answer.is_empty() {
            return None;
        }
        match pick(&answer, &files).map(|chosen| plan_same_text_moves(groups, &chosen)) {
            Ok(Ok(moves)) => return Some(moves),
            Ok(Err(group)) => error(&format!(
                "That would move every file of group {}: keep at least one.",
                group + 1
            )),
            Err(message) => error(&format!("{} Or press Enter to leave them.", message)),
        }
    }
}

/// Displays what happened when moving files with the same text as another.
pub fn print_same_text_trash_report(root: &Path, report: &SameTextTrashReport) {
    print_trash_outcome(root, report, "file", "files", |skip| match skip {
        SameTextSkip::KeptChanged(kept) => format!(
            "{} changed since the list was made, so it may not hold this text any more",
            relative(kept, root)
        ),
        SameTextSkip::ChangedSinceScan => "it changed since the list was made".to_string(),
        SameTextSkip::NoLongerSameText => {
            "read again, its text no longer matches the file kept".to_string()
        }
        SameTextSkip::CouldNotMove(message) => system_refused(message),
    });
}

/// One pair: its score with a bar and what they share, then both paths,
/// each with how many more files have its same text.
fn print_pair(root: &Path, pair: &SimilarPair) {
    println!(
        "{}  {}  {}",
        score_cell(pair.similarity_percentage),
        bar(pair.similarity_percentage, 100.0, 20),
        dim(&shared_text(
            pair.similarity_percentage,
            pair.shared_keyword_count,
            pair.shared_bigram_count
        ))
    );
    let (first, second) = match pair.inside {
        Inside::FirstInSecond => ("shorter version", "longer version"),
        Inside::SecondInFirst => ("longer version", "shorter version"),
        Inside::Neither => ("", ""),
    };
    print_files(
        root,
        &[&pair.first, &pair.second],
        &[(pair.first_copies, first), (pair.second_copies, second)],
    );
}

/// Lists `files` one per line with when each was modified, marking the
/// newest (if one stands out). `notes[i]` is, for `files[i]`, how many more
/// files have its same text and a label such as "shorter version"; missing
/// entries count as none.
fn print_files(root: &Path, files: &[&FileInfo], notes: &[(usize, &str)]) {
    let newest = newest(files);
    for (i, file) in files.iter().enumerate() {
        let (copies, label) = notes.get(i).copied().unwrap_or((0, ""));
        let copies = if copies > 0 {
            format!(" (+{} with the same text)", copies)
        } else {
            String::new()
        };
        let mut marks = String::new();
        if !label.is_empty() {
            marks += &format!("  {}", yellow(label));
        }
        if newest.is_some_and(|n| std::ptr::eq(n, *file)) {
            marks += &format!("  {}", green("newest"));
        }
        println!(
            "        {}{}{}",
            relative(&file.path, root),
            dim(&format!("{} · {}", copies, modified_ago(file))),
            marks
        );
    }
}

/// When `file` was last modified, as "modified 3 days ago".
fn modified_ago(file: &FileInfo) -> String {
    match file
        .modified
        .and_then(|m| SystemTime::now().duration_since(m).ok())
    {
        Some(age) if age.as_secs() < 86_400 => "modified today".to_string(),
        Some(age) => format!("modified {} ago", format_age(age)),
        None => "date unknown".to_string(),
    }
}
