//! Unit tests for `src/cli.rs`, loaded there as its `tests` module.

use super::*;

fn parse(line: &str) -> Result<Command, String> {
    let args: Vec<String> = line.split_whitespace().map(String::from).collect();
    parse_args(&args)
}

fn run(path: &str, action: Option<Action>) -> Result<Command, String> {
    Ok(Command::Run {
        path: path.to_string(),
        action,
        options: RunOptions::default(),
    })
}

fn dupes(trash: bool, assume_yes: bool, keep_in: Option<&str>) -> Option<Action> {
    Some(Action::Dupes {
        trash,
        assume_yes,
        keep_in: keep_in.map(String::from),
    })
}

#[test]
fn test_valid_commands() {
    assert_eq!(parse(""), Ok(Command::Interactive));
    assert_eq!(parse("~/Downloads --help"), Ok(Command::Help));
    assert_eq!(parse("--version"), Ok(Command::Version));
    assert_eq!(parse("-V"), Ok(Command::Version));
    assert_eq!(parse("."), run(".", None));
    assert_eq!(parse(". --largest"), run(".", Some(Action::Largest(10))));
    assert_eq!(parse(". --largest 3"), run(".", Some(Action::Largest(3))));
    assert_eq!(parse("--largest 3 ."), run(".", Some(Action::Largest(3))));
    assert_eq!(
        parse(". --ext pdf"),
        run(".", Some(Action::Ext("pdf".into())))
    );
    assert_eq!(parse(". --same-name"), run(".", Some(Action::SameName)));
    assert_eq!(parse(". --dupes"), run(".", dupes(false, false, None)));
    assert_eq!(
        parse(". --trash -y --dupes"),
        run(".", dupes(true, true, None))
    );
    assert_eq!(
        parse(". --dupes --keep-in Photos --trash"),
        run(".", dupes(true, false, Some("Photos")))
    );
    assert_eq!(
        parse(". --similar a.txt --threshold 55"),
        run(
            ".",
            Some(Action::Similar {
                file: "a.txt".into(),
                threshold: 55.0
            })
        )
    );
    assert_eq!(
        parse(". --threshold 80 --similar-pairs"),
        run(
            ".",
            Some(Action::SimilarPairs {
                threshold: 80.0,
                trash: false
            })
        )
    );
    assert_eq!(
        parse(". --similar-pairs --trash"),
        run(
            ".",
            Some(Action::SimilarPairs {
                threshold: DEFAULT_THRESHOLD,
                trash: true
            })
        )
    );
}

#[test]
fn test_run_options_work_with_any_action_and_the_menu() {
    assert_eq!(
        parse(". --dupes --no-cache --exclude Backups --exclude old/stuff"),
        Ok(Command::Run {
            path: ".".into(),
            action: dupes(false, false, None),
            options: RunOptions {
                use_cache: false,
                exclude: vec!["Backups".into(), "old/stuff".into()],
            },
        })
    );
    assert_eq!(
        parse("--exclude Backups ."),
        Ok(Command::Run {
            path: ".".into(),
            action: None,
            options: RunOptions {
                use_cache: true,
                exclude: vec!["Backups".into()],
            },
        })
    );
}

#[test]
fn test_help_shows_the_real_defaults() {
    // HELP is a plain string, so it can't read the constants itself
    assert!(HELP.contains(&format!("(default {})", DEFAULT_TOP)));
    assert!(HELP.contains(&format!("(default {})", DEFAULT_THRESHOLD)));
}

#[test]
fn test_usage_errors() {
    for bad in [
        ". --bogus",
        ". --ext",
        ". --ext --dupes",
        ". --dupes --same-name",
        ". --trash",
        ". --dupes --yes",
        ". --largest --threshold 10",
        ". --similar a.txt --threshold 150",
        ". --similar a.txt --threshold abc",
        ". --similar-pairs --threshold 101",
        ". --similar-pairs --similar a.txt",
        ". --similar-pairs --trash -y",
        ". --similar-pairs --yes",
        ". --largest --keep-in Photos",
        ". --dupes --keep-in",
        ". --exclude",
        ". --old 0",
        ". --artifacts 0",
        ". --all",
        ". --dupes --all",
        ". --artifacts 300000000000000",
        ". --artifacts -y",
        ". --artifacts --all --trash -y",
        ". --old 300000000000000",
        ". --old 30 --trash",
        ". --old 30 --threshold 5",
        ". other",
        "--dupes",
        ". --organize",
        ". --organize color",
        ". --organize type --trash",
        ". --organize type --yes",
        ". --dupes --apply",
        ". --apply",
        ". --organize type --dupes",
        ". --undo --apply",
        ". --screenshots 0",
        ". --screenshots -y",
        ". --screenshots --apply",
        ". --screenshots --all",
        ". --screenshots --keep-in Photos",
        ". --undo --trash",
        ". --undo --organize type",
        "--undo",
    ] {
        assert!(parse(bad).is_err(), "expected a usage error for '{}'", bad);
    }
}

#[test]
fn test_old_days_are_optional() {
    let artifacts = |days, all| {
        run(
            ".",
            Some(Action::Artifacts {
                days,
                all,
                trash: false,
                assume_yes: false,
            }),
        )
    };
    let trashing = |all, assume_yes| {
        run(
            ".",
            Some(Action::Artifacts {
                days: DEFAULT_ARTIFACT_DAYS,
                all,
                trash: true,
                assume_yes,
            }),
        )
    };
    assert_eq!(parse(". --artifacts --trash"), trashing(false, false));
    assert_eq!(parse(". --artifacts --trash -y"), trashing(false, true));
    assert_eq!(parse(". --artifacts --all --trash"), trashing(true, false));
    assert_eq!(
        parse(". --artifacts"),
        artifacts(DEFAULT_ARTIFACT_DAYS, false)
    );
    assert_eq!(parse(". --artifacts 30"), artifacts(30, false));
    assert_eq!(
        parse(". --artifacts --all"),
        artifacts(DEFAULT_ARTIFACT_DAYS, true)
    );
    assert_eq!(parse(". --all --artifacts 30"), artifacts(30, true));
    assert_eq!(
        parse(". --old"),
        run(".", Some(Action::Old(DEFAULT_OLD_DAYS)))
    );
    assert_eq!(parse(". --old 30"), run(".", Some(Action::Old(30))));
    assert_eq!(
        parse("--old 30 --exclude Backups ."),
        Ok(Command::Run {
            path: ".".into(),
            action: Some(Action::Old(30)),
            options: RunOptions {
                use_cache: true,
                exclude: vec!["Backups".into()],
            },
        })
    );
}

#[test]
fn test_organize_and_its_modifiers() {
    use crate::core::organize::OrganizeBy;
    let organize = |by, apply, assume_yes| {
        run(
            ".",
            Some(Action::Organize {
                by,
                apply,
                assume_yes,
            }),
        )
    };
    assert_eq!(
        parse(". --organize year"),
        organize(OrganizeBy::Year, false, false)
    );
    assert_eq!(
        parse(". --organize size"),
        organize(OrganizeBy::Size, false, false)
    );
    assert_eq!(
        parse(". --organize words --apply"),
        organize(OrganizeBy::Words, true, false)
    );
    assert_eq!(
        parse("--apply -y . --organize type"),
        organize(OrganizeBy::Type, true, true)
    );
    assert_eq!(
        parse(". --undo"),
        run(".", Some(Action::Undo { assume_yes: false }))
    );
    assert_eq!(
        parse(". --undo --yes"),
        run(".", Some(Action::Undo { assume_yes: true }))
    );
}

#[test]
fn test_screenshots_and_its_modifiers() {
    let shots = |days, trash, assume_yes| {
        run(
            ".",
            Some(Action::Screenshots {
                days,
                trash,
                assume_yes,
            }),
        )
    };
    assert_eq!(parse(". --screenshots"), shots(1, false, false));
    assert_eq!(parse(". --screenshots 7"), shots(7, false, false));
    assert_eq!(parse(". --screenshots --trash"), shots(1, true, false));
    assert_eq!(
        parse(". --screenshots 30 --trash -y"),
        shots(30, true, true)
    );
}
