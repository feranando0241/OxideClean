//! Unit tests for `src/core/files.rs`, loaded there as its `tests` module.

use super::*;

fn file(path: &str, size_bytes: u64) -> FileInfo {
    FileInfo::from_path(PathBuf::from(path), size_bytes)
}

/// Two reports whose names differ only in case, and a photo.
fn sample() -> Vec<FileInfo> {
    vec![
        file("a/report.PDF", 10),
        file("b/report.pdf", 30),
        file("b/photo.jpg", 20),
    ]
}

#[test]
fn test_top_largest_biggest_first() {
    let top: Vec<u64> = get_top_largest(&sample(), 2)
        .iter()
        .map(|f| f.size_bytes)
        .collect();
    assert_eq!(top, vec![30, 20]);
}

#[test]
fn test_extension_filter_ignores_case() {
    assert_eq!(filter_by_extension(&sample(), ".pdf").len(), 2);
}

#[test]
fn test_documents_by_extension_but_not_office_lock_files() {
    let files = sample();
    assert!(is_document(&files[0]) && !is_document(&files[2]));
    assert!(is_document(&file("/cv/resume.docx", 1)));
    assert!(
        !is_document(&file("/cv/~$resume.docx", 1)),
        "Office lock file"
    );
}

#[test]
fn test_same_name_ignores_case() {
    let same_name = find_same_name_files(&sample());
    assert_eq!(same_name.len(), 1);
    assert_eq!(same_name[0].shared_name, "report.pdf");
}

#[test]
fn test_group_by_folder() {
    let folders = group_by_folder(&sample());
    assert_eq!(folders[&PathBuf::from("b")].len(), 2);
}

#[test]
fn test_usage_by_folder_and_type() {
    let root = Path::new("/scan");
    let files = vec![
        file("/scan/notes.txt", 5),
        file("/scan/photos/2024/a.jpg", 100),
        file("/scan/photos/b.jpg", 50),
        file("/scan/docs/c.txt", 20),
        file("/scan/README", 1),
    ];

    let by_folder = usage_by_top_folder(root, &files);
    assert_eq!(
        by_folder,
        vec![
            (
                Some("photos".to_string()),
                Usage {
                    bytes: 150,
                    files: 2
                }
            ),
            (
                Some("docs".to_string()),
                Usage {
                    bytes: 20,
                    files: 1
                }
            ),
            (None, Usage { bytes: 6, files: 2 }),
        ]
    );

    let by_type = usage_by_extension(&files);
    assert_eq!(
        by_type,
        vec![
            (
                Some("jpg".to_string()),
                Usage {
                    bytes: 150,
                    files: 2
                }
            ),
            (
                Some("txt".to_string()),
                Usage {
                    bytes: 25,
                    files: 2
                }
            ),
            (None, Usage { bytes: 1, files: 1 }),
        ]
    );
}

#[test]
fn test_same_name_groups_with_equal_counts_come_in_name_order() {
    let files = vec![
        file("x/c.txt", 1),
        file("y/c.txt", 1),
        file("x/a.txt", 1),
        file("y/a.txt", 1),
        file("x/b.txt", 1),
        file("y/b.txt", 1),
        file("x/z.txt", 1),
        file("y/z.txt", 1),
        file("w/z.txt", 1),
    ];
    // A HashMap orders differently on each call, so once is not enough
    for _ in 0..20 {
        let names: Vec<String> = find_same_name_files(&files)
            .into_iter()
            .map(|g| g.shared_name)
            .collect();
        assert_eq!(names, vec!["z.txt", "a.txt", "b.txt", "c.txt"]);
    }
}

#[test]
fn newest_is_the_one_modified_last_and_only_if_it_is_alone() {
    use std::time::{Duration, SystemTime};
    let at = |name: &str, days_ago: Option<u64>| {
        let mut f = file(name, 1);
        f.modified =
            days_ago.map(|d| SystemTime::UNIX_EPOCH + Duration::from_secs((1000 - d) * 86_400));
        f
    };
    let (old, new, also_new, undated) = (
        at("old.pdf", Some(30)),
        at("new.pdf", Some(2)),
        at("copy.pdf", Some(2)),
        at("undated.pdf", None),
    );

    assert_eq!(newest(&[&old, &new]).map(|f| f.name()), Some("new.pdf"));
    assert_eq!(newest(&[&new, &old]).map(|f| f.name()), Some("new.pdf"));
    assert!(
        newest(&[&old, &new, &also_new]).is_none(),
        "tie at the latest date"
    );
    assert!(newest(&[&old, &undated]).is_none(), "a file without a date");
    assert!(newest(&[]).is_none());
}

#[test]
fn test_total_size_adds_every_file() {
    assert_eq!(total_size(&sample()), 60);
    assert_eq!(total_size(&[]), 0);
}
