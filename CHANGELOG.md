# Changelog

All notable changes to OxideClean are listed here. Versions follow
[Semantic Versioning](https://semver.org); while the version starts with 0,
command-line flags may still change between minor versions.

## [0.1.1] - 2026-12-30

Security fixes. In 0.1.0, a folder prepared by someone else could make
OxideClean act outside it. Update before using `--organize`, `--undo` or any
move to the Trash on a folder you received from someone.

### Security

- **Organize and undo don't follow links.** With a subfolder that was a
  symlink, files could be moved out of the folder, or taken from outside it.
- **The organize log must be a regular file.** Through a link, file names
  could be written into any of your files, such as your shell's settings. It
  is now checked before anything moves.
- **The last copy can't be lost to a swapped file.** If the copy being kept
  was replaced by a link to the other one after the scan, the only real copy
  went to the Trash. Each file must now be the very one that was scanned. Not
  available on Windows.
- **File names can't control the terminal.** Codes hidden in a name could
  erase or fake lines of a list. They are now shown as text, like `\u{1b}`.

### Added

- `--version` (`-V`) shows which version you have. 0.1.0 doesn't know it.
- `SECURITY.md`: how to report a problem in private.

### Fixed

- Organize leaves alone files whose name its log can't hold (tabs, line
  breaks, invalid UTF-8). They were moved, and `--undo` couldn't bring them
  back.

### Changed

- If one of the folders organize would use (such as `Images`) is a link you
  made on purpose, files are no longer moved into it.

The reasoning is in [ADR-0010](https://github.com/feranando0241/OxideClean/blob/master/docs/adr/0010-hostile-folders.md).

## [0.1.0] - 2026-12-09

The first release: the terminal tool. The desktop window (`--features gui`)
is still in progress and is not part of the release builds.

### What it does

- **See where the space goes**: a summary after each scan, the whole tree
  folder by folder, the biggest files, files of one type, and the folders
  inside the scanned one.
- **Identical copies** (`--dupes`): byte-for-byte duplicates found by size,
  then the first 4 KB, then a full SHA-256, with hashes cached between runs.
  Extra copies go to the Trash only when you choose, and are re-read from disk
  right before moving.
- **Same name** (`--same-name`): files that share a name in different places.
- **Similar documents** (`--similar FILE`, `--similar-pairs`): compares the
  text of PDF, Word (.docx), text and Markdown files. Finds the same document
  in another format, versions with parts rewritten, and shortened or expanded
  versions, marks the newest, and can move copies with the same text to the
  Trash, always keeping one.
- **Forgotten files** (`--old`): big files neither modified nor read in
  months. Read-only.
- **Build folders** (`--artifacts`): `target`, `node_modules` and Python
  environments of projects you stopped working on, with how to rebuild them.
- **Screenshots** (`--screenshots`): screenshots and screen recordings you
  only took to paste, found by the mark macOS sets on them.
- **Organize** (`--organize`): sorts the loose files of a folder into
  subfolders by year, size, type or words in the name, with `--undo`.

Run `oxide_clean` with no arguments for the interactive menus, or
`oxide_clean --help` for every flag.

### Safety

- Nothing is deleted: files go to the system Trash, where they can be restored.
- Every move asks first, is re-checked from disk right before it happens, and
  is refused without a terminal unless `--yes` is given (where allowed).

### Known limits

- Built and tested on macOS (Apple Silicon and Intel); the tests also run on
  Linux. Screenshots are only found by their mark on macOS.
- The macOS builds aren't signed. The first time, macOS may refuse to open
  them; run `xattr -d com.apple.quarantine oxide_clean` once to allow it.
- Scanned PDFs (images of text) can't be compared: they have no text to read.
- Similar documents finds copies and versions well, but two different
  documents on the same topic usually score low (15–20%).

[0.1.1]: https://github.com/feranando0241/OxideClean/releases/tag/v0.1.1
[0.1.0]: https://github.com/feranando0241/OxideClean/releases/tag/v0.1.0
