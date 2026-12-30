//! Hostile folders: whoever prepares one can put a symlink where organizing
//! expects its own subfolder or its log, and give files any name. Nothing
//! outside the folder may change, and every move must be undoable. Loaded in
//! `src/core/organize/mod.rs` as `hostile_tests`.
#![cfg(unix)]

use super::tests::{fake, organize, plan, skip_of};
use super::*;
use crate::core::test_support::{later, no_progress, temp_dir, write};
use std::os::unix::fs::symlink;

#[test]
fn test_organizing_never_moves_files_out_through_a_linked_folder() {
    let (dir, outside) = (temp_dir("org_link_to"), temp_dir("org_link_to_outside"));
    write(&dir, "photo.png", 10);
    symlink(&*outside, dir.join("Images")).unwrap();

    let plan = plan(&dir, OrganizeBy::Type);
    apply_plan(&plan, later(), &no_progress);

    assert!(!outside.join("photo.png").exists(), "it left the folder");
    assert!(dir.join("photo.png").exists());
    // Said in the plan already, before the user confirms anything
    let skip = skip_of(&plan.skipped, &dir.join("photo.png"));
    assert_eq!(skip, Some(MoveSkip::FolderIsLink));
}

#[test]
fn test_folder_replaced_by_a_link_after_planning_is_not_followed() {
    let (dir, outside) = (temp_dir("org_link_late"), temp_dir("org_link_late_outside"));
    write(&dir, "photo.png", 10);
    let plan = plan(&dir, OrganizeBy::Type);
    assert_eq!(plan.moves.len(), 1);
    // While the user reads the plan
    symlink(&*outside, dir.join("Images")).unwrap();

    let report = apply_plan(&plan, later(), &no_progress);

    assert!(!outside.join("photo.png").exists(), "it left the folder");
    assert!(dir.join("photo.png").exists());
    let skip = skip_of(&report.skipped, &dir.join("photo.png"));
    assert_eq!(skip, Some(MoveSkip::FolderIsLink));
}

#[test]
fn test_undo_never_takes_files_from_outside_through_a_linked_folder() {
    let (dir, outside) = (temp_dir("undo_link"), temp_dir("undo_link_outside"));
    write(&outside, "private.txt", 10);
    symlink(&*outside, dir.join("Documents")).unwrap();
    // Exactly the shape organizing writes, but this move never happened
    let forged = "private.txt\tDocuments/private.txt\n";
    // Beside a real move, which must still be undone
    write(&dir, "Images/photo.png", 10);
    let log = format!("photo.png\tImages/photo.png\n{forged}");
    fs::write(dir.join(LOG_NAME), log).unwrap();

    let report = undo_organize(&dir, &no_progress).unwrap();

    assert!(outside.join("private.txt").exists(), "it was taken");
    assert!(!dir.join("private.txt").exists());
    let skip = skip_of(&report.skipped, &dir.join("Documents/private.txt"));
    assert_eq!(skip, Some(MoveSkip::FolderIsLink));
    assert!(dir.join("photo.png").exists());
    assert_eq!(fs::read_to_string(dir.join(LOG_NAME)).unwrap(), forged);
}

#[test]
fn test_log_is_never_written_through_a_link() {
    let (dir, outside) = (temp_dir("log_link"), temp_dir("log_link_outside"));
    // Stands for ~/.zshrc: a file name can hold a command, and the log holds names
    let victim = outside.join("shell_config");
    fs::write(&victim, "export A=1\n").unwrap();
    symlink(&victim, dir.join(LOG_NAME)).unwrap();
    let name = "a;echo hacked;.png";

    let saved = append_log(&dir, &[(dir.join(name), dir.join("Images").join(name))]);

    assert!(saved.is_err());
    assert_eq!(fs::read_to_string(&victim).unwrap(), "export A=1\n");
}

#[test]
fn test_log_never_creates_a_file_through_a_broken_link() {
    let (dir, outside) = (temp_dir("log_broken"), temp_dir("log_broken_outside"));
    let victim = outside.join("does_not_exist_yet");
    symlink(&victim, dir.join(LOG_NAME)).unwrap();

    let saved = append_log(&dir, &[(dir.join("a.png"), dir.join("Images/a.png"))]);

    assert!(saved.is_err());
    assert!(!victim.exists(), "a file was created outside the folder");
}

#[test]
fn test_undo_never_rewrites_a_file_behind_a_linked_log() {
    let (dir, outside) = (temp_dir("undo_log_link"), temp_dir("undo_log_link_outside"));
    let victim = outside.join("notes.txt");
    let text = "first paragraph\n\nsecond, with no final newline";
    fs::write(&victim, text).unwrap();
    symlink(&victim, dir.join(LOG_NAME)).unwrap();

    assert!(logged_moves(&dir).is_err());
    assert!(undo_organize(&dir, &no_progress).is_err());

    assert_eq!(fs::read_to_string(&victim).unwrap(), text);
}

/// The log is text, a move per line with a tab in between: a name that breaks
/// that would move and never come back, or pass for another move.
#[test]
fn test_names_the_log_cannot_hold_are_left_alone() {
    use std::os::unix::ffi::OsStrExt;
    let root = PathBuf::from("/nonexistent_oxide_root");
    // "Icon\r" is what macOS itself calls a folder's custom icon
    for name in [&b"a\tb.txt"[..], b"a\nb.txt", b"Icon\r", b"caf\xe9.txt"] {
        let path = root.join(std::ffi::OsStr::from_bytes(name));
        let plan = plan_organize(&root, &[fake(path.clone(), 1)], OrganizeBy::Type, later());
        assert!(plan.moves.is_empty(), "{path:?}");
        assert_eq!(
            skip_of(&plan.skipped, &path),
            Some(MoveSkip::NameNotLoggable)
        );
    }
}

/// Whatever organizing moves, undoing brings back.
#[test]
fn test_every_strange_name_ends_up_where_it_was() {
    let dir = temp_dir("undo_strange");
    let names = [
        "a\tb.txt",
        "a\nb.txt",
        "Icon\r",
        " x .txt",
        "ñ\u{202e}.txt",
        "\\t.txt",
    ];
    for name in names {
        fs::write(dir.join(name), name).unwrap();
    }
    assert!(organize(&dir).moved.len() >= 3);
    undo_organize(&dir, &no_progress).unwrap();
    for name in names {
        assert_eq!(
            fs::read_to_string(dir.join(name)).unwrap(),
            name,
            "{name:?}"
        );
    }
}
