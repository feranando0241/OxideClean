//! Every document against every other: the pairs of similar documents in a
//! folder, such as versions of the same CV saved under different names.

use super::{ReadDocuments, calculate_composite_score};
use crate::core::Progress;
use crate::core::duplicates::hashing::hash_threads;
use crate::core::models::FileInfo;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

/// Two documents whose content reaches the threshold.
#[derive(Debug, Clone)]
pub struct SimilarPair {
    /// The one whose path sorts first.
    pub first: FileInfo,
    pub second: FileInfo,
    /// Composite similarity percentage (0.0 to 100.0).
    pub similarity_percentage: f64,
    /// Number of unique keywords both documents share.
    pub shared_keyword_count: usize,
    /// Number of bigrams (word pairs) both documents share.
    pub shared_bigram_count: usize,
}

impl ReadDocuments {
    /// Every pair of these documents at least `min_threshold_percentage`
    /// similar, most similar first (equal scores by path).
    ///
    /// Each document is compared with every later one, the rows spread over
    /// a few threads. `on_progress` gets `(done, total)` over the documents
    /// whose comparisons are finished.
    // ponytail: n² comparisons, fine for the few thousand documents a folder
    // holds. Past that, skip pairs whose sizes alone rule out the threshold.
    pub fn similar_pairs(
        &self,
        min_threshold_percentage: f64,
        on_progress: Progress,
    ) -> Vec<SimilarPair> {
        let documents = &self.documents;
        let next = AtomicUsize::new(0);
        let done = AtomicUsize::new(0);
        let pairs = Mutex::new(Vec::new());
        on_progress(0, documents.len());

        thread::scope(|scope| {
            for _ in 0..hash_threads().clamp(1, documents.len().max(1)) {
                scope.spawn(|| {
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some((file_a, a)) = documents.get(i) else {
                            break;
                        };
                        let mut found = Vec::new();
                        for (file_b, b) in &documents[i + 1..] {
                            let (similarity, shared_words, shared_bigrams) =
                                calculate_composite_score(a, b);
                            if similarity >= min_threshold_percentage {
                                // `documents` is sorted by path: `file_a` sorts first
                                found.push(SimilarPair {
                                    first: file_a.clone(),
                                    second: file_b.clone(),
                                    similarity_percentage: similarity,
                                    shared_keyword_count: shared_words,
                                    shared_bigram_count: shared_bigrams,
                                });
                            }
                        }
                        pairs.lock().unwrap().extend(found);
                        on_progress(done.fetch_add(1, Ordering::Relaxed) + 1, documents.len());
                    }
                });
            }
        });

        let mut pairs = pairs.into_inner().unwrap();
        pairs.sort_by(|a, b| {
            b.similarity_percentage
                .total_cmp(&a.similarity_percentage)
                .then_with(|| a.first.path.cmp(&b.first.path))
                .then_with(|| a.second.path.cmp(&b.second.path))
        });
        pairs
    }
}
