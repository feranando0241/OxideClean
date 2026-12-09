//! Unit tests for `src/core/similarity.rs`, loaded there as its `tests` module.

use super::*;

/// `Terms` with every term once.
fn once(terms: &[&str]) -> Terms {
    term_weights(terms.iter().map(|t| t.to_string()).collect()).into()
}

#[test]
fn with_terms_used_once_it_is_plain_jaccard() {
    let a = once(&["thesis", "intelligence", "results"]);
    let b = once(&["thesis", "intelligence", "section"]);

    let (sim, shared) = weighted_jaccard(&a, &b);

    assert_eq!(shared, 2);
    assert!(
        (sim - 50.0).abs() < 1e-9,
        "2 shared of 4 distinct, got {sim}"
    );
}

#[test]
fn repeated_words_weigh_more_but_logarithmically() {
    let words = |s: &str| s.split(' ').map(String::from).collect::<Vec<_>>();
    let w = term_weights(words("grafo grafo grafo nodo"));
    assert!((w["grafo"] - (1.0 + 3f64.ln())).abs() < 1e-9);
    assert_eq!(w["nodo"], 1.0);
}

use crate::core::test_support::{no_progress, temp_dir};
use std::path::Path;

/// Writes `text` to `dir/name` and returns its `FileInfo`.
fn doc(dir: &Path, name: &str, text: &str) -> FileInfo {
    let path = dir.join(name);
    fs::write(&path, text).unwrap();
    FileInfo::from_metadata(path.clone(), &fs::metadata(&path).unwrap())
}

#[test]
fn short_and_accented_stopwords_are_dropped() {
    let words = tokenize_words("Más él también análisis ñandú IA está sobre Rust");
    assert_eq!(words, ["análisis", "ñandú", "rust"]);
}

#[test]
fn same_text_scores_100_and_unrelated_text_scores_low() {
    let dir = temp_dir("similarity_scores");
    let base = doc(
        &dir,
        "base.txt",
        "redes neuronales aplicadas al análisis de imágenes médicas",
    );
    let copy = doc(
        &dir,
        "copy.md",
        "Redes neuronales, aplicadas al análisis de imágenes médicas.",
    );
    let other = doc(
        &dir,
        "other.txt",
        "receta tradicional de paella valenciana con mariscos",
    );

    let found =
        find_similar_documents(&base, &[base.clone(), copy, other], 0.0, &no_progress).unwrap();

    let names: Vec<&str> = found
        .matches
        .iter()
        .map(|m| m.candidate_file.name())
        .collect();
    assert_eq!(
        names,
        ["copy.md", "other.txt"],
        "base file must not match itself"
    );
    assert!(found.matches[0].similarity_percentage >= 99.95);
    assert!(found.matches[1].similarity_percentage < 15.0);
}

#[test]
fn the_document_about_the_same_main_topic_ranks_first() {
    // The base is about graphs, with tomatoes mentioned once. "garden" shares
    // more distinct words with it (grafos, tomates), so plain Jaccard put it
    // first; counting repetition puts the one that is also about graphs first.
    let dir = temp_dir("similarity_repetition");
    let base = doc(
        &dir,
        "base.txt",
        &format!("{} tomates", "grafos ".repeat(10)),
    );
    let graphs = doc(
        &dir,
        "graphs.txt",
        &format!("{} jardín", "grafos ".repeat(10)),
    );
    let garden = doc(
        &dir,
        "garden.txt",
        &format!("grafos {} jardín", "tomates ".repeat(10)),
    );

    let found = find_similar_documents(&base, &[garden, graphs], 0.0, &no_progress).unwrap();

    assert_eq!(found.matches[0].candidate_file.name(), "graphs.txt");
    assert!(found.matches[0].similarity_percentage > found.matches[1].similarity_percentage + 10.0);
}

#[test]
fn threshold_filters_and_blank_documents_are_counted() {
    let dir = temp_dir("similarity_threshold");
    let base = doc(
        &dir,
        "base.txt",
        "compiladores optimización registros memoria caché",
    );
    let half = doc(
        &dir,
        "half.txt",
        "compiladores optimización jardinería tomates",
    );
    let blank = doc(&dir, "blank.txt", "   \n");
    let image = doc(
        &dir,
        "photo.jpg",
        "compiladores optimización registros memoria caché",
    );

    let found = find_similar_documents(&base, &[half, blank, image], 90.0, &no_progress).unwrap();

    assert!(found.matches.is_empty(), "half-related text is below 90%");
    assert_eq!(found.unreadable, 1, "the blank file is counted");
    assert_eq!(found.too_big, 0);
}

#[test]
fn documents_over_the_limit_are_skipped_not_read() {
    let dir = temp_dir("similarity_too_big");
    let base = doc(&dir, "base.txt", "teoría de grafos caminos mínimos");
    let mut huge = doc(&dir, "huge.txt", "teoría de grafos caminos mínimos");
    huge.size_bytes = MAX_DOCUMENT_BYTES + 1; // pretend: writing 50 MB is too slow for a test

    let found = find_similar_documents(&base, &[huge], 0.0, &no_progress).unwrap();

    assert!(found.matches.is_empty());
    assert_eq!(found.too_big, 1);
}

#[test]
fn base_without_text_or_words_is_an_error() {
    let dir = temp_dir("similarity_errors");
    let blank = doc(&dir, "blank.txt", "");
    let stop = doc(&dir, "stop.txt", "el de la y que para");

    let err = find_similar_documents(&blank, &[], 30.0, &no_progress).unwrap_err();
    assert_eq!(err, SimilarityError::NoText);
    let err = find_similar_documents(&stop, &[], 30.0, &no_progress).unwrap_err();
    assert_eq!(err, SimilarityError::NoWords);
}

#[test]
fn a_damaged_pdf_counts_as_unreadable_without_crashing() {
    let dir = temp_dir("similarity_bad_pdf");
    let base = doc(&dir, "base.txt", "criptografía asimétrica claves públicas");
    let pdfs: Vec<FileInfo> = (0..8)
        .map(|i| doc(&dir, &format!("bad{i}.pdf"), "%PDF-1.4 not really a pdf"))
        .collect();

    let found = find_similar_documents(&base, &pdfs, 0.0, &no_progress).unwrap();

    assert_eq!(found.unreadable, 8);
}

#[test]
fn pairs_are_found_once_most_similar_first_and_unreadable_counted() {
    let dir = temp_dir("similarity_pairs");
    let cv = "ingeniero software rust sistemas embebidos sensores arduino";
    let files = vec![
        doc(&dir, "cv-2024.txt", cv),
        doc(&dir, "cv-2025.md", &format!("{cv} ciberseguridad")),
        doc(&dir, "cv-draft.txt", &format!("{cv} ciberseguridad redes")),
        doc(
            &dir,
            "recipe.txt",
            "receta tradicional paella valenciana mariscos",
        ),
        doc(&dir, "blank.txt", "  "),
        doc(&dir, "photo.jpg", cv),
    ];

    let read = read_documents(&files, &no_progress);
    let found = read.similar_pairs(50.0, &no_progress);

    assert_eq!(read.count(), 4, "the blank file and the image are not read");
    assert_eq!(read.unreadable, 1);
    assert!(found.same_text.is_empty());
    let names: Vec<(&str, &str)> = found
        .pairs
        .iter()
        .map(|p| (p.first.name(), p.second.name()))
        .collect();
    assert_eq!(
        names,
        [
            ("cv-2025.md", "cv-draft.txt"),
            ("cv-2024.txt", "cv-2025.md"),
            ("cv-2024.txt", "cv-draft.txt"),
        ],
        "each pair once, first by path, most similar on top"
    );
}

#[test]
fn copies_with_the_same_text_are_grouped_and_paired_once() {
    let dir = temp_dir("similarity_pairs_copies");
    let cv = "ingeniero software rust sistemas embebidos sensores arduino";
    let files = vec![
        doc(&dir, "a-cv.txt", cv),
        // Same words in another format and layout: the same text
        doc(
            &dir,
            "b-cv.md",
            &format!(
                "# Ingeniero\n\nsoftware, Rust: {}",
                "sistemas embebidos sensores arduino"
            ),
        ),
        doc(&dir, "c-cv-copy.txt", cv),
        doc(&dir, "d-cv-new.txt", &format!("{cv} ciberseguridad")),
        // Same words in another order: different phrases, so not the same text
        doc(
            &dir,
            "e-shuffled.txt",
            "arduino sensores embebidos sistemas rust software ingeniero",
        ),
    ];

    let found = read_documents(&files, &no_progress).similar_pairs(0.0, &no_progress);

    let groups: Vec<Vec<&str>> = found
        .same_text
        .iter()
        .map(|g| g.iter().map(|f| f.name()).collect())
        .collect();
    assert_eq!(groups, [["a-cv.txt", "b-cv.md", "c-cv-copy.txt"]]);
    let a_new = found
        .pairs
        .iter()
        .find(|p| p.second.name() == "d-cv-new.txt" && p.first.name() == "a-cv.txt")
        .expect("the group pairs with the new version through its first file");
    assert_eq!((a_new.first_copies, a_new.second_copies), (2, 0));
    assert!(
        found
            .pairs
            .iter()
            .all(|p| ![p.first.name(), p.second.name()]
                .iter()
                .any(|n| *n == "b-cv.md" || *n == "c-cv-copy.txt")),
        "copies don't pair again on their own"
    );
    assert_eq!(
        found.pairs.len(),
        3,
        "3 distinct texts: a pair for each two"
    );
}

#[test]
fn pairs_of_fewer_than_two_documents_are_none() {
    let dir = temp_dir("similarity_pairs_one");
    let read = read_documents(
        &[doc(&dir, "only.txt", "documento solitario")],
        &no_progress,
    );
    let found = read.similar_pairs(0.0, &no_progress);
    assert!(found.pairs.is_empty() && found.same_text.is_empty());
}

/// `n` distinct words starting at `from`, prefixed `prefix`: "pal5 pal6 …".
fn words(prefix: &str, from: usize, n: usize) -> String {
    (from..from + n)
        .map(|i| format!("{prefix}{i}"))
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn shortened_and_expanded_versions_are_listed_whatever_the_threshold() {
    let dir = temp_dir("similarity_inside");
    let base = words("pal", 0, 100);
    let files = vec![
        doc(&dir, "a-base.txt", &base),
        doc(&dir, "b-half.txt", &words("pal", 0, 50)),
        doc(
            &dir,
            "c-expanded.txt",
            &format!("{base} {}", words("extra", 0, 60)),
        ),
        // 5 words in the middle rewritten: an edit, not a version inside
        doc(
            &dir,
            "d-edited.txt",
            &format!(
                "{} {} {}",
                words("pal", 0, 50),
                words("nuevo", 0, 5),
                words("pal", 55, 45)
            ),
        ),
        // Inside the base, but too short to tell a version from a few words
        doc(&dir, "e-note.txt", &words("pal", 0, 6)),
    ];

    // 99%: only versions get through, however low they score
    let found = read_documents(&files, &no_progress).similar_pairs(99.0, &no_progress);

    let listed: Vec<(&str, &str, Inside)> = found
        .pairs
        .iter()
        .map(|p| (p.first.name(), p.second.name(), p.inside))
        .collect();
    for expected in [
        ("a-base.txt", "b-half.txt", Inside::SecondInFirst),
        ("a-base.txt", "c-expanded.txt", Inside::FirstInSecond),
        ("b-half.txt", "c-expanded.txt", Inside::FirstInSecond),
        ("b-half.txt", "d-edited.txt", Inside::FirstInSecond),
    ] {
        assert!(
            listed.contains(&expected),
            "missing {expected:?} in {listed:?}"
        );
    }
    assert!(
        !listed
            .iter()
            .any(|(a, b, _)| *a == "e-note.txt" || *b == "e-note.txt"),
        "too short to count as a version: {listed:?}"
    );
    assert!(
        listed
            .iter()
            .all(|(a, b, _)| !(*a == "a-base.txt" && *b == "d-edited.txt")),
        "an edit is not a version inside the other: {listed:?}"
    );
}

#[test]
fn with_one_document_the_version_is_described_from_the_base() {
    let dir = temp_dir("similarity_inside_one");
    let base = doc(&dir, "base.txt", &words("pal", 0, 100));
    let longer = doc(
        &dir,
        "longer.txt",
        &format!("{} {}", words("pal", 0, 100), words("extra", 0, 60)),
    );
    let shorter = doc(&dir, "shorter.txt", &words("pal", 0, 50));

    let found = find_similar_documents(&base, &[longer, shorter], 99.0, &no_progress).unwrap();

    let inside: Vec<(&str, Inside)> = found
        .matches
        .iter()
        .map(|m| (m.candidate_file.name(), m.inside))
        .collect();
    assert_eq!(
        inside,
        [
            ("longer.txt", Inside::FirstInSecond),
            ("shorter.txt", Inside::SecondInFirst)
        ]
    );
}
