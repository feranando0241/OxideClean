# Security

OxideClean moves files with your permissions, so a mistake in it can cost you data. Reports are welcome, including ones you aren't sure about.

## Supported versions

Only the latest release gets fixes. To see which one you have:

```bash
oxide_clean --version
```

If it answers `unknown option '--version'`, you have 0.1.0. **Update it**: a folder prepared by someone else can make that version move files outside the folder, write into your files, or send the last copy of a file to the Trash. See the [changelog](CHANGELOG.md).

## Reporting a problem

Please don't open a public issue. Use [Report a vulnerability](https://github.com/feranando0241/OxideClean/security/advisories/new), which only the maintainer can see. Include:

- what the folder or file looks like, or how to create one;
- the command you ran, and what happened;
- the output of `oxide_clean --version`, and your system.

This is a one-person project, so there is no guaranteed response time. Once a fix is released, the problem is published, crediting you if you want.

## What counts

OxideClean should keep these promises even with a folder someone prepared to mislead it:

1. Nothing outside the chosen folder is touched.
2. The last copy of something is never lost.
3. What the screen shows is what will happen.
4. Every move can be undone, from the Trash or with `--undo`.
5. A bad file doesn't bring the program down.

Anything that breaks one of them is a security problem. [ADR-0010](docs/adr/0010-hostile-folders.md) lists the attacks already tried, how each one is stopped, and the limits that are known.
