# Using OxideClean

Every command and menu. For how each feature decides, see [How it works](how-it-works.md).

## Command-line usage

Run without arguments for the interactive menus, or pass a path and one action to run it directly and exit:

```bash
oxide_clean ~/Downloads                      # scan, show summary, open the action menu
oxide_clean ~/Downloads --largest 20         # top 20 largest files (default 10)
oxide_clean ~/Downloads --ext pdf            # all PDF files
oxide_clean ~/Downloads --dupes              # list exact duplicates (read-only)
oxide_clean ~/Downloads --dupes --trash      # move duplicate copies to Trash (asks first)
oxide_clean ~/Downloads --dupes --trash -y   # same, without asking
oxide_clean ~/Pictures --dupes --keep-in Albums --trash   # keep the copies inside Albums/
oxide_clean ~ --dupes --exclude Library --exclude Backups  # leave folders out of the scan
oxide_clean ~/Downloads --same-name          # files that share a name
oxide_clean ~/Downloads --old                # untouched for 180+ days, biggest first
oxide_clean ~/Downloads --old 365            # untouched for more than a year
oxide_clean ~ --artifacts                    # build folders of projects untouched for 90+ days
oxide_clean ~ --artifacts 30 --exclude Work  # 30 days, leaving a folder out
oxide_clean ~ --artifacts --all              # every project, marking the active ones
oxide_clean ~ --artifacts --trash            # choose which to move to the Trash
oxide_clean ~ --artifacts --all --trash      # same, with active projects to choose from
oxide_clean ~ --artifacts --trash -y         # move the clear-cut ones without asking
oxide_clean ~ --screenshots                  # screenshots older than a day (read-only)
oxide_clean ~ --screenshots --trash          # choose which to move to the Trash
oxide_clean ~/Downloads --organize type      # plan sorting the loose files by type (read-only)
oxide_clean ~/Downloads --organize words --apply   # sort by words in the name (asks first)
oxide_clean ~/Downloads --undo               # put back what --organize --apply moved
oxide_clean ~/Documents --similar thesis.pdf --threshold 50
oxide_clean ~/Documents --similar-pairs      # every pair of similar documents (e.g. versions of a CV)
oxide_clean ~/Documents --similar-pairs --trash   # ...and choose copies with the same text to move
oxide_clean --help
oxide_clean --version
```

- `--dupes` on its own never deletes anything.
- `--old [DAYS]` only lists; it never moves or changes anything. See [How forgotten files are found](how-it-works.md#how-forgotten-files-are-found).
- `--artifacts [DAYS]` only lists too; `--all` adds the projects in use, and `--trash` moves the ones you choose. See [How build folders are found](how-it-works.md#how-build-folders-are-found).
- `--similar-pairs` only lists; `--trash` moves the files with the same text as another that you choose, one always staying.
- `--screenshots [DAYS]` only lists; `--trash` moves the ones you choose. See [How screenshots are found](how-it-works.md#how-screenshots-are-found).
- `--organize year|size|type|words` only shows the plan; `--apply` moves, and `--undo` puts files back. See [How files are organized](how-it-works.md#how-files-are-organized).
- `--keep-in <FOLDER>` keeps, in each group, every copy inside that folder instead of the oldest, so nothing inside it is ever moved (groups without a copy there keep the oldest). If the folder doesn't exist or holds no copy at all, the run stops with an error and nothing is moved, so a typo can't make `--trash --yes` remove the copies you meant to keep.
- `--exclude <FOLDER>` leaves a folder out of the scan; repeat it for several. Folders are relative to the scanned path, or full paths; `..` and symlinks to a folder inside the scan work too.
- `--no-cache` doesn't reuse or save file hashes between runs.
- `--trash`, `--apply` and `--undo` always ask for confirmation unless `--yes`/`-y` is given. Without a terminal to ask on (e.g. in a script), they refuse and exit with an error.
- Output can be piped or redirected (`> report.txt`); colors turn off automatically.
- Exit codes: `0` success, `1` runtime error, `2` invalid arguments.

See [ADR-0001](adr/0001-cli-arguments.md) for the design rationale.

---

## Usage (interactive)

When launched, OxideClean presents a startup prompt:

```
OxideClean
See what's using space, find identical copies and similar documents.

Which folder do you want to look at?
  • Type its path       e.g. ~/Downloads, or . for the current folder
  • Type b              to browse your folders
  • Type q              to quit
›
```

After scanning, you get a short summary of where the space goes, then the action menu:

```
What would you like to do?

  Look around
    1  See every file, folder by folder
    2  See the 10 biggest files
    3  See only one type of file (pdf, jpg, mp4…)
    4  List the folders inside this one

  Clean up
    5  Find identical copies of files (and free up space)
    6  Find files with the same name in different places
    8  Find big files nobody has touched in months
    9  Find build folders of projects you stopped working on
    11 Find old screenshots you only took to paste

  Organize
    10 Sort the files in this folder into folders (or undo it)

  Compare documents
    7  Find documents with similar content

    0  Choose another folder        ?  Show this menu again
```

After the first action, the menu shrinks to a two-line reminder; type `?` to see the full one again.
