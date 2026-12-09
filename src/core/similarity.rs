//! Comparing documents by content.
//!
//! ## How it works
//!
//! The analysis uses a **Composite Score** that combines three metrics:
//!
//! 1. **Shared vocabulary (50%)**: How similar the vocabulary is between documents.
//!    If two papers cover the same topics, their keywords will repeat.
//!    → Uses weighted Jaccard over word counts: a word a document keeps
//!    coming back to weighs more than one it mentions once.
//!
//! 2. **Common phrases (40%)**: Whether the same words also appear consecutively
//!    in the same order (bigrams = pairs of words).
//!    → Uses weighted Jaccard over bigram (2-word shingle) counts.
//!
//! 3. **Length ratio (10%)**: Penalizes documents of very different sizes,
//!    since a 5-word text will always share "similarity" with a 5000-word one.
//!
//! The final result is a percentage from 0% to 100% reflecting how similar
//! two documents are in **real content**, not just isolated words.

use crate::core::Progress;
use crate::core::docx::docx_text;
use crate::core::duplicates::hashing::hash_threads;
use crate::core::files::is_document;
use crate::core::models::FileInfo;
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::fs;
use std::panic;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex, Once};
use std::thread;

/// Minimum similarity shown when the user doesn't choose one.
pub const DEFAULT_THRESHOLD: f64 = 30.0;
/// From this score up, documents count as very similar.
pub const VERY_SIMILAR: f64 = 70.0;
/// From this score up (and below `VERY_SIMILAR`), documents count as related.
pub const RELATED: f64 = 40.0;
/// Candidates bigger than this are skipped: a text file this size is a log or
/// a dataset, not a document, and reading it whole would only eat memory.
/// The base file chosen by the user is always read.
pub const MAX_DOCUMENT_BYTES: u64 = 50 * 1024 * 1024;

/// Contains the result of comparing two documents by their content.
#[derive(Debug, Clone)]
pub struct SimilarityMatch {
    pub candidate_file: FileInfo,
    /// Composite similarity percentage (0.0 to 100.0).
    pub similarity_percentage: f64,
    /// Number of unique keywords both documents share.
    pub shared_keyword_count: usize,
    /// Number of bigrams (word pairs) both documents share.
    pub shared_bigram_count: usize,
}

/// Why a base document can't be compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SimilarityError {
    /// No text could be extracted: empty, binary, or a scanned PDF.
    NoText,
    /// There was text, but nothing left after removing stopwords and short words.
    NoWords,
}

impl fmt::Display for SimilarityError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            SimilarityError::NoText => {
                "Could not extract text from the base file. It may be empty, binary or a scanned PDF."
            }
            SimilarityError::NoWords => {
                "The base file contains no analyzable words after cleaning."
            }
        })
    }
}

impl std::error::Error for SimilarityError {}

/// What a comparison found, and how many candidates it couldn't look at.
#[derive(Debug, Default)]
pub struct SimilarDocuments {
    /// Matches at or above the threshold, most similar first.
    pub matches: Vec<SimilarityMatch>,
    /// Documents with no text to read: blank, damaged, or scanned PDFs.
    pub unreadable: usize,
    /// Documents skipped for being over `MAX_DOCUMENT_BYTES`.
    pub too_big: usize,
}

// ─────────────────────────────────────────────────────────────
// TEXT EXTRACTION
// ─────────────────────────────────────────────────────────────

/// Extracts text content from a file based on its type.
///
/// - **PDF**: uses the `pdf-extract` crate to parse internal content.
/// - **Word (.docx)**: the body text, see `core::docx`.
/// - **Any other text format** (txt, md, rs, json, etc.): direct read.
///
/// Returns `None` if the file cannot be read.
pub fn extract_text_from_file(file: &FileInfo) -> Option<String> {
    match file.extension_or("") {
        "pdf" => read_pdf(&file.path),
        "docx" => docx_text(&file.path),
        _ => fs::read_to_string(&file.path).ok(),
    }
}

thread_local! {
    /// True while this thread is inside `pdf_extract`.
    static IN_PDF: Cell<bool> = const { Cell::new(false) };
}

/// The text of a PDF. pdf-extract panics on some malformed PDFs: the panic is
/// caught and the file treated as unreadable. A panic hook, installed once,
/// keeps those panics off the screen and lets every other panic through.
/// (Swapping the hook around each call instead isn't safe with several
/// threads reading PDFs: one could restore the hook while another is inside.)
fn read_pdf(path: &Path) -> Option<String> {
    static QUIET_PDF_PANICS: Once = Once::new();
    QUIET_PDF_PANICS.call_once(|| {
        let previous = panic::take_hook();
        panic::set_hook(Box::new(move |info| {
            if !IN_PDF.get() {
                previous(info);
            }
        }));
    });

    IN_PDF.set(true);
    let result = panic::catch_unwind(|| pdf_extract::extract_text(path));
    IN_PDF.set(false);
    result.ok()?.ok()
}

// ─────────────────────────────────────────────────────────────
// TEXT PROCESSING
// ─────────────────────────────────────────────────────────────

/// Common words (stopwords) in Spanish and English that carry no thematic
/// meaning and should be excluded from the analysis.
///
/// This improves accuracy: if two documents share "para", "este", "the",
/// that does not make them similar in content. Only words of 3 or more letters
/// are listed: shorter ones are dropped anyway. Spanish words appear with and
/// without their accent, since both spellings show up in real documents.
// Kept hand-formatted, one language per block: rustfmt can't place the
// language comments stably inside the array.
#[rustfmt::skip]
const STOPWORDS: &[&str] = &[
    // Spanish
    "los", "las", "una", "unos", "unas", "uno", "con", "por", "para", "del",
    "que", "qué", "son", "nos", "han", "pero", "como", "cómo", "mas", "más",
    "sus", "les", "sin", "ser", "fue", "era", "hay", "muy", "sobre", "entre",
    "este", "esta", "está", "estos", "estas", "ese", "esa", "esos", "esas",
    "eso", "esto", "están", "estan", "cuando", "donde", "dónde", "porque",
    "cual", "cuál", "otro", "otra", "otros", "otras", "todo", "toda", "todos",
    "todas", "también", "tambien", "hasta", "desde", "tiene", "puede", "ella",
    "ellos", "ellas", "mismo", "misma", "aquí", "aqui", "así", "asi", "sino",
    "según", "segun", "cada", "algo", "nada", "bien", "solo", "sólo", "había",
    "habia", "sea",
    // English
    "the", "are", "was", "were", "been", "being", "have", "has", "had", "does",
    "did", "will", "would", "should", "could", "may", "might", "shall", "can",
    "for", "with", "from", "this", "that", "these", "those", "its", "she",
    "they", "you", "and", "but", "not", "all", "any", "each", "both", "few",
    "more", "most", "than", "then", "there", "their", "them", "what", "which",
    "who", "when", "where", "why", "how", "about", "into", "out", "over",
    "also", "just", "only", "such", "other", "some", "our", "your", "his",
    "her", "very",
];

/// `STOPWORDS` as a set, built once.
static STOPWORD_SET: LazyLock<HashSet<&str>> =
    LazyLock::new(|| STOPWORDS.iter().copied().collect());

/// Converts text into a list of clean, meaningful words:
///
/// 1. Splits on anything that isn't a letter or a digit (spaces, punctuation).
/// 2. Converts everything to lowercase.
/// 3. Discards very short words (one or two letters, counting "é" as one)
///    and common stopwords.
pub fn tokenize_words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .map(str::to_lowercase)
        .filter(|w| w.chars().count() > 2 && !STOPWORD_SET.contains(w.as_str()))
        .collect()
}

/// Generates the n-grams (phrases of `n` consecutive words) of a token
/// list, repeats included.
///
/// ### Example (n=2, bigrams):
/// `["intelligence", "artificial", "applied"]`
/// → `["intelligence artificial", "artificial applied"]`
///
/// Bigrams detect not just shared words, but whether they appear
/// in the same context (adjacent order).
pub fn create_shingles(words: &[String], n: usize) -> Vec<String> {
    if words.len() < n {
        // Fewer words than the n-gram size: fall back to individual words
        // so we don't return nothing.
        return words.to_vec();
    }
    words.windows(n).map(|window| window.join(" ")).collect()
}

/// How much each term weighs in a document: `1 + ln(times it appears)`.
///
/// The logarithm keeps repetition meaningful without letting it take over:
/// a word used 100 times weighs 5.6, not 100, so one obsessive word can't
/// sink an otherwise matching document.
pub type Weights = HashMap<String, f64>;

/// The weight of each distinct term in `terms` (see `Weights`).
pub fn term_weights(terms: Vec<String>) -> Weights {
    let mut counts: HashMap<String, u32> = HashMap::new();
    for term in terms {
        *counts.entry(term).or_default() += 1;
    }
    counts
        .into_iter()
        .map(|(term, n)| (term, 1.0 + f64::from(n).ln()))
        .collect()
}

/// A document reduced to what the comparison looks at.
struct Document {
    /// Its meaningful words, weighted by how often they appear.
    words: Weights,
    /// Its pairs of consecutive words, weighted the same way.
    bigrams: Weights,
}

impl Document {
    /// Reads `file` and breaks its text into words and bigrams. `None` if no
    /// text could be extracted (unreadable, binary, a scanned PDF) or it is
    /// blank. A text with no meaningful words still gives a document.
    fn read(file: &FileInfo) -> Option<Document> {
        let text = extract_text_from_file(file).filter(|text| !text.trim().is_empty())?;
        let words = tokenize_words(&text);
        Some(Document {
            bigrams: term_weights(create_shingles(&words, 2)),
            words: term_weights(words),
        })
    }
}

// ─────────────────────────────────────────────────────────────
// SIMILARITY CALCULATION
// ─────────────────────────────────────────────────────────────

/// Calculates the **weighted Jaccard coefficient** between two documents'
/// term weights.
///
/// Formula: `Σ min(a, b) / Σ max(a, b)` over every term in either document.
/// With every weight at 1 it is the plain Jaccard coefficient
/// (`|A ∩ B| / |A ∪ B|`); with real weights, the terms both documents repeat
/// count for more.
///
/// Result: a value between 0.0% (nothing in common) and 100.0% (the same
/// terms, as often). Also returns the number of terms both share.
pub fn weighted_jaccard(a: &Weights, b: &Weights) -> (f64, usize) {
    if a.is_empty() && b.is_empty() {
        return (100.0, 0);
    }
    // Walk the smaller map and look terms up in the bigger one.
    let (small, big) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    let mut min_sum = 0.0;
    let mut shared = 0;
    for (term, weight) in small {
        if let Some(other) = big.get(term) {
            min_sum += weight.min(*other);
            shared += 1;
        }
    }
    // Σ max = Σ a + Σ b − Σ min, since min + max = a + b for every term.
    let max_sum = a.values().sum::<f64>() + b.values().sum::<f64>() - min_sum;
    if max_sum <= 0.0 {
        return (0.0, shared);
    }
    ((min_sum / max_sum * 100.0).min(100.0), shared)
}

/// Calculates the **Composite Similarity Score** between two already-processed
/// documents (represented by their weighted words and bigrams).
///
/// ### Weighting:
/// - 50% → Vocabulary similarity (shared unique words)
/// - 40% → Phrase/bigram similarity (shared context)
/// - 10% → Length-difference penalty
///
/// ### Why this combination?
/// Vocabulary-only similarity can be misleading: two documents may share
/// keywords without being truly similar. Adding bigrams requires words to
/// appear together, which indicates genuinely shared structure and content.
fn calculate_composite_score(a: &Document, b: &Document) -> (f64, usize, usize) {
    let (vocab_sim, shared_words) = weighted_jaccard(&a.words, &b.words);
    let (bigram_sim, shared_bigrams) = weighted_jaccard(&a.bigrams, &b.bigrams);

    // Length penalty: if one document is much longer than the other,
    // slightly reduce the score. Computed as the ratio of the shorter
    // to the longer document (result between 0.0 and 1.0).
    let len_a = a.words.len() as f64;
    let len_b = b.words.len() as f64;
    let length_ratio = if len_a == 0.0 || len_b == 0.0 {
        0.0
    } else {
        len_a.min(len_b) / len_a.max(len_b)
    };
    let length_penalty_score = length_ratio * 100.0;

    // Final weighted score
    let composite = (vocab_sim * 0.50) + (bigram_sim * 0.40) + (length_penalty_score * 0.10);

    (composite, shared_words, shared_bigrams)
}

// ─────────────────────────────────────────────────────────────
// MAIN COMPARISON FUNCTION
// ─────────────────────────────────────────────────────────────

/// Compares a base document against a list of candidates and returns
/// those that reach the minimum similarity threshold, most similar first.
///
/// Candidates are only text or PDF files (never the base file itself), read
/// on a few threads. Those over `MAX_DOCUMENT_BYTES` or with no text are
/// counted in the result instead of compared.
///
/// Returns an error when the base document has no usable text (empty,
/// binary, or a scanned PDF).
///
/// `on_progress` gets `(read, total)` over the other documents to compare.
pub fn find_similar_documents(
    target_file: &FileInfo,
    candidates: &[FileInfo],
    min_threshold_percentage: f64,
    on_progress: Progress,
) -> Result<SimilarDocuments, SimilarityError> {
    let target = Document::read(target_file).ok_or(SimilarityError::NoText)?;
    if target.words.is_empty() {
        return Err(SimilarityError::NoWords);
    }

    let others: Vec<&FileInfo> = candidates
        .iter()
        .filter(|c| c.path != target_file.path && is_document(c))
        .collect();
    let (too_big, others): (Vec<&FileInfo>, Vec<&FileInfo>) = others
        .into_iter()
        .partition(|c| c.size_bytes > MAX_DOCUMENT_BYTES);

    let next = AtomicUsize::new(0);
    let read = AtomicUsize::new(0);
    let unreadable = AtomicUsize::new(0);
    let matches = Mutex::new(Vec::new());
    on_progress(0, others.len());

    // Same thread count as hashing: reading PDFs is CPU-bound in the same way.
    thread::scope(|scope| {
        for _ in 0..hash_threads().clamp(1, others.len().max(1)) {
            scope.spawn(|| {
                while let Some(candidate) = others.get(next.fetch_add(1, Ordering::Relaxed)) {
                    match Document::read(candidate) {
                        None => {
                            unreadable.fetch_add(1, Ordering::Relaxed);
                        }
                        Some(document) => {
                            let (similarity, shared_words, shared_bigrams) =
                                calculate_composite_score(&target, &document);
                            if similarity >= min_threshold_percentage {
                                matches.lock().unwrap().push(SimilarityMatch {
                                    candidate_file: (*candidate).clone(),
                                    similarity_percentage: similarity,
                                    shared_keyword_count: shared_words,
                                    shared_bigram_count: shared_bigrams,
                                });
                            }
                        }
                    }
                    on_progress(read.fetch_add(1, Ordering::Relaxed) + 1, others.len());
                }
            });
        }
    });

    // Most similar first; equal scores by path, so the order doesn't depend
    // on which thread finished first.
    let mut matches = matches.into_inner().unwrap();
    matches.sort_by(|a, b| {
        b.similarity_percentage
            .total_cmp(&a.similarity_percentage)
            .then_with(|| a.candidate_file.path.cmp(&b.candidate_file.path))
    });

    Ok(SimilarDocuments {
        matches,
        unreadable: unreadable.into_inner(),
        too_big: too_big.len(),
    })
}

#[cfg(test)]
#[path = "../tests/core_similarity.rs"]
mod tests;
