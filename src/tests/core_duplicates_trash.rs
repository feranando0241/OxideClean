//! Unit tests for `src/core/trash.rs`, loaded there as its `tests` module.

use super::*;
use crate::core::duplicates::find_exact_duplicates;
use crate::core::duplicates::hash_cache::HashKind;
use crate::core::duplicates::hashing::{full_hash, prefix_hash};
use crate::core::scanner::scan_directory;
use crate::core::test_support::{
    ProgressSeen, detect, fake_trash, no_progress, set_modified, temp_dir,
};
use std::fs;

#[test]
fn test_trash_moves_verified_copies_and_keeps_originals() {
    let dir = temp_dir("trash_success");
    fs::create_dir_all(dir.join("photos")).unwrap();
    fs::write(dir.join("a_keep.txt"), "group one").unwrap();
    fs::write(dir.join("b_copy.txt"), "group one").unwrap();
    fs::write(dir.join("photos/c_copy.txt"), "group one").unwrap();
    fs::write(dir.join("d_keep.bin"), vec![9u8; 5000]).unwrap();
    fs::write(dir.join("e_copy.bin"), vec![9u8; 5000]).unwrap();

    let groups = detect(&dir);
    let seen = ProgressSeen::default();
    let report = remove_duplicates(
        &groups,
        &|done, total| seen.report(done, total),
        &fake_trash(&dir),
    );

    let originals_kept = groups.iter().all(|g| g.original().path.exists());
    let copies_gone = groups
        .iter()
        .flat_map(|g| g.paths_to_remove())
        .all(|d| !d.path.exists());
    let in_fake_trash = fs::read_dir(dir.join(".fake_trash")).unwrap().count();

    assert_eq!(groups.len(), 2);
    assert_eq!(report.moved, 3);
    assert_eq!(report.freed_bytes, 2 * 9 + 5000);
    assert!(report.failed.is_empty());
    assert!(originals_kept && copies_gone);
    assert_eq!(in_fake_trash, 3);
    assert_eq!(seen.ended_at(), (5, 5), "every involved file is verified");
}

#[test]
fn test_trash_reports_removal_failures_and_continues() {
    let dir = temp_dir("trash_failure");
    for name in ["a.txt", "b.txt", "c.txt"] {
        fs::write(dir.join(name), "same").unwrap();
    }
    let groups = detect(&dir);

    // The first removal fails (e.g. permission denied); the second must still happen
    let attempts = AtomicUsize::new(0);
    let flaky = |path: &Path| {
        if attempts.fetch_add(1, Ordering::Relaxed) == 0 {
            Err("permission denied".to_string())
        } else {
            fake_trash(&dir)(path)
        }
    };
    let report = remove_duplicates(&groups, &no_progress, &flaky);

    assert_eq!(report.moved, 1);
    assert_eq!(report.failed.len(), 1);
    assert_eq!(
        report.failed[0].1,
        SkipReason::CouldNotMove("permission denied".to_string())
    );
}

#[test]
fn test_trash_skips_group_when_kept_copy_changed() {
    let dir = temp_dir("changed_original");
    fs::write(dir.join("a.txt"), "same content").unwrap();
    fs::write(dir.join("b.txt"), "same content").unwrap();

    let groups = detect(&dir);
    assert_eq!(groups.len(), 1);
    // The kept copy is edited after the scan: its duplicate must survive
    fs::write(&groups[0].original().path, "edited after scan").unwrap();

    let report = remove_duplicates(&groups, &no_progress, &fake_trash(&dir));
    let duplicate_still_there = groups[0].paths_to_remove()[0].path.exists();

    assert_eq!(report.moved, 0);
    assert_eq!(report.failed.len(), 1);
    assert!(duplicate_still_there);
}

/// Regression for a bug found by `prop_removal_never_loses_content` (seed 16):
/// a copy with two paths (hardlinks) lost only one of them, so its data
/// stayed on disk while the report claimed the space was freed.
#[cfg(unix)]
#[test]
fn test_hardlinked_copy_is_removed_with_all_its_paths() {
    use std::time::{Duration, SystemTime};

    let dir = temp_dir("hardlinked_copy");
    let keep = dir.join("a_keep.txt");
    fs::write(&keep, "same bytes").unwrap();
    let old = SystemTime::now() - Duration::from_secs(3600);
    set_modified(&keep, old);
    fs::write(dir.join("b_copy.txt"), "same bytes").unwrap();
    fs::hard_link(dir.join("b_copy.txt"), dir.join("c_link_to_copy.txt")).unwrap();

    let groups = detect(&dir);
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].original().path, keep);
    assert_eq!(groups[0].extra_copies(), 1, "one extra file...");
    assert_eq!(
        groups[0].paths_to_remove().len(),
        2,
        "...reachable by two paths"
    );

    let report = remove_duplicates(&groups, &no_progress, &fake_trash(&dir));
    let copy_paths_gone =
        !dir.join("b_copy.txt").exists() && !dir.join("c_link_to_copy.txt").exists();

    assert!(copy_paths_gone, "every path to the copy must be removed");
    assert_eq!(report.moved, 2);
    assert_eq!(report.freed_bytes, 10, "the copy's size, counted once");
}

#[cfg(unix)]
#[test]
fn test_poisoned_cache_cannot_cause_a_deletion() {
    let dir = temp_dir("poisoned_cache");
    let original = dir.join("a_original.txt");
    let different = dir.join("b_different.txt");
    fs::write(&original, "real content").unwrap();
    fs::write(&different, "other conten").unwrap(); // same size, different bytes

    // A corrupted or tampered cache claims both files have the same hashes
    let cache = HashCache::load(&dir.join("no-such-cache.tsv"));
    let real_prefix = prefix_hash(&original).unwrap();
    let real_full = full_hash(&original).unwrap();
    for path in [&original, &different] {
        cache.insert_for_test(path, HashKind::Prefix, &real_prefix);
        cache.insert_for_test(path, HashKind::Full, &real_full);
    }

    // Detection trusts the cache, so it reports a false duplicate...
    let files = scan_directory(&dir, &no_progress).unwrap();
    let groups = find_exact_duplicates(&files, &cache, &no_progress);
    assert_eq!(groups.len(), 1, "the poisoned cache fooled detection");

    // ...but deletion re-reads the disk and refuses to move the different file
    let report = remove_duplicates(&groups, &no_progress, &fake_trash(&dir));
    let both_still_there = original.exists() && different.exists();

    assert_eq!(report.moved, 0);
    assert_eq!(report.failed.len(), 1);
    assert!(
        both_still_there,
        "a wrong cache must never cause a deletion"
    );
}

/// Two folders with the same photo; `new/` is the copy that would go.
/// Returns the group and the paths of the kept file and the copy.
#[cfg(unix)]
fn old_and_new(dir: &Path) -> (Vec<DuplicateGroup>, PathBuf, PathBuf) {
    use std::time::{Duration, SystemTime};
    let (kept, copy) = (dir.join("old/photo.png"), dir.join("new/photo.png"));
    for path in [&kept, &copy] {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "the only photo").unwrap();
    }
    set_modified(&kept, SystemTime::now() - Duration::from_secs(3600));
    let groups = detect(dir);
    assert_eq!(groups[0].original().path, kept);
    (groups, kept, copy)
}

#[cfg(unix)]
#[test]
fn test_kept_file_replaced_by_a_link_to_its_copy_protects_the_copy() {
    let dir = temp_dir("swap_kept_file");
    let (groups, kept, copy) = old_and_new(&dir);
    // Reads the same through the link, but `copy` is now the only photo
    fs::remove_file(&kept).unwrap();
    std::os::unix::fs::symlink(&copy, &kept).unwrap();

    let report = remove_duplicates(&groups, &no_progress, &fake_trash(&dir));

    assert!(copy.exists(), "the last copy was moved");
    assert_eq!(report.failed[0].1, SkipReason::KeptCopyChanged(kept));
}

#[cfg(unix)]
#[test]
fn test_kept_folder_replaced_by_a_link_to_the_copy_protects_the_copy() {
    let dir = temp_dir("swap_kept_folder");
    let (groups, kept, copy) = old_and_new(&dir);
    fs::remove_dir_all(dir.join("old")).unwrap();
    std::os::unix::fs::symlink(dir.join("new"), dir.join("old")).unwrap();

    let report = remove_duplicates(&groups, &no_progress, &fake_trash(&dir));

    assert!(copy.exists(), "the last copy was moved");
    assert_eq!(report.failed[0].1, SkipReason::KeptCopyChanged(kept));
}

#[cfg(unix)]
#[test]
fn test_copy_folder_replaced_by_a_link_does_not_reach_outside() {
    let (dir, outside) = (temp_dir("swap_copy"), temp_dir("swap_copy_outside"));
    let (groups, _, _) = old_and_new(&dir);
    fs::write(outside.join("photo.png"), "the only photo").unwrap();
    fs::remove_dir_all(dir.join("new")).unwrap();
    std::os::unix::fs::symlink(&*outside, dir.join("new")).unwrap();

    let report = remove_duplicates(&groups, &no_progress, &fake_trash(&dir));

    assert!(outside.join("photo.png").exists(), "it reached outside");
    assert_eq!(report.failed[0].1, SkipReason::ChangedSinceScan);
}

/// Reading big files takes a while: the kept one can change after it was
/// read and before its copy is moved.
#[cfg(unix)]
#[test]
fn test_kept_file_lost_after_being_read_protects_the_copy() {
    let dir = temp_dir("swap_late");
    let (groups, kept, copy) = old_and_new(&dir);
    // The last progress report comes once every file was read
    let lose_kept = |done: usize, total: usize| {
        if done == total {
            fs::remove_file(&kept).unwrap();
        }
    };

    let report = remove_duplicates(&groups, &lose_kept, &fake_trash(&dir));

    assert!(copy.exists(), "the last copy was moved");
    assert_eq!(
        report.failed[0].1,
        SkipReason::KeptCopyChanged(kept.clone())
    );
}
