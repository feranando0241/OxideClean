//! The similar documents screens: one document against the others, and
//! every pair of similar documents in the folder.

use crate::core::similarity::{
    MAX_DOCUMENT_BYTES, RELATED, ReadDocuments, SimilarDocuments, SimilarPair, SimilarPairs,
    SimilarityMatch, VERY_SIMILAR,
};
use crate::ui::style::{
    bar, bold, dim, folder_of, format_size, green, header, hint, plural, relative, truncate, yellow,
};
use std::path::Path;

/// Max characters shown for a file name.
const NAME_W: usize = 34;
/// How many pairs are listed one by one; the total counts them all.
const PAIRS_SHOWN: usize = 50;

/// Displays the results of the content similarity comparison.
pub fn print_similarity_results(
    root: &Path,
    target_name: &str,
    found: &SimilarDocuments,
    threshold: f64,
) {
    header(&format!("Documents similar to '{}'", target_name));
    hint(&format!("Showing matches of {:.0}% or more.", threshold));
    print_legend();

    if found.matches.is_empty() {
        println!("\nNo document is at least {:.0}% similar.", threshold);
        hint("Try a lower percentage.");
    } else {
        println!();
        for m in &found.matches {
            print_similarity_match(root, m);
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
fn print_similarity_match(root: &Path, m: &SimilarityMatch) {
    println!(
        "{}  {}  {}",
        score_cell(m.similarity_percentage),
        bar(m.similarity_percentage, 100.0, 20),
        truncate(m.candidate_file.name(), NAME_W)
    );
    let shared = shared_text(
        m.similarity_percentage,
        m.shared_keyword_count,
        m.shared_bigram_count,
    );
    println!(
        "        {}",
        dim(&format!(
            "{} · {}",
            shared,
            folder_of(&m.candidate_file, root)
        ))
    );
}

/// Displays every pair of similar documents in the folder: first the
/// groups of files with the same text, then the pairs of different ones.
pub fn print_similar_pairs(
    root: &Path,
    read: &ReadDocuments,
    found: &SimilarPairs,
    threshold: f64,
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
            for file in group {
                println!("        {}", relative(&file.path, root));
            }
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
    println!();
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
    for (file, copies) in [
        (&pair.first, pair.first_copies),
        (&pair.second, pair.second_copies),
    ] {
        let note = if copies == 0 {
            String::new()
        } else {
            dim(&format!("  (+{} with the same text)", copies))
        };
        println!("        {}{}", relative(&file.path, root), note);
    }
}
