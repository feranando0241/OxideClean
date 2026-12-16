//! Unit tests for `src/core/hash_cache.rs`, loaded there as its `tests` module.

use super::*;
use crate::core::test_support::{set_modified, temp_dir};
use std::time::Duration;

/// A stand-in hash function that records how often it was called.
fn counting_hash(calls: &AtomicUsize) -> impl Fn(&Path) -> io::Result<String> + '_ {
    move |path| {
        calls.fetch_add(1, Ordering::Relaxed);
        Ok(format!("{:064x}", fs::read(path)?.len()))
    }
}

#[test]
fn test_unchanged_file_is_reused_across_runs() {
    let dir = temp_dir("cache_reuse");
    let file = dir.join("a.txt");
    let cache_file = dir.join("cache.tsv");
    fs::write(&file, "hello").unwrap();
    let calls = AtomicUsize::new(0);

    let first = HashCache::load(&cache_file);
    let h1 = first
        .get_or_compute(&file, HashKind::Full, counting_hash(&calls))
        .unwrap();
    first.save(&cache_file).unwrap();

    let second = HashCache::load(&cache_file);
    let h2 = second
        .get_or_compute(&file, HashKind::Full, counting_hash(&calls))
        .unwrap();

    assert_eq!(h1, h2);
    assert_eq!(calls.into_inner(), 1, "second run must not hash again");
    assert_eq!(second.hits(), 1);
}

#[test]
fn test_changed_content_with_restored_mtime_is_rehashed() {
    // Simulates `cp -p` / `rsync -t`: new content, same size, old mtime.
    let dir = temp_dir("cache_restored_mtime");
    let file = dir.join("a.txt");
    fs::write(&file, "AAAA").unwrap();
    let mtime = fs::metadata(&file).unwrap().modified().unwrap();

    let cache = HashCache::load(&dir.join("cache.tsv"));
    let real_hash = |p: &Path| fs::read_to_string(p);
    let before = cache
        .get_or_compute(&file, HashKind::Full, real_hash)
        .unwrap();

    std::thread::sleep(Duration::from_millis(10));
    fs::write(&file, "BBBB").unwrap();
    set_modified(&file, mtime);
    assert_eq!(
        fs::metadata(&file).unwrap().modified().unwrap(),
        mtime,
        "mtime restored"
    );

    let after = cache
        .get_or_compute(&file, HashKind::Full, real_hash)
        .unwrap();

    assert_eq!(before, "AAAA");
    assert_eq!(
        after, "BBBB",
        "ctime changed, so the old hash must not be reused"
    );
    assert_eq!(cache.hits(), 0);
}

#[test]
fn test_corrupt_or_foreign_cache_is_ignored() {
    let dir = temp_dir("cache_corrupt");
    let cache_file = dir.join("cache.tsv");
    let file = dir.join("a.txt");
    fs::write(&file, "data").unwrap();

    // A cache that really matches the file, so a damaged one that were still
    // trusted would show up as a reused hash
    let cache = HashCache::load(&cache_file);
    let calls = AtomicUsize::new(0);
    cache
        .get_or_compute(&file, HashKind::Full, counting_hash(&calls))
        .unwrap();
    cache.save(&cache_file).unwrap();
    let valid = fs::read_to_string(&cache_file).unwrap();
    let (header, line) = valid.trim_end().split_once('\n').unwrap();
    let with = |field: usize, value: &str| {
        let mut fields: Vec<&str> = line.split('\t').collect();
        fields[field] = value;
        format!("{}\n{}\n", header, fields.join("\t"))
    };
    let reused = |content: &str| {
        fs::write(&cache_file, content).unwrap();
        let calls = AtomicUsize::new(0);
        HashCache::load(&cache_file)
            .get_or_compute(&file, HashKind::Full, counting_hash(&calls))
            .unwrap();
        calls.into_inner() == 0
    };

    assert!(reused(&valid), "the intact cache is reused: {:?}", valid);
    for content in [
        "garbage".to_string(),
        valid.replacen("cache v1", "cache v0", 1),
        with(2, "not-a-number"),
        with(9, "NOT-A-SHA256"),
        with(9, "abc"),           // hex, but too short
        with(9, &"g".repeat(64)), // the length, but not hex
        with(9, &"A".repeat(64)), // we only ever write lowercase
        format!(
            "{}\n{}\n",
            header,
            line.split('\t').take(3).collect::<Vec<_>>().join("\t")
        ),
    ] {
        assert!(
            !reused(&content),
            "bad cache must be treated as empty: {:?}",
            content
        );
    }
}

#[test]
fn test_disabled_cache_never_stores_or_saves() {
    let dir = temp_dir("cache_disabled");
    let file = dir.join("a.txt");
    let cache_file = dir.join("cache.tsv");
    fs::write(&file, "x").unwrap();
    let calls = AtomicUsize::new(0);

    let cache = HashCache::disabled();
    cache
        .get_or_compute(&file, HashKind::Full, counting_hash(&calls))
        .unwrap();
    cache
        .get_or_compute(&file, HashKind::Full, counting_hash(&calls))
        .unwrap();
    cache.save(&cache_file).unwrap();
    let saved = cache_file.exists();

    assert_eq!(calls.into_inner(), 2);
    assert!(!saved);
}

#[test]
fn test_entries_unused_for_90_days_are_dropped_on_save() {
    let dir = temp_dir("cache_idle");
    let cache_file = dir.join("cache.tsv");
    let file = dir.join("a.txt");
    fs::write(&file, "data").unwrap();
    let cache = HashCache::load(&cache_file);
    let calls = AtomicUsize::new(0);
    cache
        .get_or_compute(&file, HashKind::Full, counting_hash(&calls))
        .unwrap();
    cache.save(&cache_file).unwrap();
    let valid = fs::read_to_string(&cache_file).unwrap();
    let (header, line) = valid.trim_end().split_once('\n').unwrap();

    // Today counted here, not with the code's own `today()`
    let today = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
        / 86_400;
    // Saves a cache whose only entry was last used `idle` days ago, and
    // tells whether the entry is still in it afterwards
    let kept_after = |idle: u64| {
        let mut fields: Vec<String> = line.split('\t').map(String::from).collect();
        fields[7] = (today - idle).to_string();
        fs::write(&cache_file, format!("{}\n{}\n", header, fields.join("\t"))).unwrap();
        HashCache::load(&cache_file).save(&cache_file).unwrap();
        fs::read_to_string(&cache_file).unwrap().lines().count() == 2
    };

    assert!(kept_after(0), "used today");
    assert!(kept_after(90), "90 days is the limit, still kept");
    assert!(!kept_after(91), "past the limit it goes");
}
