# How OxideClean works

What each feature looks at, what it leaves alone, and why.

- [How the similarity engine works](#how-the-similarity-engine-works)
- [How duplicate detection works](#how-duplicate-detection-works)
- [How forgotten files are found](#how-forgotten-files-are-found)
- [How build folders are found](#how-build-folders-are-found)
- [How screenshots are found](#how-screenshots-are-found)
- [How files are organized](#how-files-are-organized)
- [Ignored directories and files](#ignored-directories-and-files)

---

## How the similarity engine works

Option **[7]** compares one document with the others (`--similar FILE`), or every document with every other to list the pairs of similar ones (`--similar-pairs`), such as versions of the same CV saved under different names. `--similar-pairs` first groups the files with the same text (copies, or the same document saved as PDF and Word) and lists each group once, then compares one file per group, so copies don't multiply the pairs. Every file shows when it was last modified, and the newest of a pair or group is marked (`newer`, with `--similar`, when a match is newer than your document); files sharing the latest date aren't marked, since there's no telling them apart. When nearly all of one document (95% of its phrases, weighted) is inside another that has at least a tenth more, they're marked `shorter version` and `longer version` and listed whatever the threshold, since half of a document only scores about 50%. An edit isn't a version: rewriting 5% of a text leaves about 95% both ways, which is why the longer one must have clearly more. With `--trash` (or from the menu) you can then move files of a same-text group to the Trash, choosing them by number: each group must keep at least one, and right before each move the file and the one kept are read again and must still have the same text, or nothing moves. It never runs without asking (`--yes` is refused), since only you know whether the PDF or the Word copy is the one to keep. Both use a **Composite Score**:

| Weight | Metric | What it measures |
|--------|--------|-----------------|
| 50% | Vocabulary (weighted Jaccard) | Shared keywords, counting how often each document uses them |
| 40% | Bigrams (weighted Jaccard) | Shared 2-word phrases — indicates shared structure |
| 10% | Length ratio | Penalizes comparing a 10-word file to a 10,000-word file |

**Supported file types:** PDF, Word (DOCX), TXT, MD, JSON, CSV, RS, PY, JS, C, CPP. From a Word document only the body is read (not headers, footers or comments); Word's `~$` lock files are ignored.

A word weighs `1 + ln(times it appears)`, so the words a document keeps coming back to count more, without one repeated word taking over. The score only depends on the two documents compared, never on what else is in the folder. Common words in English and Spanish (with or without accents) are ignored. Documents are read on up to 4 threads, and `--similar-pairs` compares on up to 4 threads too: about 2 s for 1,000 documents of 800 words and 7 s for 2,000 on an Apple A18 Pro (the time grows with the square of the number of documents). Files over 50 MB are skipped, and the results say how many documents were skipped or had no text to read (blank, damaged or scanned PDFs).

**Threshold guide:**

| Range | Meaning |
|-------|---------|
| >= 70% | Very similar — same topic, structure, and phrasing |
| 40-69% | Related — shared vocabulary, different focus |
| 15-39% | Somewhat related — share some terms in the field |
| < 15% | Distant — very little content overlap |

---

## How duplicate detection works

Option **[5]** (or `--dupes`) narrows the candidates in three steps, so most files are never read in full:

1. **Group by file size.** Files with different sizes can't be identical. This needs no reading at all.
2. **Compare the first 4 KB.** Same-size files that start differently are ruled out after a tiny read.
3. **Full SHA-256.** Only the files left are hashed in full, on up to 4 threads. Identical hashes mean byte-for-byte duplicates.

Hardlinks (several paths to the same data) count as one file. They are never reported as copies of each other, and when an extra copy has several paths, all of them are moved, because the space only comes back once every path is gone.

**Hash cache.** Hashes are saved between runs (`~/Library/Caches/oxide_clean/hashes.tsv` on macOS), so scanning the same folder again skips files that haven't changed. A hash is reused only if the file's size, modification time, change time (ctime) and inode all match, which catches edits even when tools preserve the modification time. A corrupt or outdated cache is ignored, entries unused for 90 days are dropped, and `--no-cache` turns it off. See [ADR-0003](adr/0003-hash-cache.md).

**Moving to the Trash never trusts the cache.** Right before acting, the kept copy and every extra copy are re-read from disk, and each must still be the very file that was scanned, not a link or another file put in its place. If anything changed, that file (or the whole group, if the kept copy changed) is skipped. Duplicates are listed with the space that would be recovered. In the menu you then choose what to do:

- `y` moves every extra copy to the Trash.
- Group numbers (`1,3,5-7`) move only those groups.
- `k <folder>` keeps the copies inside a folder (e.g. `k Photos`) and shows the groups again.
- Enter leaves everything as it is.

Everything goes to the macOS Trash, where it can be restored.

---

## How forgotten files are found

A file is listed by `--old` (menu option 8) when **all three** hold, with the default of 180 days:

1. It wasn't **modified** in the last 180 days.
2. It wasn't **read** in the last 180 days, as far as the file system records reads.
3. It didn't **arrive** on this disk, or have its details changed, in the last **30 days**.

Exactly 180 days doesn't count; it must be older. The list shows the 20 biggest with how long each has been untouched, the total for all of them, and which folders hold that space. Hardlinks count once.

**Why it errs towards listing less.** Unlike a duplicate, an old file may be the only copy, so a wrong "forgotten" is worse than a missed one. Every rule can only take files *off* the list:

- Read times alone prove nothing: on APFS, reading a file often doesn't update them. So a recent read keeps a file off the list, but an old read time isn't trusted to mean "unread", and the screen says "untouched", never "unread".
- Unpacking an archive or copying with `cp -p` keeps old modification dates, and on macOS it even moves the creation date back. The 30-day rule therefore uses the change time (ctime), which no tool can set back.
- Files without a modification date, or with a date in the future, aren't judged; the screen says how many there were.

Details and measurements: [ADR-0004](adr/0004-forgotten-files.md).

---

## How build folders are found

`--artifacts` (menu option 9) lists folders that compilers and package managers generate, in projects you haven't touched for 90 days. On its own it only lists and measures. No project tool such as `cargo` or `npm` is ever run, because that would execute the project's own code.

| Type | Folder | Must also have | Rated reliable when |
|---|---|---|---|
| Rust | `target/` | `Cargo.toml` beside it, `CACHEDIR.TAG` inside it | `Cargo.lock` exists |
| Node | `node_modules/` | `package.json` beside it | A lockfile exists |
| Python | `.venv/`, `venv/` | `pyvenv.cfg` inside it | Never: few projects record exact versions |

- **A closed list:** any other folder is ignored, whatever its name. Hidden folders aren't searched, which keeps the `node_modules` of your editor's extensions out.
- **One recent file protects the whole project**, using the same rules as forgotten files, and so does recent Git activity. Projects in use, or that arrived in the last 30 days, are only counted.
- **`--all` shows every project** with its state, because active projects pile up build files too. In the menu, answer `all`. The closed list still applies: `--all` drops the activity rule, not the others.
- **`(!)` marks a folder whose rebuild may not give the same result**, and any old project can fail to rebuild if a package or tool has moved on.

Sizes are logical file sizes, usually a little below what `du` shows.

**Moving to the Trash.** With `--trash`, or from the menu, you choose what to move. Space comes back when you empty the Trash.

| Case | Can it move? |
|---|---|
| Forgotten project, Rust or Node with a lockfile, no programs in `target/release` | Yes: the only case `y` and `--yes` reach |
| Active project, one that can't be judged, or `(bin)`: programs in `target/release` | Only by number, and after typing `yes` |
| Python environment or no lockfile (`-` in the list) | No |

Right before each move, the tool checks from disk that the folder still qualifies, that a forgotten project wasn't used since the list, and that nothing inside changed in the last 10 minutes, which could mean a build is running. Anything that fails stays where it is, with the reason shown. `--all --trash --yes` is rejected, so a script can never reach an active project.

Details: [ADR-0005](adr/0005-build-artifacts.md).

**Tested promise:** a property test builds random projects mixed with look-alikes (a `target` holding a thesis, a `venv` without `pyvenv.cfg`) and runs the real move on them, with a fake Trash: exactly the movable build folders must go, and every other file must stay identical byte for byte. End-to-end tests take a real Rust project and a real Node project through build, removal and rebuild, and run the result.

---

## How screenshots are found

`--screenshots` (menu option 11) lists the screenshots and screen recordings older than a day, biggest first. They're meant for screenshots you took only to paste somewhere.

- **macOS marks every screenshot** it saves, whatever its name or language. That mark is what's checked first.
- **Without the mark** (AirDrop, downloads), a file counts only if its name starts like macOS names them, date included: `Screenshot 2026-…`, `Captura de pantalla 2026-…`, `Screen Recording 2026-…`. These show `(name)` in the list.
- **Photo libraries are never entered**, and anything changed in the last day stays.
- With `--trash` you choose which go to the Trash. Each one is checked again first: one you edited since the list stays.

**Better still: don't save them.** Add Control to the shortcut (⌘⌃⇧4) to copy a screenshot to the clipboard without saving a file, or choose Options → Save to → Clipboard in ⌘⇧5.

Details: [ADR-0008](adr/0008-screenshots.md).

---

## How files are organized

`--organize` (menu option 10) sorts the files **directly in the folder** into subfolders. Subfolders are never entered, so projects and macOS bundles like `.photoslibrary` stay whole, and hidden files stay where they are. On its own it only shows the plan.

| By | Folders |
|---|---|
| `year` | `2024`, `2025`… from the modification date; `Unknown year` if there is none |
| `size` | `Under 1 MB`, `1 MB to 100 MB`, `100 MB to 1 GB`, `Over 1 GB` |
| `type` | `Images`, `Videos`, `Audio`, `Documents`, `Archives`, `Code`, `Other` |
| `words` | `Projects` (proyecto, project), `Homework` (tarea, homework, assignment), `Websites` (website, sitio, web), `Solutions` (solución, solution), `Resumes` (resume, cv, currículum); then `PDF` and `CSV` by extension. Files with none stay put |

- **Nothing is ever overwritten.** If the name is taken, the file stays and the reason is shown.
- **Downloads in progress stay**, and so does anything changed in the last 10 minutes.
- **Each file is checked again** right before it moves: one that changed since the plan stays.
- **Every move is logged** in `.oxide_clean_organize.tsv` inside the folder. `--undo` (or `undo` in the menu) puts files back, newest first, again without overwriting. Whatever can't be put back stays in the log to retry.
- **Links are never followed.** If a destination folder such as `Images` is a link to another place, its files stay. If the log is a link, nothing moves at all.
- **Names the log can't hold stay**: those with tabs, line breaks or invalid UTF-8.

Moving onto exFAT or FAT32 drives isn't supported yet: those files are reported as not moved. Details: [ADR-0007](adr/0007-organize-files.md), and [ADR-0010](adr/0010-hostile-folders.md) for folders prepared by someone else.

---

## Ignored directories and files

OxideClean automatically skips folders and files that generate noise:

**Ignored directories:** `.git`, `target`, `node_modules`, `.cache`, `.vscode`, `.idea`, `.Trash`, `venv`, `.venv`, `env`, `.env`, `__pycache__`, `Library`, `dist`, `build`, `.next`, `.nuxt`, `out`, `site-packages`, `.gem`, `.npm`, `.yarn`, `.pnpm-store`, `.mypy_cache`, `.pytest_cache`, `.ruff_cache`, `.tox` — plus every other hidden folder, and any folder ending in `_venv`, `-venv`, `-env`, `.app`, `.framework`, or `.bundle`.

**Ignored files:** `.DS_Store`, `.localized`, `Thumbs.db`, `desktop.ini`, `package-lock.json`, `yarn.lock`, `pnpm-lock.yaml`, `Pipfile.lock`, `poetry.lock` — plus files with extensions `.pyc`, `.pyo`, `.class`, `.o`.
