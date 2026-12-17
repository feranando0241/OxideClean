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

use crate::core::test_support::{ProgressSeen, doc, file_info, no_progress, temp_dir};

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
    // Pretend sizes: writing 50 MB is too slow for a test. Written out, not
    // MAX_DOCUMENT_BYTES, so changing the limit must fail this test.
    let mut huge = doc(&dir, "huge.txt", "teoría de grafos caminos mínimos");
    huge.size_bytes = 50 * 1024 * 1024 + 1;
    let mut thesis = doc(&dir, "thesis.txt", "teoría de grafos caminos mínimos");
    thesis.size_bytes = 10 * 1024 * 1024;

    let found = find_similar_documents(&base, &[huge, thesis], 0.0, &no_progress).unwrap();

    let names: Vec<&str> = found
        .matches
        .iter()
        .map(|m| m.candidate_file.name())
        .collect();
    assert_eq!(names, ["thesis.txt"], "a long thesis is still read");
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

    let (reading, pairing) = (ProgressSeen::default(), ProgressSeen::default());
    let read = read_documents(&files, &|done, total| reading.report(done, total));
    let found = read.similar_pairs(50.0, &|done, total| pairing.report(done, total));

    assert_eq!(reading.ended_at(), (5, 5), "every document but the image");
    assert_eq!(pairing.ended_at(), (4, 4), "every document read");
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

#[test]
fn the_score_weighs_words_phrases_and_length_as_documented() {
    let dir = temp_dir("similarity_exact");
    let base = doc(&dir, "base.txt", "grafos nodos aristas caminos");
    let half = doc(&dir, "half.txt", "grafos nodos");

    let found = find_similar_documents(&base, &[half], 0.0, &no_progress).unwrap();

    // Words: 2 of 4 shared. Phrases: 1 of 3. Length: 2 words against 4.
    let expected = 0.5 * 50.0 + 0.4 * (100.0 / 3.0) + 0.1 * 50.0;
    let score = found.matches[0].similarity_percentage;
    assert!((score - expected).abs() < 1e-9, "{} != {}", score, expected);
}

/// A one-page PDF showing `text` in Helvetica, with a correct cross-reference
/// table, as a word processor saves it.
fn pdf(text: &str) -> Vec<u8> {
    let content = format!("BT /F1 12 Tf 72 720 Td ({}) Tj ET", text);
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R \
         /Resources << /Font << /F1 5 0 R >> >> >>"
            .to_string(),
        format!(
            "<< /Length {} >>\nstream\n{}\nendstream",
            content.len(),
            content
        ),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
    ];
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (i, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n{}\nendobj\n", i + 1, body).as_bytes());
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
    for at in offsets {
        out.extend(format!("{:010} 00000 n \n", at).as_bytes());
    }
    out.extend(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n",
            objects.len() + 1,
            xref
        )
        .as_bytes(),
    );
    out
}

#[test]
fn text_is_read_from_a_real_pdf() {
    let dir = temp_dir("similarity_pdf");
    let words = "criptografia asimetrica claves publicas firmas digitales";
    let base = doc(&dir, "base.txt", words);
    let paper = dir.join("paper.pdf");
    fs::write(&paper, pdf(words)).unwrap();

    let found = find_similar_documents(&base, &[file_info(&paper)], 0.0, &no_progress).unwrap();

    assert_eq!(found.unreadable, 0, "the PDF was read");
    assert!(found.matches[0].similarity_percentage >= 99.95);
}

#[test]
fn errors_explain_themselves() {
    assert!(
        SimilarityError::NoText
            .to_string()
            .contains("Could not extract text")
    );
    assert!(
        SimilarityError::NoWords
            .to_string()
            .contains("no analyzable words")
    );
}
