//! A document's terms with their weights, and the weighted Jaccard score
//! that compares two of them.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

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

/// A document's weighted terms, ready to be compared fast: each term as a
/// hash of its text, sorted, with the sum of the weights. Comparing two of
/// them is then one walk over both lists, with no lookups by text, which is
/// what keeps comparing every pair of a few thousand documents in seconds.
// ponytail: two different terms with the same 64-bit hash would count as
// one; with a few thousand terms per document the odds are about 1 in 10^12.
#[derive(PartialEq)]
pub struct Terms {
    sorted: Vec<(u64, f64)>,
    total: f64,
}

impl From<Weights> for Terms {
    fn from(weights: Weights) -> Terms {
        let mut sorted: Vec<(u64, f64)> = weights
            .into_iter()
            .map(|(term, weight)| {
                // Fixed keys: the same term hashes the same in every document
                let mut hasher = DefaultHasher::new();
                term.hash(&mut hasher);
                (hasher.finish(), weight)
            })
            .collect();
        sorted.sort_unstable_by_key(|&(hash, _)| hash);
        let total = sorted.iter().map(|&(_, weight)| weight).sum();
        Terms { sorted, total }
    }
}

impl Terms {
    /// How many distinct terms there are.
    pub fn count(&self) -> usize {
        self.sorted.len()
    }

    /// Feeds every term and weight to `hasher`: equal `Terms` hash the same.
    pub fn hash_into(&self, hasher: &mut impl Hasher) {
        for &(hash, weight) in &self.sorted {
            hash.hash(hasher);
            weight.to_bits().hash(hasher);
        }
    }
}

/// What two documents' terms have in common: the basis of both the
/// weighted Jaccard score and of containment.
pub struct Overlap {
    /// Σ min(a, b) over every term: the weight both documents share.
    min_sum: f64,
    /// How many distinct terms both have.
    pub shared: usize,
}

/// Walks both sorted lists together, like a merge, adding up what they share.
pub fn overlap(a: &Terms, b: &Terms) -> Overlap {
    let (mut i, mut j) = (0, 0);
    let mut min_sum = 0.0;
    let mut shared = 0;
    while let (Some(&(hash_a, weight_a)), Some(&(hash_b, weight_b))) =
        (a.sorted.get(i), b.sorted.get(j))
    {
        match hash_a.cmp(&hash_b) {
            Ordering::Less => i += 1,
            Ordering::Greater => j += 1,
            Ordering::Equal => {
                min_sum += weight_a.min(weight_b);
                shared += 1;
                i += 1;
                j += 1;
            }
        }
    }
    Overlap { min_sum, shared }
}

impl Overlap {
    /// How much of `side`'s weight the other document also has, from 0.0%
    /// to 100.0%: with `side` the shorter document, 100% means all of it is
    /// inside the longer one. `side` must be one of the two documents.
    pub fn share_of(&self, side: &Terms) -> f64 {
        if side.total <= 0.0 {
            return 0.0;
        }
        (self.min_sum / side.total * 100.0).min(100.0)
    }
}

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
pub fn weighted_jaccard(a: &Terms, b: &Terms) -> (f64, usize) {
    jaccard(a, b, &overlap(a, b))
}

/// `weighted_jaccard` from an `overlap` already worked out.
pub fn jaccard(a: &Terms, b: &Terms, overlap: &Overlap) -> (f64, usize) {
    if a.sorted.is_empty() && b.sorted.is_empty() {
        return (100.0, 0);
    }
    // Σ max = Σ a + Σ b − Σ min, since min + max = a + b for every term.
    let max_sum = a.total + b.total - overlap.min_sum;
    if max_sum <= 0.0 {
        return (0.0, overlap.shared);
    }
    (
        (overlap.min_sum / max_sum * 100.0).min(100.0),
        overlap.shared,
    )
}
