//! Every document against every other: the pairs of similar documents in a
//! folder, such as versions of the same CV saved under different names.
//! Documents with the same text are grouped first and compared once.

use super::{Document, Inside, ReadDocuments, calculate_composite_score};
use crate::core::Progress;
use crate::core::duplicates::hashing::hash_threads;
use crate::core::models::FileInfo;
use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::Hasher;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

/// Two documents whose content reaches the threshold.
#[derive(Debug, Clone)]
pub struct SimilarPair {
    /// The one whose path sorts first.
    pub first: FileInfo,
    pub second: FileInfo,
    /// How many other files have the same text as `first` (see
    /// `SimilarPairs::same_text`); they would pair the same way.
    pub first_copies: usize,
    /// The same for `second`.
    pub second_copies: usize,
    /// Composite similarity percentage (0.0 to 100.0).
    pub similarity_percentage: f64,
    /// Number of unique keywords both documents share.
    pub shared_keyword_count: usize,
    /// Number of bigrams (word pairs) both documents share.
    pub shared_bigram_count: usize,
    /// Whether one holds the other (a shortened or expanded version).
    pub inside: Inside,
}

/// What comparing every document with every other found.
#[derive(Debug, Default)]
pub struct SimilarPairs {
    /// Groups of 2 or more documents with the same text (as in "same text",
    /// 100%), each sorted by path, the groups by their first path. Only the
    /// first of each group takes part in `pairs`.
    pub same_text: Vec<Vec<FileInfo>>,
    /// Pairs at or above the threshold, most similar first.
    pub pairs: Vec<SimilarPair>,
}

impl ReadDocuments {
    /// Groups the documents with the same text, then finds every pair of
    /// groups at least `min_threshold_percentage` similar, or one inside the
    /// other (see `Inside`), most similar first (equal scores by path).
    ///
    /// Each group is compared with every later one, the rows spread over a
    /// few threads. `on_progress` gets `(done, total)` over the groups whose
    /// comparisons are finished.
    // ponytail: n² comparisons, fine for the few thousand documents a folder
    // holds. Past that, skip pairs whose sizes alone rule out the threshold.
    pub fn similar_pairs(
        &self,
        min_threshold_percentage: f64,
        on_progress: Progress,
    ) -> SimilarPairs {
        let groups = same_text_groups(&self.documents);
        let next = AtomicUsize::new(0);
        let done = AtomicUsize::new(0);
        let pairs = Mutex::new(Vec::new());
        on_progress(0, groups.len());

        thread::scope(|scope| {
            for _ in 0..hash_threads().clamp(1, groups.len().max(1)) {
                scope.spawn(|| {
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(group_a) = groups.get(i) else {
                            break;
                        };
                        let (file_a, a) = &self.documents[group_a[0]];
                        let mut found = Vec::new();
                        for group_b in &groups[i + 1..] {
                            let (file_b, b) = &self.documents[group_b[0]];
                            let score = calculate_composite_score(a, b);
                            if score.listed(min_threshold_percentage) {
                                // Groups are ordered by their first path:
                                // `file_a` sorts first
                                found.push(SimilarPair {
                                    first: file_a.clone(),
                                    second: file_b.clone(),
                                    first_copies: group_a.len() - 1,
                                    second_copies: group_b.len() - 1,
                                    similarity_percentage: score.similarity,
                                    shared_keyword_count: score.shared_words,
                                    shared_bigram_count: score.shared_bigrams,
                                    inside: score.inside,
                                });
                            }
                        }
                        pairs.lock().unwrap().extend(found);
                        on_progress(done.fetch_add(1, Ordering::Relaxed) + 1, groups.len());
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
        let same_text = groups
            .iter()
            .filter(|group| group.len() > 1)
            .map(|group| group.iter().map(|&i| self.documents[i].0.clone()).collect())
            .collect();
        SimilarPairs { same_text, pairs }
    }
}

/// The documents grouped by same text, as indexes into `documents` (which is
/// sorted by path): each group in path order, the groups by their first
/// document. Documents are bucketed by a hash of their terms, then split by
/// real equality, so a hash collision can never join different texts.
fn same_text_groups(documents: &[(FileInfo, Document)]) -> Vec<Vec<usize>> {
    let mut buckets: HashMap<u64, Vec<Vec<usize>>> = HashMap::new();
    for (i, (_, document)) in documents.iter().enumerate() {
        let mut hasher = DefaultHasher::new();
        document.words.hash_into(&mut hasher);
        document.bigrams.hash_into(&mut hasher);
        let bucket = buckets.entry(hasher.finish()).or_default();
        match bucket
            .iter_mut()
            .find(|group| documents[group[0]].1 == *document)
        {
            Some(group) => group.push(i),
            None => bucket.push(vec![i]),
        }
    }
    let mut groups: Vec<Vec<usize>> = buckets.into_values().flatten().collect();
    groups.sort_unstable_by_key(|group| group[0]);
    groups
}
