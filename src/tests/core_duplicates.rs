//! Unit tests for `src/core/duplicates.rs`, loaded there as its `tests` module.

use super::*;
use crate::core::scanner::scan_directory;
use crate::core::test_support::{ProgressSeen, detect, set_modified, temp_dir};

#[test]
fn test_duplicates_keep_oldest() {
    use std::time::{Duration, SystemTime};

    let dir = temp_dir("keep_oldest");
    let newer = dir.join("a_newer.txt");
    let older = dir.join("b_older.txt");
    fs::write(&newer, "same content").unwrap();
    fs::write(&older, "same content").unwrap();
    let old_time = SystemTime::now() - Duration::from_secs(3600);
    set_modified(&older, old_time);

    let groups = detect(&dir);

    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].original().path, older);
    assert_eq!(groups[0].paths_to_remove()[0].path, newer);
}

#[test]
fn test_keep_inside_keeps_every_copy_in_that_folder() {
    use std::time::{Duration, SystemTime};

    let dir = temp_dir("keep_inside");
    for folder in ["Downloads", "Photos/sub", "Other"] {
        fs::create_dir_all(dir.join(folder)).unwrap();
    }
    // The oldest copy is in Downloads, so it's kept by default
    let in_downloads = dir.join("Downloads/img.jpg");
    fs::write(&in_downloads, "same image").unwrap();
    let old = SystemTime::now() - Duration::from_secs(3600);
    set_modified(&in_downloads, old);
    fs::write(dir.join("Photos/img.jpg"), "same image").unwrap();
    fs::write(dir.join("Photos/sub/img.jpg"), "same image").unwrap();

    let mut groups = detect(&dir);
    let default_kept = groups[0].original().path.clone();
    let default_extras = groups[0].extra_copies();
    let found_in_photos = groups[0].keep_inside(&dir.join("Photos"));
    let to_remove: Vec<_> = groups[0]
        .paths_to_remove()
        .iter()
        .map(|f| f.path.clone())
        .collect();
    let found_in_other = groups[0].keep_inside(&dir.join("Other"));
    let to_remove_after_other = groups[0].paths_to_remove().len();

    assert_eq!(default_kept, in_downloads);
    assert_eq!(default_extras, 2);
    assert!(found_in_photos);
    assert_eq!(
        to_remove,
        vec![in_downloads],
        "both copies in Photos stay; only the one outside is extra"
    );
    assert_eq!(groups[0].extra_copies(), 1);
    assert!(!found_in_other, "no copy in Other: nothing changes");
    assert_eq!(to_remove_after_other, 1);
}

#[test]
fn test_progress_ends_at_total() {
    let dir = temp_dir("progress");
    // Two identical files, one same-size different file, one unique size
    fs::write(dir.join("a.txt"), "same").unwrap();
    fs::write(dir.join("b.txt"), "same").unwrap();
    fs::write(dir.join("c.txt"), "diff").unwrap();
    fs::write(dir.join("d.txt"), "other size").unwrap();

    let files = scan_directory(&dir, &|_, _| {}).unwrap();
    let seen = ProgressSeen::default();
    find_exact_duplicates(&files, &HashCache::disabled(), &|done, total| {
        seen.report(done, total)
    });

    // Only the three 4-byte files need checking; all of them get checked
    assert_eq!(seen.ended_at(), (3, 3));
}

#[cfg(unix)]
#[test]
fn test_hardlinks_are_not_duplicates() {
    let dir = temp_dir("hardlinks");
    fs::write(dir.join("a.txt"), "same content").unwrap();
    fs::hard_link(dir.join("a.txt"), dir.join("b.txt")).unwrap();

    let groups = detect(&dir);

    assert!(
        groups.is_empty(),
        "hardlinks to one file must not be reported as duplicates"
    );
}

#[test]
fn test_same_prefix_different_content_not_duplicates() {
    let dir = temp_dir("same_prefix");
    // Identical first 4 KB, different bytes after that: the prefix filter
    // lets them through, the full hash must reject them.
    let prefix = "x".repeat(5000);
    fs::write(dir.join("a.bin"), format!("{}AAAA", prefix)).unwrap();
    fs::write(dir.join("b.bin"), format!("{}BBBB", prefix)).unwrap();

    let groups = detect(&dir);

    assert!(groups.is_empty());
}

#[test]
fn test_totals_add_up_every_group() {
    let dir = temp_dir("totals");
    // Three copies of 7 bytes (2 extra) and two of 100 bytes (1 extra)
    for name in ["a1", "a2", "a3"] {
        fs::write(dir.join(name), "group a").unwrap();
    }
    for name in ["b1", "b2"] {
        fs::write(dir.join(name), vec![1u8; 100]).unwrap();
    }
    let groups = detect(&dir);
    assert_eq!(groups.len(), 2);
    assert_eq!(extra_copies_in(&groups), 3);
    assert_eq!(wasted_bytes_in(&groups), 2 * 7 + 100);
}
