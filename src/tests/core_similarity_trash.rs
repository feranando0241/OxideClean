//! Unit tests for `src/core/similarity/trash.rs`, loaded there as its
//! `tests` module. Moves go to a fake Trash inside the test folder.

use super::*;
use crate::core::test_support::{doc, fake_trash, file_info, no_progress, set_modified, temp_dir};
use std::fs;
use std::time::{Duration, SystemTime};

const CV: &str = "ingeniero software rust sistemas embebidos sensores arduino";

#[test]
fn every_group_keeps_a_file_that_was_not_chosen() {
    let dir = temp_dir("same_text_plan");
    let (a, b, c) = (
        doc(&dir, "a.txt", CV),
        doc(&dir, "b.md", CV),
        doc(&dir, "c.txt", CV),
    );
    let (x, y) = (doc(&dir, "x.txt", "otro"), doc(&dir, "y.txt", "otro"));
    let groups = vec![
        vec![a.clone(), b.clone(), c.clone()],
        vec![x.clone(), y.clone()],
    ];

    let moves = plan_same_text_moves(&groups, &[a.clone(), c.clone()]).unwrap();
    let planned: Vec<(&str, &str)> = moves
        .iter()
        .map(|m| (m.file.name(), m.kept.name()))
        .collect();
    assert_eq!(planned, [("a.txt", "b.md"), ("c.txt", "b.md")]);

    assert_eq!(
        plan_same_text_moves(&groups, &[a.clone(), x.clone(), y.clone()]).unwrap_err(),
        1
    );
    assert_eq!(plan_same_text_moves(&groups, &[a, b, c]).unwrap_err(), 0);
    assert!(plan_same_text_moves(&groups, &[]).unwrap().is_empty());
}

#[test]
fn moves_a_copy_whose_text_is_still_in_the_kept_file() {
    let dir = temp_dir("same_text_move");
    let kept = doc(&dir, "cv.txt", CV);
    let copy = doc(&dir, "cv-copy.md", &format!("# {CV}"));
    let moves = vec![SameTextMove {
        file: copy.clone(),
        kept: kept.clone(),
    }];

    let report = remove_same_text(&moves, &no_progress, &fake_trash(&dir));

    assert_eq!((report.moved, report.skipped.len()), (1, 0));
    assert!(!copy.path.exists() && kept.path.exists());
}

#[test]
fn nothing_moves_when_either_file_changed_or_the_text_differs() {
    let dir = temp_dir("same_text_skip");
    let trash = fake_trash(&dir);
    let check = |kept: &FileInfo, file: &FileInfo| {
        let moves = vec![SameTextMove {
            file: file.clone(),
            kept: kept.clone(),
        }];
        let report = remove_same_text(&moves, &no_progress, &trash);
        assert_eq!(report.moved, 0);
        assert!(file.path.exists(), "{} must stay", file.name());
        report.skipped[0].1.clone()
    };

    // The kept file was edited after the scan: it may no longer hold the text
    let (kept, file) = (doc(&dir, "k1.txt", CV), doc(&dir, "f1.txt", CV));
    fs::write(&kept.path, format!("{CV} y algo nuevo")).unwrap();
    assert_eq!(
        check(&kept, &file),
        SameTextSkip::KeptChanged(kept.path.clone())
    );

    // The kept file is gone
    let (kept, file) = (doc(&dir, "k2.txt", CV), doc(&dir, "f2.txt", CV));
    fs::remove_file(&kept.path).unwrap();
    assert_eq!(
        check(&kept, &file),
        SameTextSkip::KeptChanged(kept.path.clone())
    );

    // The file to move was edited after the scan
    let (kept, file) = (doc(&dir, "k3.txt", CV), doc(&dir, "f3.txt", CV));
    fs::write(&file.path, format!("{CV} editado")).unwrap();
    assert_eq!(check(&kept, &file), SameTextSkip::ChangedSinceScan);

    // Same size and date as scanned, different text: only reading tells
    let (kept, file) = (doc(&dir, "k4.txt", CV), doc(&dir, "f4.txt", CV));
    let swapped = CV.replace("rust", "java");
    assert_eq!(swapped.len(), CV.len());
    fs::write(&file.path, &swapped).unwrap();
    let date = file
        .modified
        .unwrap_or(SystemTime::UNIX_EPOCH + Duration::from_secs(1));
    set_modified(&file.path, date);
    assert_eq!(check(&kept, &file), SameTextSkip::NoLongerSameText);
}

#[cfg(unix)]
#[test]
fn kept_folder_replaced_by_a_link_to_the_file_protects_the_file() {
    let dir = temp_dir("same_text_swap");
    let when = SystemTime::now() - Duration::from_secs(3600);
    let [kept, file] = ["old", "new"].map(|folder| {
        let folder = dir.join(folder);
        fs::create_dir(&folder).unwrap();
        let path = doc(&folder, "cv.txt", CV).path;
        // Same size and date in both, as `cp -p` leaves them
        set_modified(&path, when);
        file_info(&path)
    });
    fs::remove_dir_all(dir.join("old")).unwrap();
    std::os::unix::fs::symlink(dir.join("new"), dir.join("old")).unwrap();
    let moves = [SameTextMove {
        file: file.clone(),
        kept: kept.clone(),
    }];

    let report = remove_same_text(&moves, &no_progress, &fake_trash(&dir));

    assert!(file.path.exists(), "the last copy was moved");
    assert_eq!(report.skipped[0].1, SameTextSkip::KeptChanged(kept.path));
}
