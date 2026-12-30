# Working on OxideClean

How the code is laid out, how it is tested, and what it depends on. The reasons are in the [decision records](adr/).

---

## Project structure

```
src/
├── main.rs            — Entry point: parse arguments, pick a mode
├── cli.rs             — Command-line argument parsing
├── app.rs             — What every action shares: errors, the scan, the dispatch and the rules for moving files
├── app/               — Actions with their own file: duplicates.rs, artifacts.rs, screenshots.rs, organize.rs, similar.rs
├── core/              — Logic only: never prints, never reads input
│   ├── models.rs      — FileInfo (size, dates) and FileId (identity of a file's data on disk)
│   ├── paths.rs       — Matching folders typed by the user against scanned paths
│   ├── scanner.rs     — Recursive directory scanning and ignore rules
│   ├── files.rs       — Biggest files, by type, same name, where the space goes
│   ├── old_files.rs   — Forgotten files: untouched for months (ADR-0004)
│   ├── artifacts.rs   — Finding build folders in projects (ADR-0005)
│   ├── artifact_trash.rs — Moving them to the Trash, re-verified from disk
│   ├── screenshots.rs — Screenshots left behind after pasting (ADR-0008)
│   ├── trash.rs       — What every move to the Trash shares: one attempt per item, and a report of what stayed and why
│   ├── organize/      — Sorting loose files into folders (ADR-0007)
│   │   ├── mod.rs        — Planning and moving, never overwriting
│   │   └── log.rs        — The move log and undoing from it
│   ├── duplicates/    — Everything about identical files
│   │   ├── mod.rs        — Finding them (size → prefix → full hash)
│   │   ├── hashing.rs    — Full and 4 KB prefix SHA-256, parallel hashing (its thread count is shared with similarity/)
│   │   ├── hash_cache.rs — Hashes saved between runs
│   │   └── trash.rs      — Moving extra copies to the Trash, re-verified from disk
│   ├── similarity/    — Comparing documents by content
│   │   ├── mod.rs        — Reading documents, the composite score, one against the others
│   │   ├── terms.rs      — Weighted terms and the weighted Jaccard score
│   │   ├── pairs.rs      — Every document against every other
│   │   └── trash.rs      — Moving files with the same text to the Trash, re-verified from disk
│   └── docx.rs        — The text of a Word document, for similarity/
├── ui/                — Everything printed or typed
│   ├── style.rs       — Colors, titles, prompts, text helpers
│   ├── report.rs      — Result screens, and the report shared by moves to the Trash
│   ├── duplicates.rs  — The identical files screens: list, choosing, results
│   ├── artifacts.rs   — The build folders screens: list, choosing, results
│   ├── organize.rs    — The organize plan, questions and results
│   ├── screenshots.rs — The screenshots screens: list, choosing, results
│   ├── similar.rs     — The similar documents screens: one against the others, and pairs
│   ├── input.rs       — Reading lines, paths, yes/no answers and selections
│   ├── menu.rs        — Start screen and action menu
│   ├── browser.rs     — Folder browser
│   ├── picker.rs      — Paginated document picker
│   └── progress.rs    — Loading spinner with a live counter
└── tests/             — Unit tests, one file per module (<layer>_<module>.rs)
    ├── core_duplicates_props.rs — Property tests (random folders vs. brute force)
    └── core_test_support.rs     — Helpers shared by core's tests
tests/
├── cli.rs             — End-to-end tests that run the real binary
└── architecture.rs    — Structure rules (see below)
```

**Structure rules, enforced by `cargo test` and CI** (`tests/architecture.rs`):

1. `core/` never imports `ui/`, `app` or `cli`.
2. `core/` never prints or reads input; it returns data or a typed error.
3. No source file grows past 500 lines; split it by responsibility instead.
4. Unit tests live in `src/tests/`, not inside the production files, and every file there must be loaded by a `#[path]` (otherwise its tests would silently never run).
5. `ui/` and `app/` print names and paths only through the helpers in `ui/style.rs`, because a name can hold codes the terminal obeys.

On top of that, CI rejects unformatted code (`cargo fmt --check`) and any clippy warning. See [ADR-0002](adr/0002-modular-architecture.md) for the reasoning and a short "how to add a feature" guide.

---

## Running the tests

```bash
cargo test
```

- **Unit tests** live in `src/tests/`, one file per module (e.g. `src/tests/core_duplicates_trash.rs` for `src/core/duplicates/trash.rs`). Each module loads its file with `#[cfg(test)] #[path = "…"] mod tests;`, so the tests can still reach private items. They cover ignore rules, duplicate detection (oldest kept, hardlinks, same prefix with different content, kept copy changed before trashing), matching folders typed by the user, forgotten files (every rule and edge case), build folders (what counts, what doesn't, symlinks, hardlinks), organizing (never overwriting, files changed after the plan, names differing only in case, names the log can't hold, words with accents in either Unicode form, undo and log lines that try to leave the folder), hostile folders (links in place of folders, files or the log, and files swapped after the scan), screenshots (names in both languages, the macOS mark read from a real file, photo libraries skipped), file queries, similarity scoring, size and age formatting, exit commands and argument parsing.
- **Property tests** in `src/tests/core_duplicates_props.rs` build 150 random folders per run (exact copies, same-prefix-different-tail files, hardlinks, empty files, sizes around the 4 KB boundary). They check that detection matches a brute-force byte comparison with no cache, a cold cache and a warm cache. After moving the copies (to a fake Trash), they check that no content was lost, no duplicates remain and the freed space is what was promised. A failure prints the seed that reproduces it.
- **More property tests:** forgotten files are checked against the rules written independently, and every file must land in exactly one group. Build folders are checked on random projects mixed with look-alikes: exactly the build folders must be listed, no look-alike and none missed. Moving every movable one (to a fake Trash) must leave every other file identical, byte for byte.
- **End-to-end tests** in `tests/cli.rs` run the compiled binary against a temporary folder and check what the user sees: output and exit codes for every CLI action, the refusal to trash or move files without a terminal, undoing an organized folder, names with terminal codes, and the interactive menus. Two of them use real tools, offline: a Rust project and a Node project are built, lose their build folder, are rebuilt, and must still run. `cargo` is always there; the Node one needs `npm`, and says it was skipped if it isn't installed. A run that takes more than 30 seconds fails its test, so a hang shows up as a failure instead of a stuck build.
- **Mutation testing** checks the tests themselves: [cargo-mutants](https://mutants.rs) breaks `src/core` one small change at a time and reports the changes no test noticed. 95% of them are caught (701 of 735), and each of the 34 left has a reason recorded. How to run it, the rules for what each survivor means, and what it found are in [ADR-0009](adr/0009-mutation-testing.md).

**Continuous integration:** GitHub Actions (`.github/workflows/ci.yml`) runs `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test` on macOS and Linux for every push to `master` and every pull request. Any new warning fails the build. A separate job runs `cargo audit` against the [RustSec](https://rustsec.org) advisory database, on every push and also every Monday, since new vulnerabilities get published even when the code doesn't change.

---

## Dependencies

| Crate | Version | Purpose |
|-------|---------|---------|
| `sha2` | 0.11 | SHA-256 hashing for duplicate detection |
| `trash` | 5.2.9 | Cross-platform safe move-to-Trash |
| `pdf-extract` | 0.12 | Text extraction from PDF files |
| `flate2` | 1 | Reading Word files (a .docx is a compressed archive). Already built for `pdf-extract`, so it adds no new crate |
| `libc` | 0.2 | macOS only: reading the screenshot mark (`getxattr`). Already built for `sha2`, so it adds no new crate. It is the project's only `unsafe` code: one read-only function, see [ADR-0008](adr/0008-screenshots.md) |
