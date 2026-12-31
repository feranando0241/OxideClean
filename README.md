# OxideClean

See what is filling your disk, and clean it up carefully. OxideClean finds identical copies, forgotten files, leftover build folders and old screenshots, compares documents by their text, and sorts loose files into folders, all from the terminal. Written in Rust, for macOS and Linux.

**It is careful with your files:**

- **Nothing is deleted.** Files go to the system Trash, and organizing can be undone.
- **It looks first and asks before moving.** Every action starts as a list you can read.
- **It checks again right before each move.** If a file changed, it stays, and you are told why.
- **It leaves alone what isn't clear.** It would rather miss a file than move the wrong one.

This is also where I'm learning to build software properly. [What I learned building it](#what-i-learned-building-it) tells that story.

---

## Features

| # | Feature | Description |
|---|---------|-------------|
| 1 | **File tree view** | Recursive scan grouped by folder, with sizes and extensions |
| 2 | **Top 10 largest files** | Quickly spot what is eating your disk space |
| 3 | **Filter by extension** | Find all `.pdf`, `.mp4`, `.zip`, or any other type |
| 4 | **Folder listing** | List the folders inside the scanned one (a folder browser is also available before scanning) |
| 5 | **Identical copies** | SHA-256 hash comparison — finds byte-for-byte identical files and moves the extra copies to Trash |
| 6 | **Same-name file finder** | Groups files that share a filename across different folders |
| 7 | **Document similarity** | Composite content analysis (vocabulary + bigrams + length) to find similar PDFs, text files, and source code |
| 8 | **Forgotten files** | Big files neither modified nor read in months, and where that space is (read-only) |
| 9 | **Build folders** | `target`, `node_modules` and Python environments of projects you stopped working on, with how to rebuild them, and moving the ones you choose to the Trash |
| 10 | **Organize** | Sort the files in a folder into subfolders by year, size, type or words in the name (English and Spanish), with undo |
| 11 | **Screenshots** | Screenshots and screen recordings you only took to paste, found by the mark macOS sets on them, moved to the Trash when you choose |

How each one decides is in [How it works](docs/how-it-works.md).

---

## Installation

### Download it

Get the file for your computer from the [latest release](https://github.com/feranando0241/OxideClean/releases/latest). You don't need Rust.

| Computer | File ending in |
|---|---|
| Mac with Apple Silicon (M1 or later) | `aarch64-apple-darwin.tar.gz` |
| Mac with Intel | `x86_64-apple-darwin.tar.gz` |
| Linux (64-bit Intel or AMD) | `x86_64-unknown-linux-gnu.tar.gz` |

Then, in the folder where you downloaded it:

```bash
tar -xzf oxide_clean-*.tar.gz
cd oxide_clean-*/
./oxide_clean
```

The macOS builds aren't signed. If macOS refuses to open it, run `xattr -d com.apple.quarantine oxide_clean` once.

### Or build it

You need [Rust](https://rustup.rs) 1.88 or later.

```bash
git clone https://github.com/feranando0241/OxideClean.git
cd OxideClean
cargo build --release
```

### Install it as a command

To run it from any folder, copy it to `~/.local/bin`. If you downloaded it, use `oxide_clean` instead of `target/release/oxide_clean`.

```bash
mkdir -p ~/.local/bin
# Remove the old copy first: on macOS, overwriting a binary in place makes
# the system kill it on launch (exit code 137).
rm -f ~/.local/bin/oxide_clean
cp target/release/oxide_clean ~/.local/bin/oxide_clean
```

If your shell doesn't find it, add that folder to your `PATH`:

```bash
echo 'export PATH="$HOME/.local/bin:$PATH"' >> ~/.zshrc
source ~/.zshrc
```

---

## Usage

Run `oxide_clean` on its own for the menus, or give it a folder and an action:

```bash
oxide_clean                                  # menus, step by step
oxide_clean ~/Downloads                      # what is using the space, then the menu
oxide_clean ~/Downloads --dupes              # list identical copies
oxide_clean ~/Downloads --dupes --trash      # move the extra copies to the Trash (asks first)
oxide_clean ~/Downloads --old                # big files untouched for 180+ days
oxide_clean ~ --artifacts                    # build folders of forgotten projects
oxide_clean ~ --screenshots                  # screenshots older than a day
oxide_clean ~/Downloads --organize type      # plan sorting files into folders
oxide_clean ~/Downloads --organize type --apply   # do it (asks first)
oxide_clean ~/Downloads --undo               # put them back
oxide_clean ~/Documents --similar-pairs      # versions of the same document
```

Without `--trash`, `--apply` or `--undo`, a command only lists. All the options are in [Using OxideClean](docs/usage.md) and in `oxide_clean --help`.

---

## What I learned building it

This project started on 2026-09-24 as one 583-line `main.rs` with four tests. These are the things that changed how I work, each with where it shows in the repo.

| | First commit (`f142952`) | Now |
|---|---|---|
| Rust code | 1,550 lines in 6 files | ~13,300 lines in 66 files |
| Tests | 4 | 197, including property and end-to-end tests, checked by mutation testing |
| Recorded decisions | none | 9 ADRs in `docs/adr/` |
| Moving files to the Trash | the first file found was kept, the first error stopped everything, nothing was checked again | listed first, confirmed, re-checked on disk right before acting, every skip explained |

**Plan before writing code.** Before each feature I now list what already exists that I can reuse and what can go wrong. `--organize` started as a list of fifteen failure scenarios, and most of them became tests.

**Write the tests before changing the structure.** The end-to-end tests (`3de8a87`) came before splitting the code into layers (`d6df3f4`), so the refactor could prove it changed nothing.

**Keep the logic apart from what's shown on screen.** The instinct was there from the first commit: the scanner and the duplicate finder never printed anything, and the screens lived in their own file. But it wasn't a rule yet: `main.rs` grew to 763 lines mixing menus with the code that decides what gets deleted, and the similarity engine printed from inside its own logic. On 2026-10-20 I split everything into `core` (logic only, never prints or reads input), `ui` (everything shown or typed) and `app` (the actions shared by the command line and the menus), and wrote it down in [ADR-0002](docs/adr/0002-modular-architecture.md). I made that choice assuming the project would grow, and it paid off with every feature since. Each one reports through data and typed errors, so the same logic serves the command line and the menus, it's tested without a terminal, and a graphical interface can be added later without touching the code that moves files.

**Rules only hold if something checks them.** "Core never prints" and "no file over 500 lines" are tests in `tests/architecture.rs`. They forced me to split `app.rs` and `organize.rs` at the moment it was needed, not "someday".

**Look at the real data before assuming.** macOS puts an invisible narrow no-break space (U+202F) in screenshot names, and marks every screenshot with an extended attribute. I only found out by reading my own files byte by byte.

**Fix the cause, not the symptom.** Screenshots I only took to paste were piling up. The real fix was a keyboard shortcut that copies without saving; the `--screenshots` feature only cleans up what's already there.

**Protecting is harder than destroying.** Deleting needs one rule. Not deleting by mistake needed me to learn that `fs::rename` silently overwrites, that `Photo.jpg` and `photo.jpg` are the same file on macOS, and that a fresh download can carry an old date (only the ctime tells the truth).

**When in doubt, don't touch it.** Every rule can only take files *off* a list. The tool would rather miss something than act on the wrong file: closed lists, a second check on disk, and a way back (the Trash or `--undo`).

**The knowledge that protects can also target.** Finding build folders safely means knowing where projects are and which are in use, and that same map could aim at them. So every important safeguard has a test that fails if someone loosens it, and the step that acts never trusts the step that detected.

**Match the care to what can't be undone.** A plan or a listing can be quick. Moving or deleting someone's files gets every check.

**Working code and passing tests can still get better.** In December, after the first release, I discovered mutation testing: a tool that breaks my code on purpose, one small change at a time, and reports the changes my tests didn't notice. When I saw it list 88 of them, my first thought was that my tests were bad. They weren't: they caught 88% of 735 changes, and the code that moves files was the best protected. Planning each feature before writing it had paid off. But they had concrete gaps that reading them had never shown me: a few checks that could never fail, and three limits tested with the same constant as the code, so changing the constant changed the test with it. Closing those gaps brought it to 95% without changing a single line of the program, only its tests ([ADR-0009](docs/adr/0009-mutation-testing.md)).

What stayed with me is that even something that works and is tested can keep improving, and that reviewing, auditing and refactoring is what keeps a project sustainable in the long run. I was already careful; now I want to be more careful from the first line, so that the next time I break my own code on purpose there's little left to find. Every bit of care at the start is work I won't have to do later. But care alone isn't enough: those gaps were invisible to a careful reading, mine included. So I check that a test catches what I think it catches when I write it, not months later, by running the tool on every feature that moves files.

**Write down what I rejected, and why.** The ADRs record the options I turned down: renaming on collision, entering subfolders, an extra dependency for one yes/no question. Those are the decisions I'd otherwise relitigate.

**What I enjoy is thinking things through.** The best moments of this project weren't when something compiled. They were finding out that `fs::rename` overwrites, seeing that the same code that protects projects could target them, and asking what happens if someone loosens a rule. I like programming most when it makes me think about what could go wrong and why a decision is the right one.

**Shipping it felt strange, and nobody said anything.** On 2026-12-09 I pushed the `v0.1.0` tag, and a few minutes later anyone could download the tool. I didn't know how to react. It felt like the first time I put a website online: strange, not just happy. But with that website, the people who asked for it told me they loved it. Here there was nobody on the other side, and I started to wonder whether this was worth anything to anyone but me. What I keep from that day: the silence right after a release isn't a verdict, it only means nobody knows the project exists yet. The tool had already been useful to me that same day, finding my CV saved twice and in two formats. And whether it's useful to others is something to find out by showing it to people, not something to decide alone. If you're reading this before shipping your first project and it feels strange, it felt strange to me too.

**How it was built.** I worked with an AI assistant as a pair programmer: it wrote much of the code with me. The questions, the decisions, and the review and testing of every part were mine, and the ADRs show the reasoning behind each choice.

---

## More about the project

| | |
|---|---|
| [Using OxideClean](docs/usage.md) | Every option and menu |
| [How it works](docs/how-it-works.md) | What each feature looks at, and what it leaves alone |
| [Working on OxideClean](docs/development.md) | Code structure, tests and dependencies |
| [Decision records](docs/adr/) | What was decided, what was rejected, and why. Number 6 is kept for the desktop window, still in progress |
| [Changelog](CHANGELOG.md) | What changed in each version |

---

## Security

To report a problem in private, and for what the tool promises even with a folder prepared by someone else, see [SECURITY.md](SECURITY.md).

---

## License

This project is open source and available under the [MIT License](LICENSE).
