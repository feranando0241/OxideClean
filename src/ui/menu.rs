//! Interactive mode: the start screen and the action menu after a scan.

use crate::app::{self, AppError, DupesMode, TrashMode};
use crate::cli::RunOptions;
use crate::core::artifacts::DEFAULT_ARTIFACT_DAYS;
use crate::core::files::{DEFAULT_TOP, get_top_largest, is_document};
use crate::core::models::FileInfo;
use crate::core::old_files::{DEFAULT_OLD_DAYS, days};
use crate::core::organize::OrganizeBy;
use crate::core::scanner::list_accessible_subdirectories;
use crate::core::screenshots::DEFAULT_SCREENSHOT_DAYS;
use crate::core::similarity::{DEFAULT_THRESHOLD, VERY_SIMILAR};
use crate::ui::browser::run_directory_browser;
use crate::ui::input::{is_exit_command, is_one_of, read_line_from_user, resolve_user_path};
use crate::ui::picker::select_file_paginated;
use crate::ui::report::{
    print_accessible_directories, print_summary, print_top_largest, print_tree,
};
use crate::ui::style::{bold, dim, error, full_path, header, hint, name_of, prompt};
use std::path::{Path, PathBuf};

// ─────────────────────────────────────────────────────────────
// START SCREEN
// ─────────────────────────────────────────────────────────────

/// The classic interactive mode: pick a folder, then pick actions from a menu.
pub fn run_interactive() {
    println!("\n{}", bold("OxideClean"));
    hint("See what's using space, find identical copies and similar documents.");

    loop {
        println!("\n{}", bold("Which folder do you want to look at?"));
        println!("  • Type its path       e.g. ~/Downloads, or . for the current folder");
        println!("  • Type b              to browse your folders");
        println!("  • Type q              to quit");
        prompt();

        let user_input = read_line_from_user();

        if is_exit_command(&user_input) {
            println!("Bye!");
            break;
        }

        let folder = if is_one_of(&user_input, &["b", "browse", "dirs", "ls"]) {
            run_directory_browser()
        } else {
            typed_folder(&user_input)
        };
        if let Some(folder) = folder {
            process_target_path(&folder, &RunOptions::default());
        }
    }
}

/// The folder at the path the user typed, or `None` after saying what is
/// wrong with it.
fn typed_folder(input: &str) -> Option<PathBuf> {
    let path = resolve_user_path(input);
    if !path.exists() {
        error(&format!("Folder not found: {}", full_path(&path)));
        hint("  Check the spelling, or type b to browse your folders.");
        None
    } else if !path.is_dir() {
        error(&format!(
            "That's a file, not a folder: {}",
            full_path(&path)
        ));
        None
    } else {
        Some(path)
    }
}

/// Scans the folder, shows the summary and opens the action menu. Scans
/// again when the menu reports that files were moved into new places.
pub fn process_target_path(target_path: &Path, options: &RunOptions) {
    loop {
        hint(&format!("\nScanning {} …", full_path(target_path)));

        match app::scan(target_path, options) {
            Ok(files) if files.is_empty() => {
                println!("No files found in {}.", full_path(target_path));
                hint("Hidden folders and system/build folders (like node_modules) are skipped.");
                return;
            }
            Ok(files) => {
                print_summary(target_path, &files);
                if !run_action_menu(target_path, &files, options) {
                    return;
                }
            }
            Err(err) => {
                error(&format!("Could not scan the folder: {}", err));
                return;
            }
        }
    }
}

// ─────────────────────────────────────────────────────────────
// ACTION MENU
// ─────────────────────────────────────────────────────────────

/// Displays and runs the action sub-menu for the currently scanned folder.
/// Returns true when files may have moved and the folder should be scanned
/// again, false to choose another folder.
fn run_action_menu(target_path: &Path, files: &[FileInfo], options: &RunOptions) -> bool {
    // Full menu the first time (or on '?'); a compact reminder afterwards
    let mut show_full_menu = true;
    loop {
        if show_full_menu {
            show_full_menu = false;
            print_full_menu();
        } else {
            print_short_menu();
        }
        prompt();

        match read_line_from_user().as_str() {
            "1" => print_tree(target_path, files),
            "2" => print_top_largest(target_path, &get_top_largest(files, DEFAULT_TOP)),
            "3" => show_one_file_type(target_path, files),
            "4" => list_folders(target_path),
            "5" => show_error(app::handle_duplicates(
                target_path,
                files,
                options,
                None,
                DupesMode::Choose,
            )),
            "6" => app::show_same_name_files(target_path, files),
            "7" => run_similarity_steps(target_path, files),
            "8" => {
                if let Some(n) = ask_days(DEFAULT_OLD_DAYS) {
                    app::show_old_files(target_path, files, n);
                }
            }
            "9" => {
                if let Some((n, all)) = ask_artifact_scope() {
                    show_error(app::handle_artifacts(
                        target_path,
                        files,
                        options,
                        n,
                        all,
                        TrashMode::Choose,
                    ));
                }
            }
            "10" => {
                if run_organize_steps(target_path) {
                    return true;
                }
            }
            "11" => {
                if let Some(n) = ask_days(DEFAULT_SCREENSHOT_DAYS) {
                    show_error(app::handle_screenshots(
                        target_path,
                        files,
                        n,
                        TrashMode::Choose,
                    ));
                }
            }
            "?" | "help" | "menu" => show_full_menu = true,
            "0" | "exit" | "back" | "q" => return false,
            _ => error("That's not an option. Type a number from 0 to 11, or ? to see the menu."),
        }
    }
}

fn print_full_menu() {
    println!("\n{}", bold("What would you like to do?"));
    hint("\n  Look around");
    println!("    1  See every file, folder by folder");
    println!("    2  See the {} biggest files", DEFAULT_TOP);
    println!("    3  See only one type of file (pdf, jpg, mp4…)");
    println!("    4  List the folders inside this one");
    hint("\n  Clean up");
    println!("    5  Find identical copies of files (and free up space)");
    println!("    6  Find files with the same name in different places");
    println!("    8  Find big files nobody has touched in months");
    println!("    9  Find build folders of projects you stopped working on");
    println!("    11 Find old screenshots you only took to paste");
    hint("\n  Organize");
    println!("    10 Sort the files in this folder into folders (or undo it)");
    hint("\n  Compare documents");
    println!("    7  Find documents with similar content");
    println!();
    println!("    0  Choose another folder        ?  Show this menu again");
}

/// The two-line reminder shown once the full menu has been seen.
fn print_short_menu() {
    hint("1 all files · 2 biggest · 3 by type · 4 folders · 5 identical copies");
    hint(
        "6 same name · 7 similar docs · 8 untouched files · 9 build folders · 10 organize · 11 screenshots · ? full menu · 0 another folder",
    );
}

/// Shows why an action failed. The menu goes on either way.
fn show_error(result: Result<(), AppError>) {
    if let Err(err) = result {
        error(&err.to_string());
        println!();
    }
}

// ─────────────────────────────────────────────────────────────
// THE QUESTIONS BEHIND EACH OPTION
// ─────────────────────────────────────────────────────────────

/// Option 3: asks for a file type and lists the files of that type.
fn show_one_file_type(target_path: &Path, files: &[FileInfo]) {
    println!("\nWhich type of file? (e.g. pdf, jpg, mp4)");
    prompt();
    let ext = read_line_from_user();
    if ext.is_empty() {
        hint("No type entered.");
    } else {
        app::show_files_by_extension(target_path, files, &ext);
    }
}

/// Option 4: lists the folders directly inside the scanned one.
fn list_folders(target_path: &Path) {
    match list_accessible_subdirectories(target_path) {
        Ok(subdirs) => print_accessible_directories(target_path, &subdirs),
        Err(_) => error("Could not list the folders."),
    }
}

/// Option 9: asks which projects to look at. Returns the number of days a
/// project must be untouched for, and whether to list every project (`all`).
fn ask_artifact_scope() -> Option<(u64, bool)> {
    println!(
        "\nUntouched for more than how many days? (Enter for {}, or all for every project)",
        DEFAULT_ARTIFACT_DAYS
    );
    prompt();
    let answer = read_line_from_user();
    if answer.eq_ignore_ascii_case("all") {
        Some((DEFAULT_ARTIFACT_DAYS, true))
    } else {
        days_from(&answer, DEFAULT_ARTIFACT_DAYS).map(|n| (n, false))
    }
}

/// Asks how to organize (or to undo) and runs it. Shows the plan and asks
/// before moving anything. True when it ran, so the folder is scanned again.
fn run_organize_steps(target_path: &Path) -> bool {
    println!("\nSort the files directly in this folder by what?");
    println!("  year · size · type · words (project, tarea, cv, pdf…)");
    hint("  Or type undo to put back what was sorted before. Enter to go back.");
    prompt();
    let answer = read_line_from_user().to_lowercase();
    let result = match answer.as_str() {
        "" => return false,
        "undo" => app::handle_undo(target_path, false),
        other => match OrganizeBy::from_name(other) {
            Some(by) => app::handle_organize(target_path, by, true, false),
            None => {
                error("Type year, size, type, words or undo.");
                return false;
            }
        },
    };
    show_error(result);
    true
}

/// Asks for a number of days (Enter takes `default`).
fn ask_days(default: u64) -> Option<u64> {
    println!(
        "\nUntouched for more than how many days? (Enter for {})",
        default
    );
    prompt();
    days_from(&read_line_from_user(), default)
}

/// The number of days in `answer` (empty takes `default`), saying so if it
/// can't be used.
fn days_from(answer: &str, default: u64) -> Option<u64> {
    let n = if answer.is_empty() {
        Some(default)
    } else {
        answer.parse::<u64>().ok().filter(|&n| days(n).is_some())
    };
    if n.is_none() {
        error(&format!(
            "Type a number of days greater than 0, or press Enter for {}.",
            default
        ));
    }
    n
}

/// Guides the user through the similarity comparison: one document against
/// the others (pick it, then how similar the matches must be), or every pair
/// in the folder (only how similar), then shows the results.
fn run_similarity_steps(root: &Path, files: &[FileInfo]) {
    let documents: Vec<&FileInfo> = files.iter().filter(|f| is_document(f)).collect();

    if documents.len() < 2 {
        println!("\nThis folder needs at least 2 documents to compare.");
        hint(
            "Supported: PDF, Word (docx), TXT, MD, JSON, CSV and code files (rs, py, js, c, cpp).\n",
        );
        return;
    }

    header("What do you want to compare?");
    println!("    1  One document with the others");
    println!("    2  Every document with every other, to find pairs");
    println!(
        "       {}",
        dim("e.g. versions of the same CV under other names")
    );
    hint("  Press Enter for 1.");
    prompt();
    if read_line_from_user() == "2" {
        let threshold = ask_threshold("How similar should the pairs be?");
        if let Err(err) = app::show_similar_pairs(root, files, threshold, true) {
            error(&err.to_string());
        }
        return;
    }

    header("Step 1 of 2 · Pick a document");
    hint("It will be compared with every other document in this folder.");

    let Some(selected) = select_file_paginated(root, &documents) else {
        return;
    };
    let threshold = ask_threshold("Step 2 of 2 · How similar should the matches be?");

    hint(&format!(
        "\nComparing '{}' with the other documents …",
        name_of(selected)
    ));

    if let Err(err) = app::show_similar_documents(root, selected, files, threshold) {
        error(&err.to_string());
    }
}

/// How similar the matches must be, as a percentage, under the header
/// `title`. Enter takes the default.
fn ask_threshold(title: &str) -> f64 {
    /// The "anything related" option: looser than the default.
    const LOOSE_THRESHOLD: f64 = 15.0;

    header(title);
    println!(
        "    1  Similar or closer ({:.0}% or more)   {}",
        DEFAULT_THRESHOLD,
        dim("← recommended")
    );
    println!("    2  Only very similar ({:.0}% or more)", VERY_SIMILAR);
    println!("    3  Anything related ({:.0}% or more)", LOOSE_THRESHOLD);
    println!("    4  Let me type a percentage");
    hint("  Press Enter for the recommended option.");
    prompt();

    match read_line_from_user().as_str() {
        "2" => VERY_SIMILAR,
        "3" => LOOSE_THRESHOLD,
        "4" => {
            println!("Minimum percentage (0-100):");
            prompt();
            match read_line_from_user().trim_end_matches('%').parse::<f64>() {
                // "nan" parses as a number, and clamp leaves it as it is
                Ok(value) if !value.is_nan() => value.clamp(0.0, 100.0),
                _ => {
                    hint(&format!("Not a number, using {:.0}%.", DEFAULT_THRESHOLD));
                    DEFAULT_THRESHOLD
                }
            }
        }
        _ => DEFAULT_THRESHOLD,
    }
}
