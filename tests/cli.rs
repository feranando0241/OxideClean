//! End-to-end tests: run the real binary against a small fixture folder and
//! check what the user sees (output and exit codes). They pin down the
//! current behavior so internal refactors can't silently change it.

use std::fs::{self, File, FileTimes};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

/// A test's temp directory, deleted when it goes out of scope: also when an
/// assert fails, so no test leaves folders behind.
struct TempDir(PathBuf);

impl std::ops::Deref for TempDir {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Creates an empty, unique temp directory for a test.
fn temp_dir(name: &str) -> TempDir {
    let dir = std::env::temp_dir().join(format!("oxide_clean_it_{}_{}", name, std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    TempDir(dir)
}

/// Builds a fixture folder:
/// - one pair of identical files in different folders (a real duplicate)
/// - two similar text documents and one unrelated one
/// - files of different sizes for the "biggest files" ranking
fn fixture(name: &str) -> TempDir {
    let dir = temp_dir(name);
    for sub in ["Videos", "Photos/2024", "Photos/backup", "Docs"] {
        fs::create_dir_all(dir.join(sub)).unwrap();
    }
    fs::write(dir.join("Videos/clip.mp4"), vec![7u8; 30_000]).unwrap();
    fs::write(dir.join("Photos/2024/img.jpg"), vec![1u8; 10_000]).unwrap();
    fs::write(dir.join("Photos/backup/img.jpg"), vec![1u8; 10_000]).unwrap();
    fs::write(
        dir.join("Docs/report.txt"),
        "report about applied artificial intelligence in modern medicine",
    )
    .unwrap();
    fs::write(
        dir.join("Docs/draft.txt"),
        "report about applied artificial intelligence in medicine and health",
    )
    .unwrap();
    fs::write(dir.join("notes.md"), "groceries: apples bananas").unwrap();
    dir
}

/// Runs the binary with `args`, feeding `stdin` (not a terminal). The hash
/// cache goes to a temporary folder so tests never touch the user's real cache.
fn run(args: &[&str], stdin: &str) -> Output {
    let cache_home =
        std::env::temp_dir().join(format!("oxide_clean_it_cache_{}", std::process::id()));
    run_with_cache_home(args, stdin, &cache_home)
}

/// Longest a run may take. A hang (say, a menu looping on closed input) then
/// fails its test instead of blocking the whole suite, and CI, forever.
const TIMEOUT: Duration = Duration::from_secs(30);

fn run_with_cache_home(args: &[&str], stdin: &str, cache_home: &Path) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_oxide_clean"))
        .args(args)
        .env("NO_COLOR", "1")
        .env("XDG_CACHE_HOME", cache_home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to start oxide_clean");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(stdin.as_bytes())
        .unwrap();
    // Drained on their own threads, so a full pipe can't stall the child
    let out = drain(child.stdout.take().unwrap());
    let err = drain(child.stderr.take().unwrap());
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if started.elapsed() > TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            panic!("oxide_clean {:?} still running after {:?}", args, TIMEOUT);
        }
        thread::sleep(Duration::from_millis(10));
    };
    Output {
        status,
        stdout: out.join().unwrap(),
        stderr: err.join().unwrap(),
    }
}

fn drain(mut pipe: impl Read + Send + 'static) -> thread::JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        pipe.read_to_end(&mut bytes).unwrap();
        bytes
    })
}

/// Whether both copies of the fixture's duplicate are still in place.
fn duplicates_intact(dir: &Path) -> bool {
    dir.join("Photos/2024/img.jpg").exists() && dir.join("Photos/backup/img.jpg").exists()
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn path_str(path: &Path) -> &str {
    path.to_str().unwrap()
}

#[test]
fn version_is_the_one_in_cargo_toml() {
    let out = run(&["--version"], "");
    assert_eq!(out.status.code(), Some(0));
    let expected = concat!("oxide_clean ", env!("CARGO_PKG_VERSION"), "\n");
    assert_eq!(stdout(&out), expected);
}

#[test]
fn help_exits_ok() {
    let out = run(&["--help"], "");
    assert_eq!(out.status.code(), Some(0));
    let text = stdout(&out);
    assert!(text.contains("USAGE:"));
    // The day counts are optional, and the help must say so
    assert!(text.contains("--old [DAYS]"));
    assert!(text.contains("--artifacts [DAYS]"));
}

#[test]
fn usage_errors_exit_2() {
    let out = run(&[".", "--bogus"], "");
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("unknown option '--bogus'"));

    let out = run(&[".", "--trash"], "");
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn missing_folder_exits_1() {
    let out = run(&["/definitely/not/here", "--dupes"], "");
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("is not a directory"));
}

#[test]
fn largest_lists_biggest_first() {
    let dir = fixture("largest");
    let out = run(&[path_str(&dir), "--largest", "2"], "");

    assert_eq!(out.status.code(), Some(0));
    let text = stdout(&out);
    assert!(text.contains("The 2 biggest files"));
    let clip = text.find("clip.mp4").expect("clip.mp4 listed");
    let img = text.find("img.jpg").expect("img.jpg listed");
    assert!(clip < img, "biggest file must come first");
    assert!(!text.contains("notes.md"), "only 2 files requested");
}

#[test]
fn ext_filter_with_and_without_matches() {
    let dir = fixture("ext");
    let found = run(&[path_str(&dir), "--ext", ".txt"], "");
    let none = run(&[path_str(&dir), "--ext", "png"], "");

    assert_eq!(found.status.code(), Some(0));
    let text = stdout(&found);
    assert!(text.contains(".txt files: 2 found"));
    assert!(text.contains("report.txt") && text.contains("draft.txt"));

    assert_eq!(none.status.code(), Some(0));
    assert!(stdout(&none).contains("No .png files in this folder."));
}

#[test]
fn dupes_lists_groups_without_deleting() {
    let dir = fixture("dupes");
    let out = run(&[path_str(&dir), "--dupes"], "");
    let both_exist = duplicates_intact(&dir);

    assert_eq!(out.status.code(), Some(0));
    let text = stdout(&out);
    assert!(text.contains("Identical files"));
    assert!(text.contains("keep ") && text.contains("extra"));
    assert!(text.contains("1 extra copy in 1 group"));
    assert!(both_exist, "--dupes alone must never delete");
}

#[test]
fn trash_without_terminal_refuses_and_keeps_files() {
    let dir = fixture("trash_refuse");
    let out = run(&[path_str(&dir), "--dupes", "--trash"], "y\n");
    let both_exist = duplicates_intact(&dir);

    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("Nothing was moved"));
    assert!(
        both_exist,
        "without a terminal and without --yes nothing may be trashed"
    );
}

#[test]
fn similar_finds_related_document_and_skips_itself() {
    let dir = fixture("similar");
    let base = dir.join("Docs/report.txt");
    let out = run(&[path_str(&dir), "--similar", path_str(&base)], "");

    assert_eq!(out.status.code(), Some(0));
    let text = stdout(&out);
    assert!(text.contains("Documents similar to 'report.txt'"));
    assert!(text.contains("draft.txt"));
    let results = text.split("loosely related").nth(1).unwrap_or("");
    assert!(
        !results.contains("report.txt"),
        "the base document must not match itself"
    );
    assert!(
        !results.contains("notes.md"),
        "unrelated document must not match"
    );
}

#[cfg(unix)]
#[test]
fn second_dupes_run_reuses_the_hash_cache() {
    let dir = fixture("cache_reuse");
    let cache_home = dir.with_extension("cache");
    let _ = fs::remove_dir_all(&cache_home);

    let first = run_with_cache_home(&[path_str(&dir), "--dupes"], "", &cache_home);
    let cache_written = cache_home.join("oxide_clean/hashes.tsv").exists();
    let second = run_with_cache_home(&[path_str(&dir), "--dupes"], "", &cache_home);
    fs::remove_dir_all(&cache_home).unwrap();

    assert!(cache_written, "first run must save the cache");
    assert!(
        !stdout(&first).contains("Reused"),
        "nothing to reuse on the first run"
    );
    assert!(
        stdout(&second).contains("Reused"),
        "second run must reuse hashes"
    );

    // Same duplicate groups either way
    let groups = |out: &Output| {
        stdout(out)
            .lines()
            .filter(|l| l.contains("keep ") || l.contains("extra "))
            .map(String::from)
            .collect::<Vec<_>>()
    };
    assert_eq!(groups(&first), groups(&second));
}

#[test]
fn no_cache_flag_neither_reads_nor_writes_the_cache() {
    let dir = fixture("no_cache");
    let cache_home = dir.with_extension("cache");
    let _ = fs::remove_dir_all(&cache_home);

    let out = run_with_cache_home(&[path_str(&dir), "--dupes", "--no-cache"], "", &cache_home);
    let cache_written = cache_home.exists();
    let _ = fs::remove_dir_all(&cache_home);

    assert_eq!(out.status.code(), Some(0));
    assert!(stdout(&out).contains("1 extra copy in 1 group"));
    assert!(!cache_written, "--no-cache must not create a cache");
}

#[test]
fn keep_in_keeps_the_copy_inside_that_folder() {
    let dir = fixture("keep_in");
    let default = run(&[path_str(&dir), "--dupes"], "");
    let chosen = run(
        &[path_str(&dir), "--dupes", "--keep-in", "Photos/backup"],
        "",
    );

    // By default the older copy (written first, in 2024/) is kept
    assert!(stdout(&default).contains("keep   ./Photos/2024/img.jpg"));
    assert_eq!(chosen.status.code(), Some(0));
    let text = stdout(&chosen);
    assert!(text.contains("keep   ./Photos/backup/img.jpg"));
    assert!(text.contains("extra  ./Photos/2024/img.jpg"));
    assert!(text.contains("Keeping every copy inside 'Photos/backup' in 1 of 1 group"));
}

#[test]
fn keep_in_typo_stops_before_anything_is_moved() {
    let dir = fixture("keep_in_typo");
    // --trash without --yes: if the --keep-in check didn't stop the run, it
    // would fail later for lack of a terminal, with a different message.
    let missing = run(
        &[path_str(&dir), "--dupes", "--keep-in", "Photoz", "--trash"],
        "",
    );
    let no_copy_there = run(
        &[path_str(&dir), "--dupes", "--keep-in", "Videos", "--trash"],
        "",
    );
    let both_exist = duplicates_intact(&dir);

    assert_eq!(missing.status.code(), Some(1));
    assert!(stderr(&missing).contains("is not a directory"));
    assert_eq!(no_copy_there.status.code(), Some(1));
    assert!(stderr(&no_copy_there).contains("no duplicate group has a copy inside"));
    assert!(!stderr(&no_copy_there).contains("Nothing was moved: there's no terminal"));
    assert!(both_exist);
}

#[test]
fn exclude_leaves_a_folder_out_of_the_scan() {
    let dir = fixture("exclude");
    let excluded = run(
        &[path_str(&dir), "--dupes", "--exclude", "Photos/backup"],
        "",
    );
    let unknown = run(&[path_str(&dir), "--dupes", "--exclude", "Nope"], "");

    assert_eq!(excluded.status.code(), Some(0));
    let text = stdout(&excluded);
    assert!(text.contains("Left out 1 file inside 'Photos/backup'"));
    assert!(text.contains("No identical copies found"));

    // Other spellings of the same folder exclude it too (they used to match nothing)
    let dir = fixture("exclude_spellings");
    #[cfg(unix)]
    std::os::unix::fs::symlink(dir.join("Photos/backup"), dir.join("Backup")).unwrap();
    let dotdot = run(
        &[
            path_str(&dir),
            "--dupes",
            "--exclude",
            "Photos/../Photos/backup",
        ],
        "",
    );
    #[cfg(unix)]
    let symlink = run(&[path_str(&dir), "--dupes", "--exclude", "Backup"], "");
    assert!(stdout(&dotdot).contains("Left out 1 file"));
    assert!(stdout(&dotdot).contains("No identical copies found"));
    #[cfg(unix)]
    assert!(stdout(&symlink).contains("Left out 1 file"));

    // A folder that doesn't exist is reported and ignored, not fatal
    assert_eq!(unknown.status.code(), Some(0));
    assert!(stdout(&unknown).contains("no such folder here, ignored"));
    assert!(stdout(&unknown).contains("1 extra copy in 1 group"));
}

#[test]
fn old_never_lists_files_that_just_arrived() {
    // An unpacked archive: old modification and access dates, but it just
    // arrived (new ctime, which no tool can set back). It must not be listed.
    let dir = fixture("old_arrived");
    let two_years_ago = SystemTime::now() - Duration::from_secs(730 * 86_400);
    let unpacked = dir.join("Videos/clip.mp4");
    File::options()
        .write(true)
        .open(&unpacked)
        .unwrap()
        .set_times(
            FileTimes::new()
                .set_modified(two_years_ago)
                .set_accessed(two_years_ago),
        )
        .unwrap();
    let out = run(&[path_str(&dir), "--old"], "");
    let still_there = unpacked.exists();

    assert_eq!(out.status.code(), Some(0));
    let text = stdout(&out);
    assert!(text.contains("Files untouched for more than 180 days"));
    assert!(
        !text.contains("clip.mp4"),
        "a file that just arrived was listed"
    );
    assert!(text.contains("None found."));
    assert!(
        text.contains("not listed: they arrived on this disk"),
        "files left out must be reported, not dropped silently"
    );
    assert!(still_there, "--old is read-only");
}

#[test]
fn old_rejects_unusable_thresholds() {
    for (days, message) in [
        ("0", "at least 1 day"),
        ("300000000000000", "too many days"),
    ] {
        let out = run(&[".", "--old", days], "");
        assert_eq!(out.status.code(), Some(2), "--old {}", days);
        assert!(stderr(&out).contains(message), "--old {}", days);
    }
}

#[test]
fn interactive_old_files_asks_for_days() {
    let dir = fixture("interactive_old");
    // Enter takes the default; then an invalid answer
    let input = format!("{}\n8\n\n8\nabc\n0\nq\n", path_str(&dir));
    let out = run(&[], &input);

    assert_eq!(out.status.code(), Some(0));
    let text = stdout(&out);
    assert!(text.contains("Find big files nobody has touched in months"));
    assert!(text.contains("Files untouched for more than 180 days"));
    assert!(stderr(&out).contains("Type a number of days greater than 0"));
}

#[test]
fn artifacts_lists_nothing_while_a_project_is_active() {
    // Everything was just created, so the project counts as in use
    let dir = fixture("artifacts_active");
    fs::write(dir.join("Cargo.toml"), "[package]").unwrap();
    fs::create_dir(dir.join("target")).unwrap();
    fs::write(dir.join("target/CACHEDIR.TAG"), "tag").unwrap();
    let out = run(&[path_str(&dir), "--artifacts"], "");
    let still_there = dir.join("target/CACHEDIR.TAG").exists();

    assert_eq!(out.status.code(), Some(0));
    let text = stdout(&out);
    assert!(text.contains("projects untouched for 90+ days"));
    assert!(text.contains("None found."));
    assert!(text.contains("1 build folder left alone"));
    assert!(text.contains("Nothing was moved or changed."));
    assert!(still_there, "--artifacts is read-only");
}

#[test]
fn artifacts_all_lists_active_projects_without_touching_them() {
    let dir = fixture("artifacts_all");
    fs::write(dir.join("Cargo.toml"), "[package]").unwrap();
    fs::create_dir(dir.join("target")).unwrap();
    fs::write(dir.join("target/CACHEDIR.TAG"), "tag").unwrap();
    let out = run(&[path_str(&dir), "--artifacts", "--all"], "");
    let still_there = dir.join("target/CACHEDIR.TAG").exists();

    assert_eq!(out.status.code(), Some(0));
    let text = stdout(&out);
    assert!(text.contains("Build folders in every project"));
    assert!(text.contains("active"));
    assert!(text.contains("cargo build"));
    assert!(text.contains("in active projects"));
    assert!(text.contains("Nothing was moved or changed."));
    assert!(still_there, "--artifacts --all is read-only");
}

#[test]
fn artifacts_yes_never_moves_an_active_project() {
    let dir = fixture("artifacts_yes");
    fs::write(dir.join("package.json"), "{}").unwrap();
    fs::write(dir.join("package-lock.json"), "{}").unwrap();
    fs::create_dir(dir.join("node_modules")).unwrap();
    fs::write(dir.join("node_modules/a.js"), "x").unwrap();

    let yes = run(&[path_str(&dir), "--artifacts", "--trash", "--yes"], "");
    let all_yes = run(
        &[path_str(&dir), "--artifacts", "--all", "--trash", "-y"],
        "",
    );
    // Choosing needs someone to ask
    let no_terminal = run(&[path_str(&dir), "--artifacts", "--all", "--trash"], "");
    let still_there = dir.join("node_modules/a.js").exists();

    assert_eq!(yes.status.code(), Some(0));
    assert!(stdout(&yes).contains("Nothing was moved."));
    assert_eq!(all_yes.status.code(), Some(2));
    assert!(stderr(&all_yes).contains("--yes can't be used with --all"));
    assert_eq!(no_terminal.status.code(), Some(1));
    assert!(stderr(&no_terminal).contains("no terminal to ask"));
    assert!(still_there);
}

/// Runs a program in `dir`, failing the test if it doesn't work, and returns
/// what it printed.
fn run_in(dir: &Path, program: &str, args: &[&str]) -> String {
    let out = Command::new(program)
        .args(args)
        .current_dir(dir)
        .env_remove("CARGO_TARGET_DIR")
        .output()
        .unwrap_or_else(|e| panic!("couldn't run {}: {}", program, e));
    let text =
        String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "{} {:?} failed:\n{}",
        program,
        args,
        text
    );
    text
}

/// The premise of ADR-0005, checked against the real tool: a project listed
/// with "cargo build" builds again and works after losing its build folder.
/// oxide_clean only lists here (read-only); the test deletes `target/`
/// itself, so this guards an assumption about cargo, not our deletion code.
#[test]
fn rust_project_rebuilds_after_losing_what_is_listed() {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    let dir = temp_dir("rebuild");
    fs::create_dir_all(dir.join("src")).unwrap();
    let manifest =
        "[package]\nname = \"hello\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n";
    let source = "fn main() { println!(\"still works\"); }\n";
    fs::write(dir.join("Cargo.toml"), manifest).unwrap();
    fs::write(dir.join("src/main.rs"), source).unwrap();
    run_in(&dir, &cargo, &["build", "--offline", "--quiet"]);

    let listed = stdout(&run(&[path_str(&dir), "--artifacts", "--all"], ""));
    assert!(listed.contains("cargo build"), "not listed:\n{}", listed);

    fs::remove_dir_all(dir.join("target")).unwrap();
    run_in(&dir, &cargo, &["build", "--offline", "--quiet"]);
    let printed = run_in(&dir.join("target/debug"), "./hello", &[]);

    assert!(printed.contains("still works"));
}

/// Same premise for Node ("npm ci"), with a dependency on a local package so
/// no network is needed. Skipped, saying so, where npm isn't installed.
#[test]
fn node_project_reinstalls_after_losing_what_is_listed() {
    let installed = Command::new("npm").arg("--version").output();
    if !installed.is_ok_and(|out| out.status.success()) {
        eprintln!("npm isn't installed: skipping the Node rebuild check");
        return;
    }
    let dir = temp_dir("npm");
    fs::create_dir_all(dir.join("lib")).unwrap();
    fs::write(
        dir.join("lib/package.json"),
        r#"{"name":"lib","version":"1.0.0","main":"index.js"}"#,
    )
    .unwrap();
    fs::write(dir.join("lib/index.js"), "module.exports = 'still works';").unwrap();
    fs::write(
        dir.join("package.json"),
        r#"{"name":"app","version":"1.0.0","dependencies":{"lib":"file:./lib"}}"#,
    )
    .unwrap();
    let flags = ["--offline", "--no-audit", "--no-fund"];
    run_in(&dir, "npm", &[&["install"], &flags[..]].concat());

    let listed = stdout(&run(&[path_str(&dir), "--artifacts", "--all"], ""));
    assert!(listed.contains("npm ci"), "not listed:\n{}", listed);

    fs::remove_dir_all(dir.join("node_modules")).unwrap();
    run_in(&dir, "npm", &[&["ci"], &flags[..]].concat());
    let printed = run_in(&dir, "node", &["-p", "require('lib')"]);

    assert!(printed.contains("still works"));
}

#[test]
fn artifacts_rejects_unusable_thresholds() {
    let out = run(&[".", "--artifacts", "0"], "");
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("--artifacts needs at least 1 day"));
}

#[test]
fn interactive_build_folders_asks_for_days() {
    let dir = fixture("interactive_artifacts");
    let input = format!("{}\n9\n\n9\nabc\n9\nall\n0\nq\n", path_str(&dir));
    let out = run(&[], &input);

    assert_eq!(out.status.code(), Some(0));
    assert!(stdout(&out).contains("projects untouched for 90+ days"));
    assert!(stdout(&out).contains("Build folders in every project"));
    assert!(stderr(&out).contains("press Enter for 90"));
}

#[test]
fn interactive_quit() {
    let out = run(&[], "q\n");
    assert_eq!(out.status.code(), Some(0));
    let text = stdout(&out);
    assert!(text.contains("Which folder do you want to look at?"));
    assert!(text.contains("Bye!"));
}

#[test]
fn interactive_scan_menu_and_back() {
    let dir = fixture("interactive");
    let input = format!("{}\n2\n6\nx\n0\nq\n", path_str(&dir));
    let out = run(&[], &input);

    assert_eq!(out.status.code(), Some(0));
    let text = stdout(&out);
    assert!(text.contains("Scan complete"));
    assert!(text.contains("What would you like to do?"));
    assert!(text.contains("biggest files"));
    assert!(text.contains("Files with the same name"));
    assert!(stderr(&out).contains("That's not an option"));
    assert!(text.contains("Bye!"));
}

#[test]
fn interactive_end_of_input_exits() {
    // Closed stdin in the middle of the menu must exit, not loop forever
    let dir = fixture("eof");
    let out = run(&[path_str(&dir)], "");
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn organize_plans_without_moving_and_protects_fresh_files() {
    let dir = fixture("organize_plan");
    let out = run(&[path_str(&dir), "--organize", "type", "--apply"], "");
    let text = stdout(&out);
    let kept = dir.join("notes.md").exists();
    // notes.md was written moments ago, so it may still be in use
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    assert!(text.contains("Nothing to organize here."), "{}", text);
    assert!(
        text.contains("notes.md: it changed moments ago"),
        "{}",
        text
    );
    assert!(kept);
}

#[test]
fn undo_asks_puts_files_back_and_removes_the_log() {
    let dir = fixture("organize_undo");
    let log = dir.join(".oxide_clean_organize.tsv");
    fs::create_dir(dir.join("Documents")).unwrap();
    fs::rename(dir.join("notes.md"), dir.join("Documents/notes.md")).unwrap();
    fs::write(&log, "notes.md\tDocuments/notes.md\n").unwrap();

    // No terminal to ask on: nothing moves
    let refused = run(&[path_str(&dir), "--undo"], "y\n");
    let still_moved = dir.join("Documents/notes.md").exists();
    let done = run(&[path_str(&dir), "--undo", "--yes"], "");
    let state = (
        dir.join("notes.md").exists(),
        dir.join("Documents").exists(),
        log.exists(),
    );
    let again = run(&[path_str(&dir), "--undo"], "");

    assert_eq!(refused.status.code(), Some(1));
    assert!(still_moved);
    assert!(done.status.success(), "stderr: {}", stderr(&done));
    assert!(
        stdout(&done).contains("Put back 1 file"),
        "{}",
        stdout(&done)
    );
    assert_eq!(state, (true, false, false));
    assert!(stdout(&again).contains("Nothing to undo"));
}

#[cfg(unix)]
#[test]
fn a_linked_organize_log_stops_everything_before_any_move() {
    let dir = fixture("organize_linked_log");
    let outside = temp_dir("organize_linked_log_outside");
    let victim = outside.join("shell_config");
    fs::write(&victim, "export A=1\n").unwrap();
    let log = dir.join(".oxide_clean_organize.tsv");
    std::os::unix::fs::symlink(&victim, log).unwrap();

    for action in [&["--organize", "type", "--apply"][..], &["--undo"]] {
        let out = run(&[&[path_str(&dir)], action, &["--yes"]].concat(), "");
        assert_eq!(out.status.code(), Some(1), "{:?}", action);
        assert!(
            stderr(&out).contains("isn't a regular file"),
            "{:?}",
            action
        );
        // Not even a plan: it stopped before reading the folder
        assert!(!stdout(&out).contains("organize"), "{}", stdout(&out));
    }
    assert_eq!(fs::read_to_string(&victim).unwrap(), "export A=1\n");
}

#[test]
fn screenshots_lists_only_old_ones() {
    let dir = fixture("screenshots");
    let shot = dir.join("Screenshot 2026-01-01 at 1.00.00 PM.png");
    fs::write(&shot, vec![3u8; 5_000]).unwrap();
    let out = run(&[path_str(&dir), "--screenshots"], "");
    // Written moments ago: far from a day old, whatever its name says. A
    // real old capture can't be made here (ctime can't be set back), so the
    // Trash flow is covered by the unit tests in core_screenshots.rs.
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    assert!(stdout(&out).contains("Screenshots older than 1 day"));
    assert!(stdout(&out).contains("None found."));
}

#[test]
fn similar_pairs_lists_each_related_pair_once() {
    let dir = fixture("similar_pairs");
    let out = run(&[path_str(&dir), "--similar-pairs"], "");

    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr(&out));
    let text = stdout(&out);
    assert!(
        text.contains("Similar documents in this folder"),
        "{}",
        text
    );
    assert!(
        text.contains("1 similar pair among 3 documents compared"),
        "{}",
        text
    );
    let results = text.split("loosely related").nth(1).unwrap_or("");
    assert_eq!(results.matches("draft.txt").count(), 1, "{}", text);
    assert_eq!(results.matches("report.txt").count(), 1, "{}", text);
    assert!(
        !results.contains("notes.md"),
        "unrelated document must not pair"
    );
}

#[test]
fn similar_pairs_groups_same_text_and_trash_needs_a_terminal() {
    let dir = fixture("similar_pairs_trash");
    // The report again, saved as Markdown: the same text in another format
    fs::copy(dir.join("Docs/report.txt"), dir.join("report-copy.md")).unwrap();

    let listed = run(&[path_str(&dir), "--similar-pairs"], "");
    let refused = run(&[path_str(&dir), "--similar-pairs", "--trash"], "1\n");
    let both_exist = dir.join("Docs/report.txt").exists() && dir.join("report-copy.md").exists();

    assert_eq!(listed.status.code(), Some(0), "stderr: {}", stderr(&listed));
    let text = stdout(&listed);
    assert!(text.contains("Same text in several files"), "{}", text);
    assert!(text.contains("1 group with the same text"), "{}", text);
    assert!(text.contains("Add --trash"), "{}", text);
    assert_eq!(refused.status.code(), Some(1));
    assert!(
        stderr(&refused).contains("Nothing was moved"),
        "{}",
        stderr(&refused)
    );
    assert!(both_exist, "without a terminal nothing may be trashed");
}

#[test]
fn interactive_similarity_can_list_pairs() {
    let dir = fixture("interactive_pairs");
    // 7: similar documents, 2: every pair, Enter: recommended percentage
    let input = format!("{}\n7\n2\n\n0\nq\n", path_str(&dir));
    let out = run(&[], &input);

    assert_eq!(out.status.code(), Some(0));
    let text = stdout(&out);
    assert!(
        text.contains("How similar should the pairs be?"),
        "{}",
        text
    );
    assert!(
        text.contains("1 similar pair among 3 documents compared"),
        "{}",
        text
    );
}

#[test]
fn interactive_similarity_rejects_nan_as_a_percentage() {
    let dir = fixture("interactive_nan");
    // 7: similar documents, 1: one against the others, 1: first document,
    // 4: type a percentage
    let input = format!("{}\n7\n1\n1\n4\nnan\n0\nq\n", path_str(&dir));
    let out = run(&[], &input);

    assert_eq!(out.status.code(), Some(0));
    let text = stdout(&out);
    assert!(text.contains("Not a number, using 30%"), "{}", text);
    assert!(!text.contains("NaN"), "{}", text);
}

/// A name can hold codes a terminal obeys: erase the line, go back to its
/// start, begin a new one, or show text backwards. What the user reads before
/// confirming must be what will happen, so every screen has to defuse them.
#[cfg(unix)]
#[test]
fn hostile_names_cannot_control_the_terminal() {
    let dir = temp_dir("hostile_names");
    // Erases its own line; draws a false one; reads backwards after "photo"
    let folder = dir.join("sub\u{1b}[2K\r\nkeep   FAKE");
    fs::create_dir(&folder).unwrap();
    let text = "ingeniero software rust sistemas embebidos sensores arduino";
    for name in [
        "a\u{1b}[2K\r\nkeep   FAKE.txt",
        "photo\u{202e}gnp.txt",
        "b.x\u{1b}[31m",
    ] {
        fs::write(dir.join(name), text).unwrap();
        fs::write(folder.join(name), text).unwrap();
    }
    let clean = |out: &Output, what: &str| {
        for shown in [stdout(out), stderr(out)] {
            for (n, line) in shown.lines().enumerate() {
                let bad = |c: char| c.is_control() || c == '\u{202e}';
                assert!(!line.contains(bad), "{what}, line {n}: {line:?}");
                assert!(!line.starts_with("keep   FAKE"), "{what}: forged line");
            }
        }
    };
    let photo = dir.join("photo\u{202e}gnp.txt");
    for action in [
        &["--largest"][..],
        &["--ext", "txt"],
        &["--dupes"],
        &["--same-name"],
        &["--old"],
        &["--organize", "type"],
        &["--similar-pairs"],
        &["--similar", path_str(&photo)],
    ] {
        let out = run(&[&[path_str(&dir)], action].concat(), "");
        // It did list them (nothing here is old enough for --old)
        let listed = stdout(&out).contains("photo") || action == ["--old"];
        assert!(listed, "{action:?}: {}{}", stdout(&out), stderr(&out));
        clean(&out, &format!("{action:?}"));
    }
    // The menu: every file, the folders, and picking a document to compare;
    // then a hostile folder itself
    let menu = run(&[path_str(&dir)], "1\n4\n7\n\n1\n\n0\n");
    for screen in ["All files in", "Folders in", "Picked: ", "similar to"] {
        assert!(stdout(&menu).contains(screen), "{}", stdout(&menu));
    }
    clean(&menu, "menu");
    clean(&run(&[path_str(&folder)], "0\n"), "menu in the folder");
    clean(&run(&[path_str(&folder), "--undo"], ""), "undo");
    let missing = folder.join("missing");
    clean(&run(&[path_str(&missing), "--dupes"], ""), "error");
}
