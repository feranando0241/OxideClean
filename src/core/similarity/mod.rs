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
//!
//! Two ways to use it: one document against the others
//! (`find_similar_documents`), or every document against every other
//! (`read_documents`, then `ReadDocuments::similar_pairs`, in `pairs`).
//! Files with the same text as another can then be moved to the Trash,
//! always keeping one (`trash`).

use crate::core::Progress;
use crate::core::docx::docx_text;
use crate::core::duplicates::hashing::hash_threads;
use crate::core::files::is_document;
use crate::core::models::FileInfo;
use std::cell::Cell;
use std::collections::HashSet;
use std::fmt;
use std::fs;
use std::panic;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex, Once};
use std::thread;

mod pairs;
mod terms;
mod trash;
pub use pairs::{SimilarPair, SimilarPairs};
use terms::{Terms, jaccard, overlap, term_weights, weighted_jaccard};
pub use trash::{
    SameTextMove, SameTextSkip, SameTextTrashReport, plan_same_text_moves, trash_same_text,
};

/// Minimum similarity shown when the user doesn't choose one.
pub const DEFAULT_THRESHOLD: f64 = 30.0;
/// From this score up, documents count as very similar.
pub const VERY_SIMILAR: f64 = 70.0;
/// From this score up (and below `VERY_SIMILAR`), documents count as related.
pub const RELATED: f64 = 40.0;
/// Share of a document's phrases (weighted) that must be in another for it
/// to count as inside it: a shortened version of it, or the other an
/// expanded one.
pub const CONTAINED: f64 = 95.0;
/// For a document to be inside another, the other's share inside it must
/// stay below this: the longer one has at least a tenth more. Without it, an
/// edit (5% of a text rewritten leaves about 95% both ways) would read as a
/// shortened version. Measured on real documents: a copy cut to 90% gave
/// 100% / 89.5%, a 5% edit 95.2% / 94.5%.
const CONTAINER_BELOW: f64 = 90.0;
/// Fewest distinct phrases a document needs to count as inside another, so
/// a three-word note isn't "inside" every document that uses those words.
const MIN_CONTAINED_PHRASES: usize = 20;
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
    /// Whether one holds the other; "first" is the base document, "second"
    /// the candidate.
    pub inside: Inside,
}

/// Which of two compared documents holds almost all of the other's
/// phrases (`CONTAINED` or more): a shortened or an expanded version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Inside {
    /// Neither, or both: then they are simply very close.
    Neither,
    FirstInSecond,
    SecondInFirst,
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

/// A document reduced to what the comparison looks at. Two documents are
/// equal when they have the same text: the same words and phrases, as often.
#[derive(PartialEq)]
struct Document {
    /// Its meaningful words, weighted by how often they appear.
    words: Terms,
    /// Its pairs of consecutive words, weighted the same way.
    bigrams: Terms,
}

impl Document {
    /// Reads `file` and breaks its text into words and bigrams. `None` if no
    /// text could be extracted (unreadable, binary, a scanned PDF) or it is
    /// blank. A text with no meaningful words still gives a document.
    fn read(file: &FileInfo) -> Option<Document> {
        let text = extract_text_from_file(file).filter(|text| !text.trim().is_empty())?;
        let words = tokenize_words(&text);
        Some(Document {
            bigrams: term_weights(create_shingles(&words, 2)).into(),
            words: term_weights(words).into(),
        })
    }
}

// ─────────────────────────────────────────────────────────────
// SIMILARITY CALCULATION
// ─────────────────────────────────────────────────────────────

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
fn calculate_composite_score(a: &Document, b: &Document) -> Score {
    let (vocab_sim, shared_words) = weighted_jaccard(&a.words, &b.words);
    let phrases = overlap(&a.bigrams, &b.bigrams);
    let (bigram_sim, shared_bigrams) = jaccard(&a.bigrams, &b.bigrams, &phrases);

    // Length penalty: if one document is much longer than the other,
    // slightly reduce the score. Computed as the ratio of the shorter
    // to the longer document (result between 0.0 and 1.0).
    let len_a = a.words.count() as f64;
    let len_b = b.words.count() as f64;
    let length_ratio = if len_a == 0.0 || len_b == 0.0 {
        0.0
    } else {
        len_a.min(len_b) / len_a.max(len_b)
    };
    let length_penalty_score = length_ratio * 100.0;

    // Final weighted score
    let composite = (vocab_sim * 0.50) + (bigram_sim * 0.40) + (length_penalty_score * 0.10);

    // One inside the other: nearly all of its phrases are in the other,
    // which has clearly more (otherwise they'd just be very close).
    let is_inside = |doc: &Document, other: &Document| {
        doc.bigrams.count() >= MIN_CONTAINED_PHRASES
            && phrases.share_of(&doc.bigrams) >= CONTAINED
            && phrases.share_of(&other.bigrams) < CONTAINER_BELOW
    };
    let inside = if is_inside(a, b) {
        Inside::FirstInSecond
    } else if is_inside(b, a) {
        Inside::SecondInFirst
    } else {
        Inside::Neither
    };

    Score {
        similarity: composite,
        shared_words,
        shared_bigrams,
        inside,
    }
}

/// How two documents compare.
struct Score {
    similarity: f64,
    shared_words: usize,
    shared_bigrams: usize,
    inside: Inside,
}

impl Score {
    /// True if it should be listed: at or above `threshold`, or one document
    /// inside the other, which is a version of it however low the score
    /// (half of a document scores about 50%).
    fn listed(&self, threshold: f64) -> bool {
        self.similarity >= threshold || self.inside != Inside::Neither
    }
}

// ─────────────────────────────────────────────────────────────
// MAIN COMPARISON FUNCTION
// ─────────────────────────────────────────────────────────────

/// The documents among some files, read and ready to compare, and how many
/// couldn't be.
pub struct ReadDocuments {
    /// Each document with its file, sorted by path.
    documents: Vec<(FileInfo, Document)>,
    /// Documents with no text to read: blank, damaged, or scanned PDFs.
    pub unreadable: usize,
    /// Documents skipped for being over `MAX_DOCUMENT_BYTES`.
    pub too_big: usize,
}

impl ReadDocuments {
    /// How many documents were read.
    pub fn count(&self) -> usize {
        self.documents.len()
    }
}

/// Reads the documents among `files` (text, PDF or Word, see `is_document`)
/// on a few threads. Those over `MAX_DOCUMENT_BYTES` or with no text are
/// counted instead of kept.
///
/// `on_progress` gets `(read, total)` over the documents.
pub fn read_documents(files: &[FileInfo], on_progress: Progress) -> ReadDocuments {
    let (too_big, files): (Vec<&FileInfo>, Vec<&FileInfo>) = files
        .iter()
        .filter(|f| is_document(f))
        .partition(|f| f.size_bytes > MAX_DOCUMENT_BYTES);

    let next = AtomicUsize::new(0);
    let read = AtomicUsize::new(0);
    let unreadable = AtomicUsize::new(0);
    let documents = Mutex::new(Vec::with_capacity(files.len()));
    on_progress(0, files.len());

    // Same thread count as hashing: reading PDFs is CPU-bound in the same way.
    thread::scope(|scope| {
        for _ in 0..hash_threads().clamp(1, files.len().max(1)) {
            scope.spawn(|| {
                while let Some(&file) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
                    match Document::read(file) {
                        Some(document) => documents.lock().unwrap().push((file.clone(), document)),
                        None => {
                            unreadable.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                    on_progress(read.fetch_add(1, Ordering::Relaxed) + 1, files.len());
                }
            });
        }
    });

    // Sorted by path, so results don't depend on which thread read what.
    let mut documents = documents.into_inner().unwrap();
    documents.sort_by(|(a, _), (b, _)| a.path.cmp(&b.path));
    ReadDocuments {
        documents,
        unreadable: unreadable.into_inner(),
        too_big: too_big.len(),
    }
}

/// Compares a base document against a list of candidates and returns
/// those that reach the minimum similarity threshold, or that hold or sit
/// inside the base document (see `Inside`), most similar first.
///
/// Candidates are the documents among `candidates` other than the base file,
/// read with `read_documents`.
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
    if target.words.count() == 0 {
        return Err(SimilarityError::NoWords);
    }

    let others: Vec<FileInfo> = candidates
        .iter()
        .filter(|c| c.path != target_file.path)
        .cloned()
        .collect();
    let read = read_documents(&others, on_progress);

    let mut matches: Vec<SimilarityMatch> = read
        .documents
        .into_iter()
        .filter_map(|(file, document)| {
            let score = calculate_composite_score(&target, &document);
            score
                .listed(min_threshold_percentage)
                .then_some(SimilarityMatch {
                    candidate_file: file,
                    similarity_percentage: score.similarity,
                    shared_keyword_count: score.shared_words,
                    shared_bigram_count: score.shared_bigrams,
                    inside: score.inside,
                })
        })
        .collect();

    // Most similar first; equal scores by path.
    matches.sort_by(|a, b| {
        b.similarity_percentage
            .total_cmp(&a.similarity_percentage)
            .then_with(|| a.candidate_file.path.cmp(&b.candidate_file.path))
    });

    Ok(SimilarDocuments {
        matches,
        unreadable: read.unreadable,
        too_big: read.too_big,
    })
}

#[cfg(test)]
#[path = "../../tests/core_similarity.rs"]
mod tests;
