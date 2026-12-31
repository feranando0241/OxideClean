# ADR-0009: Checking the tests with mutation testing

**Status:** Accepted
**Date:** 2026-12-16
**Deciders:** M4DEN5K (project owner)

## Context

After v0.1.0 the suite had 163 tests (125 unit, 5 architecture, 33 end-to-end), all passing in about 3 seconds. Passing only proves the tests agree with the code as it is. It doesn't prove they would notice if the code were wrong, and this tool moves people's files: a test that can't fail is worse than none, because it gives confidence it hasn't earned.

The audit had two parts.

**1. Reading every test.** It found tests that could never fail, tests that checked less than their name claimed, and repetition. All of it was fixed in the test code only:

- **Assertions that couldn't fail.** The build-folder property test removed the folders itself and then checked that nothing else changed, which only tested `remove_dir_all`. It now checks only what it can prove, that exactly the build folders are listed (no look-alike, none missed), and is named `prop_lists_exactly_the_build_folders`. The cargo and npm rebuild tests checked that files the test never touched were still there; those checks are gone, and the tests now say they verify the premise of ADR-0005 (the tool rebuilds what was removed), not our code.
- **A check that couldn't fail by construction.** `--screenshots --trash` ran on a folder with nothing old enough to list, so "nothing was moved" was always true. That half was removed; the Trash flow is covered by the unit tests.
- **A hang instead of a failure.** The end-to-end runner had no timeout, so a menu looping on closed input would have blocked CI forever. Each run now fails after 30 seconds.
- **Repetition.** One test duplicated what `prop_detection_matches_brute_force` already checks, with a fixture copied from another test; it was deleted. Helpers repeated across files (`DAY`, `later()`, `set_modified`, `doc`, `file_info`) moved to `src/tests/core_test_support.rs`.
- **Leftover folders.** `temp_dir()` now returns a guard that deletes the folder when the test ends, also when an assert fails.

**2. Mutation testing**, for what reading can't show.

## Decision

Use [cargo-mutants](https://mutants.rs) to check the tests. It changes the code one small way at a time (a `<` into `<=`, a function body into `return 0`, a deleted `!`), runs the suite against each change (a *mutant*) and reports the ones no test noticed. It is a tool installed on the developer's machine (`cargo install cargo-mutants`), not a dependency of the project.

**Scope:** `src/core`, where every decision about the user's files lives. `ui/` and `app/` are covered by the end-to-end tests and by manual before/after comparison.

**How to run it:**

```bash
# Count the mutants without running anything (seconds)
cargo mutants --list -f 'src/core/**' -e '**/core_duplicates_props.rs' | wc -l

# Full run: about 40 minutes on a Mac with 2 performance cores
cargo mutants -j 2 -f 'src/core/**' -e '**/core_duplicates_props.rs'

# Day to day: only the code a change touches (a few minutes)
git diff master > /tmp/change.diff
cargo mutants --in-diff /tmp/change.diff
```

The `-e` is needed because `core_duplicates_props.rs` is loaded with `#[cfg(all(test, unix))]`, which cargo-mutants doesn't recognize as test code, so it would mutate the tests themselves. Results go to `mutants.out/`, which is git-ignored. `mutants.out/missed.txt` lists the mutants that survived.

**What to do with a survivor.** These rules were written before looking at the results, so the results couldn't bend them:

| The surviving mutant | Decision |
|---|---|
| In code that moves or deletes files | A new test, first priority: here a missed bug is lost data |
| In what gets listed, and it changes what the user sees | A new test |
| *Equivalent*: changes nothing observable | No test. If it reveals dead or redundant code, simplify the code instead |
| Only in progress counters or messages | A test if it's cheap; low priority |
| A timeout | Usually counts as caught (the code hung); check it |
| Doesn't compile | Ignore |

cargo-mutants says whether *the suite* caught a mutant, not *which test* did. To know whether one test is redundant, run its module without it: `cargo mutants -f <file> -- --skip <test>`, and compare.

## Results

| | Mutants that compile | Caught | Survived |
|---|---|---|---|
| Before (163 tests) | 735 | 647 (88%) | 88 |
| After (178 tests) | 735 | **701 (95%)** | 34, each one justified below |

The code that moves files was the best covered from the start: 91% caught before any new test. No production code changed; every fix was in the tests.

**What the survivors revealed:**

1. **Six gaps that could lose data.**
   - The 10-minute "something is still writing here" margin could have dropped to 70 seconds in both `artifact_trash.rs` and `organize`, unnoticed. The tests only tried 1 minute and 11 minutes. Now 9 minutes is tested too.
   - The count of programs in `target/release/`, which stops a Rust build folder from being moved without asking (it holds the only copy of the release binaries), was tested with exactly one program. A version that always returned 1 passed, and so did one that counted the files that *aren't* programs.
   - The rules that skip any hidden folder and any `_venv`/`-env` folder were only tested with names already on the fixed list.
2. **Boundaries tested with the code's own constant**, three times: `MB` in organize, `MAX_XML_BYTES` in docx, `MAX_DOCUMENT_BYTES` in similarity. When the test computes `folder(MB - 1)`, changing `MB` changes the test with it, so it can never fail. The 10-minute margin had a related gap: its tests used literal times, but none near the limit.
3. **Fixtures whose answer is a constant.** One program, one extra copy: a mutant that returns 1 passes by coincidence. The end-to-end check "1 extra copy" was such a case.
4. **A third test that couldn't fail:** the corrupt-cache test wrote cache lines for a file id (`1 2`) that never matches the real file, so the hash was recomputed whatever the cache said. It now starts from a real cache, checks that this cache *is* reused, then damages it field by field.
5. **Whole paths never exercised:** no valid PDF was ever read (only damaged ones), no zip entry had an extra field or comment, no `&lt;` `&gt;` `&quot;` `&apos;` was decoded, no unreadable folder was counted, and two mutants of `year_of` gave the wrong year on 799 early-March days between 1970 and 1999 without any test noticing (the real code was right; nothing proved it). It is now compared with the calendar for every day from 1970 to 2400.

**The 34 that remained, plus one.** A new run that shows a survivor not on this list is a new gap. Line numbers are those of 0.1.1, measured again on the files it changed (ADR-0010). That run added `models.rs:114`, and found one new gap: a check added for hostile logs had left the test for a damaged log testing nothing. It has a test again.

| Why it needs no test | Where |
|---|---|
| Equivalent: a `<`/`>` that only differs when a time or size equals the limit exactly | `artifact_trash.rs:85`, `organize/mod.rs:403`, `screenshots.rs:83`, `screenshots.rs:206`, `old_files.rs:75`, `similarity/mod.rs:319`, `similarity/mod.rs:385` |
| Equivalent: same result by another route | `organize/mod.rs:431:49` and `:434` (0 different days from 1970 to 2400, checked one by one), `docx.rs:46`, `:48`, `:148`, `similarity/mod.rs:304`, `similarity/terms.rs:95`, `:96` |
| Only affects speed | `duplicates/hashing.rs:64` (×2, thread count), `duplicates/mod.rs:256` (an extra full hash), `similarity/terms.rs:65` (hash buckets, then real equality) |
| Can't be reached by a test: a metadata read that fails, or input the caller never passes | `artifacts.rs:236` (×2), `:252`, `:253` (×2), `similarity/terms.rs:131` |
| Code for other platforms, not compiled on macOS | `artifacts.rs:286`, `models.rs:104` (×2), `:114`, `:137`, `duplicates/hash_cache.rs:242`, `screenshots.rs:165` (caught on Linux in CI) |
| The real Trash, which tests never touch on purpose | `trash.rs:26`, `duplicates/trash.rs:51` |
| The panic hook for broken PDFs: would need to capture the process's stderr | `similarity/mod.rs:170` |

## Options Considered

| Option | Verdict |
|---|---|
| Code coverage (`cargo llvm-cov`) | Rejected as the measure: it shows that a line *ran*, not that a test would notice it changing. Every gap above was on lines the tests already ran |
| Running every mutant in CI on each push | Rejected: about 40 minutes per run. `--in-diff` on pull requests is the candidate if it becomes a habit |
| Mutating `ui/` and `app/` | Not now: most of their mutants would change wording on screen, and the end-to-end tests check what matters there |
| Deleting the tests that the property tests also cover | Mostly rejected. Tests that pin a known trap by name stay (same 4 KB prefix with different content, hardlinks, the seed-16 hardlink regression, the exact age boundaries): the property tests depend on their random generator, and if it changes, the trap could stop being generated |
| Organizing `src/tests/` into folders by kind of test | Rejected: each file is loaded *inside* the module it tests to reach private items, and one module's tests mix kinds. ADR-0002's flat layout stays |

## Consequences

- **Two rules for new tests.** Write boundaries as literal numbers, never with the code's constant. Make a fixture's expected count something a constant can't guess: 2 or 3, not 0 or 1.
- **A test isn't finished when it passes.** It is finished when it fails with the code broken. For logic that moves files, run cargo-mutants on that file before merging.
- `tests/cli.rs` is over 500 lines (the architecture test only checks `src/`). It should be split by feature the next time end-to-end tests are added.
- Changing `#[cfg(all(test, unix))]` on the property tests to `#[cfg(test)]`, with `#![cfg(unix)]` inside the file, would remove the need for the `-e` flag.
- Tests still leave one folder per run in the system temp dir, the hash cache the end-to-end tests share. Folders from runs before the guard existed are still there too. A cleanup that only removes folders of test processes that have ended is pending.
