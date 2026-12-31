# ADR-0010: Folders prepared to mislead the program

**Status:** Accepted
**Date:** 2026-12-30
**Deciders:** M4DEN5K (project owner)

## Context

OxideClean runs with the user's permissions. Someone who sends a folder (a zip, a repository, a shared drive) can't touch the user's files, but can try to make this program do it for them. It never runs the files it looks at, so an ordinary virus is not the danger. The danger is a folder arranged so that a correct-looking action has another result. The same cases also happen by accident: a link the user made, a sync tool replacing a file halfway through.

The five promises to keep, most important first:

1. Nothing outside the chosen folder is touched.
2. The last copy of something is never lost.
3. What the screen shows is what will happen.
4. Every move can be undone.
5. A bad file doesn't bring the program down.

Reading the code against them gave a list of suspected attacks. Each one was first written as a test. These worked against v0.1.0:

| Attack | What happened |
|---|---|
| A destination subfolder (`Images/`) is a symlink | Organizing moved files out of the folder |
| A forged log line, and a linked subfolder | `--undo` took a file from outside the folder |
| The organize log is a symlink | File names were written into any file of the user. A name can hold a command, so a link to `~/.zshrc` could run it in the next terminal. `--undo` also rewrote the linked file |
| The kept copy, or its folder, is replaced by a link to the extra copy after the scan | Both paths read the same data, so the check passed and the last copy went to the Trash. Same for documents with the same text |
| The folder of an extra copy, or a whole project, is replaced by a link | A file or a build folder outside went to the Trash |
| A name with terminal codes, line breaks or direction marks | It could erase its line, draw a false `keep` line, or read backwards |
| A name with a tab or a line break | It was moved, and `--undo` couldn't bring it back |

## Decision

**When something isn't what it seems, leave it alone and say why.** The rest of the items go on.

- **Subfolders must not be links.** Organizing checks it in the plan, so it shows before confirming, and again right before each move. Undoing checks it before each move.
- **The log must be a regular file.** Every use goes through one function (`log_path`), which refuses links, folders and pipes. With `--apply` it is checked before anything else: finding out after the moves would leave them without an undo.
- **A file is itself, not its content.** The scan records each file's device and inode, and `FileInfo::unchanged_on_disk` compares them with the size and date right before a move. Duplicates, same-text documents, screenshots and organizing all share that check. Build folders record and compare theirs too.
- **Names are written out, not obeyed.** Anything from the disk is printed through `safe` in `ui/style.rs`, which shows control characters, direction marks and most invisible characters as `\u{1b}` or `\n`. Accents, other alphabets and emoji stay as they are. A rule in `tests/architecture.rs` fails if `ui/` or `app/` prints a name the usual ways without it.
- **What the log can't hold isn't moved.** Files whose name has a control character or isn't valid UTF-8 stay, with the reason.

## Options Considered

| Option | Verdict |
|---|---|
| Resolving paths with `canonicalize` and checking they stay inside | Rejected: organizing only uses one level of subfolders, so checking that folder does the same with less |
| Opening folders without following links and moving relative to them (`openat`, `O_NOFOLLOW`) | Postponed: the only way to close the gap below, but it needs `unsafe` code or a new dependency |
| Keeping the log in the user's own data folder | Postponed, and worth doing: a received folder could no longer bring its own log. The log would stop travelling with the folder (ADR-0007), and existing logs would need migrating |
| Escaping strange names in the log | Rejected for now: a new format to read and keep compatible, for files that are rare |
| Detecting malicious files | Rejected: a link is a normal thing, and the program can't know the intention behind it |

## Consequences

- **Links made on purpose are refused too.** If `Images/` is a link to another disk, organizing leaves those files where they are.
- **A file replaced by an identical one is skipped.** A sync tool that rewrites a file gives it a new inode. Scanning again is enough.
- **A gap remains between the last check and the move.** It is as short as it can be without `openat`, and using it takes another program running on the same computer at that moment. For same-text documents, the check is repeated after reading them, because reading can take a while. No test covers that repetition: there is no reliable way to change a file exactly then.
- **Off Unix there is no file identity**, so the inode check does nothing there. The other checks still apply.
- **Not covered yet:** documents made to exhaust memory or time, and real files placed inside a fake build folder (they go to the Trash, where they can be restored).
- **What the tests prove:** every attack in the table failed its test before the fix and passes now. Most live in `src/tests/core_organize_hostile.rs`, `core_duplicates_trash.rs` and `tests/cli.rs`.
